import { useEffect, useState } from 'react'
import { useCatalog } from '../app/catalog'
import { useLive } from '../app/live'
import { useTask } from '../app/task'
import { useNav } from '../app/nav'
import { JobBar, QuotaLine } from './Updates'
import { AppUpdateSetting } from '../app/appUpdate'
import { showWelcome } from '../app/Welcome'
import { showWhatsNew } from '../app/WhatsNew'
import { playStartupChime, setStartupSound, startupSoundEnabled } from '../app/sound'

import type { Theme } from '../app/theme'
import { api, copyReport, isTauri, openExternal, pickPath } from '../lib/api'
import type { Automation, CatalogStatus, DiscordPresence } from '../lib/types'
import { fmtDateTime, fmtSize } from '../lib/format'
import { lang, setLang, tr } from '../lib/i18n'
import { ErrorNote } from '../components/ErrorNote'
import { isLinux, isMac, platform } from '../lib/platform'
import { ProtonSetting } from '../components/ProtonPicker'
import { AddToSteam } from '../components/AddToSteam'
import { DeckLinkSetting, DeckReceiverSetting } from '../components/SendToDeck'
import { SavesSetting } from '../components/Saves'
import { AddRepoSetting } from '../components/AddRepo'
import { APP_SUPPORT_URL } from '../lib/about'
import { IconOut } from '../app/icons'

function CoverCacheSetting() {
  const [size, setSize] = useState<number | null>(null)
  useEffect(() => { if (isTauri) api.coversCacheSize().then(setSize, () => {}) }, [])
  if (!isTauri) return <span className="tbd">{tr('Solo en la app de escritorio', 'Desktop app only')}</span>
  return (
    <>
      <span className="num">{size == null ? '—' : size === 0 ? tr('Vacía', 'Empty') : fmtSize(size)}</span>
      {size ? <> <button type="button" className="link" onClick={() => api.coversClearCache().then(() => setSize(0))}>{tr('Vaciar', 'Clear')}</button></> : null}
      <p className="note-line">{tr('Las portadas se descargan una vez de images.igdb.com y se guardan aquí para verlas sin conexión.', 'Covers are downloaded once from images.igdb.com and kept here so they show offline.')}</p>
    </>
  )
}

const AUTO: { id: string; label: string }[] = [{ id: 'off', label: tr('Nunca', 'Never') }, { id: '6h', label: tr('Cada 6 h', 'Every 6 h') }, { id: '24h', label: tr('Cada día', 'Daily') }]

export function AutomationSetting() {
  const [a, setA] = useState<Automation | null>(null)
  useEffect(() => { if (isTauri) api.automation().then(setA, () => {}) }, [])
  if (!isTauri) return <span className="tbd">{tr('Solo en la app de escritorio', 'Desktop app only')}</span>
  if (!a) return null
  const set = (releases: string, discover: string, catalog = a.catalog) => api.setAutomation(releases, discover, catalog).then(setA)
  return (
    <>
      <p className="muted">{tr('Comprobar versiones nuevas', 'Check for new versions')}</p>
      <span className="seg">{AUTO.map((o) => <button key={o.id} type="button" aria-pressed={a.releases === o.id} onClick={() => set(o.id, a.discover)}>{o.label}</button>)}</span>
      <p className="muted" style={{ marginTop: 12 }}>{tr('Actualizar el catálogo desde GitHub', 'Update the catalog from GitHub')}</p>
      <span className="seg">{AUTO.map((o) => <button key={o.id} type="button" aria-pressed={a.catalog === o.id} onClick={() => set(a.releases, a.discover, o.id)}>{o.label}</button>)}</span>
      <p className="muted" style={{ marginTop: 12 }}>{tr('Buscar proyectos nuevos (GitHub, GitLab y Recompendium)', 'Find new projects (GitHub, GitLab and Recompendium)')}</p>
      <span className="seg">{AUTO.map((o) => <button key={o.id} type="button" aria-pressed={a.discover === o.id} onClick={() => set(a.releases, o.id)}>{o.label}</button>)}</span>
      <p className="note-line">{tr('Funciona mientras NATIVE HUB está abierto. Lo encontrado va a la cola de revisión; nada se descarga ni se instala solo.', 'Runs while NATIVE HUB is open. Findings go to the review queue; nothing is downloaded or installed on its own.')}
        {a.lastAutoRefresh && <> {tr('Última comprobación automática', 'Last automatic check')}: {fmtDateTime(a.lastAutoRefresh)}.</>}
        {a.lastScan && <> {tr('Última búsqueda', 'Last search')}: {fmtDateTime(a.lastScan)}.</>}</p>
    </>
  )
}

