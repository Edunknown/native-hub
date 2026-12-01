// Updates of NATIVE HUB itself. The installed app checks latest.json in the GitHub releases
// (signed with the updater key) and asks before installing. The portable build only announces
// the new version and opens its release page.

import { createContext, useCallback, useContext, useEffect, useMemo, useState, type ReactNode } from 'react'
import { isTauri, openExternal } from '../lib/api'
import { tr } from '../lib/i18n'
import { ErrorNote } from '../components/ErrorNote'

const RELEASES = 'https://github.com/Edunknown/native-hub/releases'
const SKIP_KEY = 'nh-skip-update'

type Phase = 'idle' | 'checking' | 'none' | 'available' | 'downloading' | 'ready' | 'error'

interface AvailableUpdate {
  version: string
  notes: string | null
  install: (onProgress: (done: number, total: number | null) => void) => Promise<void>
}

interface AppUpdateCtx {
  phase: Phase
  current: string | null
  update: AvailableUpdate | null
  portable: boolean
  progress: { done: number; total: number | null } | null
  error: string | null
  check: (manual: boolean) => Promise<void>
  install: () => Promise<void>
  dismiss: () => void
  dismissed: boolean
}

const Ctx = createContext<AppUpdateCtx | null>(null)

export function AppUpdateProvider({ children }: { children: ReactNode }) {
  const [phase, setPhase] = useState<Phase>('idle')
  const [current, setCurrent] = useState<string | null>(null)
  const [update, setUpdate] = useState<AvailableUpdate | null>(null)
  const [portable, setPortable] = useState(false)
  const [progress, setProgress] = useState<{ done: number; total: number | null } | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [dismissed, setDismissed] = useState(false)

  const check = useCallback(async (manual: boolean) => {
    if (!isTauri) return
    setError(null)
    setPhase('checking')
    try {
      const { check: checkUpdate } = await import('@tauri-apps/plugin-updater')
      const u = await checkUpdate()
      if (!u) { setUpdate(null); setPhase('none'); return }
      let skipped: string | null = null
      try { skipped = sessionStorage.getItem(SKIP_KEY) } catch { /* no storage */ }
      setDismissed(!manual && skipped === u.version)
      setUpdate({
        version: u.version,
        notes: u.body ?? null,
        install: async (onProgress) => {
          let done = 0
          let total: number | null = null
          await u.downloadAndInstall((e) => {
            if (e.event === 'Started') total = e.data.contentLength ?? null
            if (e.event === 'Progress') done += e.data.chunkLength
            onProgress(done, total)
          })
        },
      })
      setPhase('available')
    } catch (e) {
      setPhase('error')
      setError(String(e))
    }
  }, [])

  useEffect(() => {
    if (!isTauri) return
    import('@tauri-apps/api/app').then((m) => m.getVersion()).then(setCurrent, () => {})
    import('@tauri-apps/api/core').then((m) => m.invoke<boolean>('is_portable')).then(setPortable, () => {})
    // First check a little after startup, so it does not compete with loading the catalog,
    // then every few hours for people who leave the app open.
    const t = setTimeout(() => { check(false) }, 8000)
    const every = setInterval(() => { check(false) }, 4 * 60 * 60 * 1000)
    return () => { clearTimeout(t); clearInterval(every) }
  }, [check])

  // `npm run dev` with ?update: a fake new version, to preview the banner in the browser.
  useEffect(() => {
    if (isTauri || typeof location === 'undefined' || !new URLSearchParams(location.search).has('update')) return
    setCurrent('1.3.4')
    setUpdate({ version: '1.3.5', notes: null, install: async (on) => { for (let i = 1; i <= 20; i++) { await new Promise((r) => setTimeout(r, 150)); on(i * 1e6, 20e6) } } })
    setPhase('available')
  }, [])

  const install = useCallback(async () => {
    if (!update) return
    if (portable) { await openExternal(`${RELEASES}/tag/v${update.version}`); return }
    setError(null)
    setPhase('downloading')
    try {
      await update.install((done, total) => setProgress({ done, total }))
      setPhase('ready')
      const { relaunch } = await import('@tauri-apps/plugin-process')
      if (isTauri) await relaunch()
    } catch (e) {
      setPhase('error')
      setError(String(e))
    }
  }, [update, portable])

  // Hides the banner until the app is opened again; the next start shows it again.
  const dismiss = useCallback(() => {
    if (update) { try { sessionStorage.setItem(SKIP_KEY, update.version) } catch { /* no storage */ } }
    setDismissed(true)
  }, [update])

  const value = useMemo(() => ({ phase, current, update, portable, progress, error, check, install, dismiss, dismissed }),
    [phase, current, update, portable, progress, error, check, install, dismiss, dismissed])
  return <Ctx.Provider value={value}>{children}</Ctx.Provider>
}