function CatalogSetting() {
  const { summary } = useCatalog()
  const live = useLive()
  const [st, setSt] = useState<CatalogStatus | null>(null)
  const [msg, setMsg] = useState<string | null>(null)
  // Reload after any background job, including the catalog check itself.
  useEffect(() => { if (isTauri) api.automation().then((a) => setSt(a.catalogStatus), () => {}) }, [live.version])
  const running = live.progress?.job === 'catalog'
  const check = async () => {
    setMsg(null)
    try { if (!(await api.catalogRemoteCheck())) setMsg(tr('Hay otra tarea en marcha; inténtalo en un momento.', 'Another task is running; try again in a moment.')) }
    catch (e) { setMsg(String(e)) }
  }
  const result = live.lastFinished?.job === 'catalog' ? (live.lastFinished.result.catalog as { result: string } | undefined)?.result : undefined
  return (
    <>
      <p className="num">{tr('Versión del', 'Version of')} {fmtDateTime(summary.generatedAt) ?? '—'} · {summary.projectCount} {tr('proyectos', 'projects')}{summary.schemaVersion != null && <span className="muted">{tr(' · base de datos', ' · database')} v{summary.schemaVersion}</span>}</p>
      {isTauri && (
        <div className="actions">
          <button type="button" className="btn-line" disabled={running} onClick={check}>{running ? tr('Comprobando…', 'Checking…') : tr('Buscar catálogo nuevo', 'Check for a new catalog')}</button>
        </div>
      )}
      <p className="note-line">
        {tr('El catálogo se publica en el repositorio de NATIVE HUB en GitHub y se descarga solo cuando hay uno más nuevo, sin esperar a una versión nueva de la app.', 'The catalog is published in the NATIVE HUB repository on GitHub and is downloaded only when there is a newer one, without waiting for a new app version.')}
        {st?.checkedAt && <> {tr('Última comprobación', 'Last check')}: {fmtDateTime(st.checkedAt)}.</>}
      </p>
      {result === 'updated' && <p className="note-line yes">{tr('Catálogo actualizado.', 'Catalog updated.')}</p>}
      {result === 'upToDate' && <p className="note-line">{tr('Ya tienes el catálogo más reciente.', 'You already have the latest catalog.')}</p>}
      {result === 'needsAppUpdate' && <p className="note-line">{tr('Hay un catálogo nuevo que necesita una versión más reciente de NATIVE HUB.', 'There is a new catalog that needs a newer version of NATIVE HUB.')}</p>}
      {st?.error && <ErrorNote error={st.error} />}
      {msg && <ErrorNote error={msg} />}
    </>
  )
}

function LogSetting() {
  const [copied, setCopied] = useState<boolean | null>(null)
  if (!isTauri) return <span className="tbd">{tr('Solo en la app de escritorio', 'Desktop app only')}</span>
  return (
    <>
      <div className="actions">
        <button type="button" className="btn-line" onClick={async () => setCopied(await copyReport())}>{copied ? tr('Copiado', 'Copied') : tr('Copiar el registro', 'Copy the log')}</button>
        <button type="button" className="link" onClick={() => api.openLogFolder().catch(() => {})}>{tr('Abrir la carpeta', 'Open the folder')}</button>
      </div>
      <p className="note-line">{tr('Lo que hace NATIVE HUB (descargas, instalaciones, errores) queda en un archivo de registro. Si algo falla, copia el registro y pégalo al avisar del problema. Tu carpeta de usuario aparece como ~.', 'What NATIVE HUB does (downloads, installs, errors) is written to a log file. If something fails, copy the log and paste it when you report the problem. Your user folder shows as ~.')}</p>
      {copied === false && <p className="note-line err">{tr('No se pudo copiar al portapapeles.', 'Could not copy to the clipboard.')}</p>}
    </>
  )
}

function DiscordSetting() {
  const [d, setD] = useState<DiscordPresence | null>(null)
  const [id, setId] = useState('')
  const [err, setErr] = useState<string | null>(null)
  const live = useLive()
  useEffect(() => {
    if (!isTauri) return
    const load = () => api.discord().then(setD, () => {})
    load()
    // The connection state changes on its own (Discord opened or closed, a game ended).
    const t = window.setInterval(load, 5000)
    return () => window.clearInterval(t)
  }, [live.version])
  if (!isTauri) return <span className="tbd">{tr('Solo en la app de escritorio', 'Desktop app only')}</span>
  if (!d) return null
  const set = (enabled: boolean, appId = d.appId) => { setErr(null); api.setDiscord(enabled, appId).then((v) => { setD(v); setId('') }, (e) => setErr(String(e))) }
  const st = d.status
  return (
    <>
      <span className="seg">
        <button type="button" aria-pressed={d.enabled} onClick={() => set(true)}>{tr('Activado', 'On')}</button>
        <button type="button" aria-pressed={!d.enabled} onClick={() => set(false)}>{tr('Desactivado', 'Off')}</button>
      </span>
      {d.enabled && d.ready && (
        <p className="note-line">
          {st.playing
            ? <span className="yes">{tr('Discord muestra', 'Discord shows')} «{st.playing}»</span>
            : st.problem ?? (st.connected ? tr('Conectado a Discord.', 'Connected to Discord.') : tr('Se conectará a Discord cuando un juego esté en marcha.', 'Connects to Discord when a game is running.'))}
        </p>
      )}
      {!d.builtIn && (
        <>
          <p className="muted" style={{ marginTop: 12 }}>Application ID</p>
          {d.appId ? (
            <p><span className="mono">{d.appId}</span> <button type="button" className="link" onClick={() => set(d.enabled, null)}>{tr('Quitar', 'Remove')}</button></p>
          ) : (
            <div className="token">
              <input inputMode="numeric" autoComplete="off" spellCheck={false} placeholder={tr('17 a 20 cifras', '17 to 20 digits')} value={id} onChange={(e) => setId(e.target.value)} />
              <button type="button" className="btn-line" disabled={!id.trim()} onClick={() => set(d.enabled, id)}>{tr('Guardar', 'Save')}</button>
            </div>
          )}
          {!d.appId && <p className="note-line">{tr('Esta versión todavía no trae su propia aplicación de Discord. Crea una en discord.com/developers con el nombre que quieras ver y pega aquí su Application ID.', 'This version does not ship its own Discord application yet. Create one at discord.com/developers with the name you want to see and paste its Application ID here.')}</p>}
        </>
      )}
      <p className="note-line">{tr('Mientras un juego de tu Biblioteca esté en marcha, lo abras desde NATIVE HUB o desde fuera (un acceso directo, su propio lanzador…), Discord muestra «Jugando a» con su nombre, la portada y el tiempo de juego. Al cerrarlo desaparece. Necesita NATIVE HUB y la app de Discord abiertos en este PC, y en Discord la opción «Compartir tu actividad» activada; no se envía nada a internet desde NATIVE HUB.', 'While a game from your Library is running, whether you opened it from NATIVE HUB or elsewhere (a shortcut, its own launcher…), Discord shows "Playing" with its name, cover and play time. It goes away when you close it. Needs NATIVE HUB and the Discord app open on this PC, and "Share your activity" turned on in Discord; NATIVE HUB sends nothing to the internet for this.')}</p>
      {err && <ErrorNote error={err} />}
    </>
  )
}