export function useAppUpdate() {
  const c = useContext(Ctx)
  if (!c) throw new Error('useAppUpdate outside AppUpdateProvider')
  return c
}

/** Lime bar under the top header when a new version of NATIVE HUB is available, with the
 *  button to download and install it right there (no trip to Settings). */
export function AppUpdateBanner() {
  const u = useAppUpdate()
  if (!u.update || u.dismissed || u.phase === 'none' || u.phase === 'checking') return null
  const pct = u.progress?.total ? Math.round((u.progress.done / u.progress.total) * 100) : null
  const busy = u.phase === 'downloading' || u.phase === 'ready'
  return (
    <div className="update-bar" role="status">
      <span className="update-msg">
        <b>{tr('Hay una versión nueva de NATIVE HUB', 'A new version of NATIVE HUB is available')}</b>
        <span className="update-ver mono">{u.current ? `${u.current} → ` : ''}{u.update.version}</span>
      </span>
      {u.phase === 'downloading' ? (
        <span className="update-progress">
          <span>{tr('Descargando', 'Downloading')}{pct != null ? ` · ${pct} %` : '…'}</span>
          <span className="update-track"><i style={{ width: `${pct ?? 8}%` }} /></span>
        </span>
      ) : u.phase === 'ready' ? (
        <span>{tr('Instalada. Reiniciando…', 'Installed. Restarting…')}</span>
      ) : (
        <span className="update-actions">
          <button type="button" className="update-btn" onClick={u.install}>
            {u.portable ? tr('Descargar', 'Download') : tr('Descargar e instalar', 'Download and install')}
          </button>
          <button type="button" className="update-link" onClick={() => openExternal(`${RELEASES}/tag/v${u.update!.version}`)}>{tr('Novedades', 'What’s new')}</button>
        </span>
      )}
      {u.error && <span className="update-err">{tr('No se pudo instalar. Inténtalo de nuevo o mira Ajustes.', 'Could not install. Try again or see Settings.')}</span>}
      {!busy && (
        <button type="button" className="update-close" aria-label={tr('Ahora no', 'Not now')} title={tr('Ahora no', 'Not now')} onClick={u.dismiss}>
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={1.8}><path d="M6 6l12 12M18 6L6 18" /></svg>
        </button>
      )}
    </div>
  )
}

/** Settings row: current version and a manual check. */
export function AppUpdateSetting() {
  const u = useAppUpdate()
  if (!isTauri) return <span className="tbd">{tr('Solo en la app de escritorio', 'Desktop app only')}</span>
  return (
    <>
      <p><span className="mono">{u.current ? `v${u.current}` : '—'}</span>{u.portable && <span className="muted"> · {tr('portable', 'portable')}</span>}</p>
      <div className="actions">
        <button type="button" className="btn-line" disabled={u.phase === 'checking' || u.phase === 'downloading'} onClick={() => u.check(true)}>
          {u.phase === 'checking' ? tr('Comprobando…', 'Checking…') : tr('Buscar actualizaciones', 'Check for updates')}
        </button>
        {u.update && u.phase === 'available' && (
          <button type="button" className="btn-primary" onClick={u.install}>
            {u.portable ? tr(`Abrir la release ${u.update.version}`, `Open release ${u.update.version}`) : tr(`Actualizar a ${u.update.version}`, `Update to ${u.update.version}`)}
          </button>
        )}
      </div>
      <p className="note-line">
        {u.phase === 'none' && <>{tr('Tienes la última versión.', 'You have the latest version.')} </>}
        {u.portable
          ? tr('NATIVE HUB avisa cuando hay una versión nueva en GitHub. En la versión portable se descarga a mano.', 'NATIVE HUB tells you when a new version is on GitHub. In the portable build you download it yourself.')
          : tr('NATIVE HUB comprueba al arrancar si hay una versión nueva en GitHub y te pregunta antes de instalarla. Las actualizaciones van firmadas.', 'NATIVE HUB checks GitHub for a new version on startup and asks before installing it. Updates are signed.')}
      </p>
      {u.error && <ErrorNote error={u.error} />}
    </>
  )
}