function SoundSetting() {
  const [on, setOn] = useState(startupSoundEnabled())
  const set = (v: boolean) => { setStartupSound(v); setOn(v); if (v) playStartupChime() }
  return (
    <>
      <span className="seg">
        <button type="button" aria-pressed={on} onClick={() => set(true)}>{tr('Activada', 'On')}</button>
        <button type="button" aria-pressed={!on} onClick={() => set(false)}>{tr('Desactivada', 'Off')}</button>
      </span>
      <p className="note-line">{tr('Un acorde corto al abrir NATIVE HUB, generado por la propia app.', 'A short chord when NATIVE HUB opens, generated by the app itself.')}</p>
    </>
  )
}

export function InstallRootSetting() {
  const [root, setRoot] = useState<{ path: string; default: boolean } | null>(null)
  const [err, setErr] = useState<string | null>(null)
  useEffect(() => { api.installRoot().then(setRoot, () => {}) }, [])
  if (!isTauri) return <span className="tbd">{tr('Solo en la app de escritorio', 'Desktop app only')}</span>
  const change = async () => {
    setErr(null)
    const p = await pickPath({ directory: true, title: tr('Carpeta de juegos', 'Games folder'), defaultPath: root?.path })
    if (p) api.setInstallRoot(p).then(setRoot, (e) => setErr(String(e)))
  }
  return (
    <>
      <p><span className="mono">{root?.path}</span>{root?.default && <span className="muted">{tr(' (por defecto)', ' (default)')}</span>}</p>
      <div className="actions">
        <button type="button" className="btn-line" onClick={change}>{tr('Cambiar…', 'Change…')}</button>
        {root && !root.default && <button type="button" className="link" onClick={() => api.setInstallRoot(null).then(setRoot)}>{tr('Volver a la carpeta por defecto', 'Back to the default folder')}</button>}
      </div>
      <p className="note-line">{tr('Cada juego se instala en su propia subcarpeta. Cambiarla no mueve lo que ya está instalado.', 'Each game is installed in its own subfolder. Changing it does not move what is already installed.')}</p>
      {err && <ErrorNote error={err} />}
    </>
  )
}

function TokenSetting() {
  const live = useLive()
  const task = useTask()
  const [value, setValue] = useState('')
  const [msg, setMsg] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  if (live.status?.unsupported) return <span className="tbd">{tr('Solo en la app de escritorio', 'Desktop app only')}</span>
  const save = async () => {
    setBusy(true); setMsg(null)
    try { await task({ title: tr('Guardando el token de GitHub', 'Saving the GitHub token'), steps: [tr('Comprobando el token con GitHub', 'Checking the token with GitHub'), isMac() ? tr('Guardándolo en el llavero de macOS', 'Saving it to the macOS keychain') : isLinux() ? tr('Guardándolo en el llavero del sistema', 'Saving it to the system keyring') : tr('Guardándolo en el Administrador de credenciales', 'Saving it to Credential Manager')], minMs: 1800, done: tr('Token guardado', 'Token saved') }, () => api.setGithubToken(value)); setValue(''); setMsg(isMac() ? tr('Token guardado en el llavero de macOS.', 'Token saved to the macOS keychain.') : isLinux() ? tr('Token guardado en el llavero del sistema.', 'Token saved to the system keyring.') : tr('Token guardado en el Administrador de credenciales de Windows.', 'Token saved to Windows Credential Manager.')); live.reload() }
    catch (e) { setMsg(String(e)) } finally { setBusy(false) }
  }
  const clear = async () => { await api.clearGithubToken(); setMsg(tr('Token eliminado.', 'Token removed.')); live.reload() }
  return (
    <>
      {live.status?.tokenConfigured ? (
        <p><span className="yes">{tr('Configurado', 'Configured')}</span> <button type="button" className="link" onClick={clear}>{tr('Quitar', 'Remove')}</button></p>
      ) : (
        <div className="token">
          <input type="password" autoComplete="off" spellCheck={false} placeholder={tr('ghp_… o github_pat_…', 'ghp_… or github_pat_…')} value={value} onChange={(e) => setValue(e.target.value)} />
          <button type="button" className="btn-line" disabled={busy || !value.trim()} onClick={save}>{busy ? tr('Comprobando…', 'Checking…') : tr('Guardar', 'Save')}</button>
        </div>
      )}
      <p className="note-line">{isMac() ? tr('Opcional. Sin token, GitHub permite 60 consultas por hora; con uno, 5.000. Basta un token sin permisos (solo lectura de repositorios públicos). Se guarda en el llavero de macOS, nunca en archivos.', 'Optional. Without a token GitHub allows 60 requests per hour; with one, 5,000. A token with no scopes is enough (read-only access to public repositories). It is stored in the macOS keychain, never in files.') : isLinux() ? tr('Opcional. Sin token, GitHub permite 60 consultas por hora; con uno, 5.000. Basta un token sin permisos (solo lectura de repositorios públicos). Se guarda en el llavero del sistema (KWallet en la Steam Deck), nunca en archivos; en el modo Juego puede no haber llavero, y entonces no se recuerda.', 'Optional. Without a token GitHub allows 60 requests per hour; with one, 5,000. A token with no scopes is enough (read-only access to public repositories). It is stored in the system keyring (KWallet on the Steam Deck), never in files; game mode may have no keyring, and then it is not remembered.') : tr('Opcional. Sin token, GitHub permite 60 consultas por hora; con uno, 5.000. Basta un token sin permisos (solo lectura de repositorios públicos). Se guarda en el Administrador de credenciales de Windows, nunca en archivos.', 'Optional. Without a token GitHub allows 60 requests per hour; with one, 5,000. A token with no scopes is enough (read-only access to public repositories). It is stored in Windows Credential Manager, never in files.')}</p>
      {msg && <p className="note-line">{msg}</p>}
    </>
  )
}

/** Check for new versions now: the least recently checked projects, as many as the GitHub quota allows. */
function CheckNow() {
  const live = useLive()
  const { go } = useNav()
  const { status } = live
  if (status?.unsupported) return <span className="tbd">{tr('Solo en la app de escritorio', 'Desktop app only')}</span>
  return (
    <>
      <div className="actions">
        <button type="button" className="btn-line" disabled={status?.busy} onClick={live.startRefresh}>
          {status?.busy ? tr('Buscando…', 'Checking…') : tr('Buscar ahora', 'Check now')}
        </button>
        <button type="button" className="link" onClick={() => go({ name: 'updates' })}>{tr('Ver el historial de cambios', 'See the change history')} ›</button>
      </div>
      <p className="note-line">
        {tr('Última búsqueda', 'Last check')}: {fmtDateTime(status?.lastLiveCheck) ?? tr('ninguna todavía', 'none yet')} · <QuotaLine />
      </p>
      <JobBar />
      {live.error && <ErrorNote error={live.error} />}
    </>
  )
}

export function Settings({ theme, setTheme }: { theme: Theme; setTheme: (t: Theme) => void }) {
  const { summary } = useCatalog()
  const { go } = useNav()
  return (
    <main className="content settings-page">
      <div className="page-head">
        <h1 className="page-title">{tr('Ajustes', 'Settings')}</h1>
      </div>
      <section className="set-group">
        <h2>{tr('General', 'General')}</h2>
      <dl className="settings">
        <div>
          <dt>{tr('Tema', 'Theme')}</dt>
          <dd>
            <span className="seg">
              <button type="button" aria-pressed={theme === 'dark'} onClick={() => setTheme('dark')}>{tr('Oscuro', 'Dark')}</button>
              <button type="button" aria-pressed={theme === 'light'} onClick={() => setTheme('light')}>{tr('Claro', 'Light')}</button>
            </span>
          </dd>
        </div>
        <div>
          <dt>{tr('Idioma', 'Language')}</dt>
          <dd>
            <span className="seg">
              <button type="button" aria-pressed={lang === 'en'} onClick={() => lang !== 'en' && setLang('en')}>English</button>
              <button type="button" aria-pressed={lang === 'es'} onClick={() => lang !== 'es' && setLang('es')}>Español</button>
            </span>
            <p className="note-line">{tr('La ventana se recarga al cambiar de idioma.', 'The window reloads when you change the language.')}</p>
          </dd>
        </div>
        <div>
          <dt>{tr('Versión de NATIVE HUB', 'NATIVE HUB version')}</dt>
          <dd>
            <AppUpdateSetting />
            {isTauri && <button type="button" className="link" onClick={showWhatsNew}>{tr('Ver las novedades de esta versión', 'See what’s new in this version')}</button>}
          </dd>
        </div>
        <div>
          <dt>{tr('Música de inicio', 'Startup music')}</dt>
          <dd><SoundSetting /></dd>
        </div>
        <div>
          <dt>Discord</dt>
          <dd><DiscordSetting /></dd>
        </div>
        <div>
          <dt>{tr('Guía de bienvenida', 'Welcome guide')}</dt>
          <dd>
            <button type="button" className="link" onClick={showWelcome}>{tr('Ver otra vez la guía de bienvenida', 'Show the welcome guide again')}</button>
          </dd>
        </div>
      </dl>
      </section>
      <section className="set-group">
        <h2>{tr('Juegos', 'Games')}</h2>
      <dl className="settings">
        <div>
          <dt>{tr('Carpeta de juegos', 'Games folder')}</dt>
          <dd><InstallRootSetting /></dd>
        </div>
        {isTauri && !isMac() && (
          <div>
            <dt>Steam</dt>
            <dd>
              <AddToSteam label={tr('Añadir NATIVE HUB a Steam', 'Add NATIVE HUB to Steam')} />
              <p className="note-line">{isLinux()
                ? tr('Para abrir NATIVE HUB desde el modo Juego de la Steam Deck. Cada juego se añade también desde su ficha. Si mueves el archivo .AppImage, vuelve a añadirlos.', 'To open NATIVE HUB from the Steam Deck game mode. Each game can also be added from its page. If you move the .AppImage file, add them again.')
                : tr('Para abrir NATIVE HUB desde Steam o Big Picture. Cada juego se añade también desde su ficha, con su portada. Antes de escribir se guarda una copia de tus accesos de Steam. Si mueves NATIVE HUB a otra carpeta, vuelve a añadirlos.', 'To open NATIVE HUB from Steam or Big Picture. Each game can also be added from its page, with its cover. Your Steam shortcuts are backed up before writing. If you move NATIVE HUB to another folder, add them again.')}</p>
            </dd>
          </div>
        )}
        {isLinux() && (
          <div>
            <dt>{tr('Recibir juegos', 'Receive games')}</dt>
            <dd><DeckReceiverSetting /></dd>
          </div>
        )}
        {!platform.steamDeck && !isMac() && (
          <div>
            <dt>Steam Deck</dt>
            <dd><DeckLinkSetting /></dd>
          </div>
        )}
        {!platform.steamDeck && !isMac() && (
          <div>
            <dt>{tr('Partidas', 'Saves')}</dt>
            <dd><SavesSetting /></dd>
          </div>
        )}
        {isLinux() && isTauri && (
          <div>
            <dt>{tr('Juegos de Windows', 'Windows games')}</dt>
            <dd><ProtonSetting /></dd>
          </div>
        )}
      </dl>
      </section>
      <section className="set-group">
        <h2>{tr('Catálogo y versiones nuevas', 'Catalog and new versions')}</h2>
      <dl className="settings">
        <div>
          <dt>{tr('Versiones nuevas', 'New versions')}</dt>
          <dd><CheckNow /></dd>
        </div>
        <div>
          <dt>{tr('Proyectos encontrados', 'Found projects')}</dt>
          <dd>
            <button type="button" className="link" onClick={() => go({ name: 'review' })}>{tr('Revisar los proyectos nuevos que ha encontrado el escáner', 'Review the new projects the scanner found')} ›</button>
          </dd>
        </div>
        <div>
          <dt>{tr('Añadir un proyecto de GitHub', 'Add a GitHub project')}</dt>
          <dd><AddRepoSetting /></dd>
        </div>
        <div>
          <dt>{tr('Automatización', 'Automation')}</dt>
          <dd><AutomationSetting /></dd>
        </div>
        <div>
          <dt>{tr('Catálogo', 'Catalog')}</dt>
          <dd><CatalogSetting /></dd>
        </div>
      </dl>
      </section>
      <section className="set-group">
        <h2>{tr('Avanzado', 'Advanced')}</h2>
      <dl className="settings">
        <div>
          <dt>{tr('Token de GitHub', 'GitHub token')}</dt>
          <dd><TokenSetting /></dd>
        </div>
        <div>
          <dt>{tr('Caché de portadas', 'Cover cache')}</dt>
          <dd><CoverCacheSetting /></dd>
        </div>
        <div>
          <dt>{tr('Fuentes', 'Sources')}</dt>
          <dd>
            {(summary.sources ?? []).map((s) => (
              <p key={s.name} className="source">
                {s.url ? <a className="link" onClick={() => openExternal(s.url!)}>{s.name}</a> : s.name}
                {s.license && <span className="muted">{tr(' · datos bajo licencia', ' · data licensed under')} {s.license}</span>}
                {s.commit && <span className="mono muted"> · {s.commit.slice(0, 7)}</span>}
              </p>
            ))}
            <p className="note-line">{tr('Las descripciones y requisitos importados de Recompendium se muestran con su atribución y su licencia (CC BY-SA 4.0).', 'Descriptions and requirements imported from Recompendium are shown with their attribution and license (CC BY-SA 4.0).')}</p>
            <p className="note-line">{tr('Portadas de IGDB.com. Las imágenes pertenecen a sus editores y se descargan de images.igdb.com la primera vez que se muestran; después se guardan en la caché local.', 'Covers from IGDB.com. The images belong to their publishers and are downloaded from images.igdb.com the first time they are shown, then kept in the local cache.')}</p>
          </dd>
        </div>
        <div>
          <dt>{tr('Registro', 'Log')}</dt>
          <dd><LogSetting /></dd>
        </div>
        <div>
          <dt>{tr('Entorno', 'Environment')}</dt>
          <dd className="mono">{isTauri ? tr('Aplicación de escritorio (Tauri + SQLite)', 'Desktop app (Tauri + SQLite)') : tr('Navegador (vista de desarrollo)', 'Browser (development view)')}</dd>
        </div>
      </dl>
      </section>
      {APP_SUPPORT_URL?.startsWith('https://') && (
        <section className="set-group">
          <h2>{tr('Acerca de', 'About')}</h2>
        <dl className="settings">
          <div>
            <dt>{tr('Apoyar NATIVE HUB', 'Support NATIVE HUB')}</dt>
            <dd>
              <button type="button" className="link" onClick={() => openExternal(APP_SUPPORT_URL!)}>{tr('Apoyar el desarrollo de NATIVE HUB', 'Support the development of NATIVE HUB')}<IconOut /></button>
              <p className="note-line">{tr('Los enlaces «Apoyar al autor» de cada ficha van a quienes hacen cada recompilación.', 'The «Support the author» links on each game page go to the people who make each recompilation.')}</p>
            </dd>
          </div>
        </dl>
        </section>
      )}
    </main>
  )
}
