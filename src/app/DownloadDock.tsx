// Panel flotante abajo a la derecha con las descargas en curso: aparece al empezar una
// descarga para no tener que ir a Descargas. Se puede plegar a una línea o cerrar; una
// descarga nueva lo vuelve a abrir. No se muestra en la propia vista de Descargas.

import { useEffect, useRef, useState, type ReactNode, type SVGProps } from 'react'
import { useDownloads } from './downloads'
import { useNav } from './nav'
import { api } from '../lib/api'
import { fmtSize } from '../lib/format'
import { tr } from '../lib/i18n'
import type { DownloadItem, DownloadProgress } from '../lib/types'

const ACTIVE: DownloadItem['state'][] = ['running', 'queued', 'paused']
const isActive = (d: DownloadItem) => ACTIVE.includes(d.state)
/** How long the panel stays up after everything finished fine. */
const LINGER_MS = 8000
const MAX_ROWS = 4

const svg = { viewBox: '0 0 24 24', fill: 'none', stroke: 'currentColor', strokeWidth: 1.8, width: 16, height: 16 } as const
const IconClose = (p: SVGProps<SVGSVGElement>) => (<svg {...svg} {...p}><path d="M6 6l12 12M18 6L6 18" /></svg>)
const IconFold = (p: SVGProps<SVGSVGElement>) => (<svg {...svg} {...p}><path d="M7 10l5 5 5-5" /></svg>)
const IconUnfold = (p: SVGProps<SVGSVGElement>) => (<svg {...svg} {...p}><path d="M7 14l5-5 5 5" /></svg>)

function fmtEta(sec: number): string {
  if (!isFinite(sec) || sec <= 0) return ''
  if (sec < 60) return tr(`quedan ${Math.ceil(sec)} s`, `${Math.ceil(sec)} s left`)
  const min = Math.ceil(sec / 60)
  if (min < 60) return tr(`quedan ${min} min`, `${min} min left`)
  const h = Math.floor(min / 60)
  return tr(`quedan ${h} h ${min % 60} min`, `${h} h ${min % 60} min left`)
}

function numbers(d: DownloadItem, p: DownloadProgress | undefined) {
  const live = d.state === 'running' && p
  const done = live ? p.done : d.done
  const total = (live && p.total) || d.total
  const pct = total ? Math.min(100, Math.round((done / total) * 100)) : null
  const speed = live ? p.bytesPerSec : 0
  const eta = total && speed ? (total - done) / speed : 0
  return { done, total, pct, speed, eta }
}

export function DownloadDock() {
  const { items, progress, autoInstall, reload, available } = useDownloads()
  const { view, go } = useNav()
  // Downloads seen active while the app is open: only those appear in the panel.
  const [tracked, setTracked] = useState<number[]>([])
  const [closed, setClosed] = useState(false)
  const [folded, setFolded] = useState(false)
  const [lingerOver, setLingerOver] = useState(false)
  const known = useRef<Set<number>>(new Set())

  useEffect(() => {
    const fresh = items.filter((d) => isActive(d) && !known.current.has(d.id))
    if (fresh.length === 0) return
    fresh.forEach((d) => known.current.add(d.id))
    setTracked((t) => [...t, ...fresh.map((d) => d.id)])
    // A new download reopens the panel even if it was closed.
    setClosed(false)
    setLingerOver(false)
  }, [items])

  const rows = tracked
    .map((id) => items.find((d) => d.id === id))
    .filter((d): d is DownloadItem => !!d && d.state !== 'cancelled')
  const active = rows.filter(isActive)
  const installing = rows.some((d) => d.state === 'done' && autoInstall[d.project]?.phase === 'started')
  const failed = rows.some((d) => d.state === 'failed')
  const settled = rows.length > 0 && active.length === 0 && !installing && !failed

  // Everything finished fine: keep the result on screen for a moment, then hide.
  useEffect(() => {
    if (!settled) return
    const t = setTimeout(() => setLingerOver(true), LINGER_MS)
    return () => clearTimeout(t)
  }, [settled])

  const close = () => {
    setClosed(true)
    // Forget what is finished so it does not come back with the next download.
    setTracked((t) => t.filter((id) => { const d = items.find((x) => x.id === id); return d && isActive(d) }))
  }

  if (!available || closed || rows.length === 0 || view.name === 'downloads' || (settled && lingerOver)) return null

  const totals = active.reduce((acc, d) => {
    const n = numbers(d, progress[d.id])
    return { done: acc.done + n.done, total: acc.total + (n.total ?? 0), speed: acc.speed + n.speed }
  }, { done: 0, total: 0, speed: 0 })
  const overall = totals.total ? Math.min(100, Math.round((totals.done / totals.total) * 100)) : null
  const head = active.length > 0
    ? (active.length === 1 ? tr('Descargando', 'Downloading') : tr(`${active.length} descargas`, `${active.length} downloads`))
    : installing ? tr('Instalando', 'Installing') : failed ? tr('Descarga con error', 'Download failed') : tr('Descargas terminadas', 'Downloads finished')
  const shown = rows.slice(-MAX_ROWS)
  const hidden = rows.length - shown.length
  const act = (fn: () => Promise<unknown>) => () => { fn().then(reload, reload) }

  return (
    <aside className={`dock${folded ? ' dock-folded' : ''}`} aria-label={tr('Descargas en curso', 'Downloads in progress')} aria-live="polite">
      <div className="dock-head">
        <button type="button" className="dock-title" onClick={() => setFolded((f) => !f)} aria-expanded={!folded}>
          <span className={active.some((d) => d.state === 'running') ? 'dock-dot on' : 'dock-dot'} aria-hidden="true" />
          <span>{head}</span>
          {active.length > 0 && overall != null && <span className="num muted">{overall} %</span>}
          {active.length > 0 && totals.speed > 0 && <span className="num muted">{fmtSize(totals.speed)}/s</span>}
        </button>
        <button type="button" className="dock-icon" onClick={() => setFolded((f) => !f)}
          aria-label={folded ? tr('Desplegar', 'Expand') : tr('Plegar', 'Collapse')} title={folded ? tr('Desplegar', 'Expand') : tr('Plegar', 'Collapse')}>
          {folded ? <IconUnfold /> : <IconFold />}
        </button>
        <button type="button" className="dock-icon" onClick={close} aria-label={tr('Cerrar', 'Close')} title={tr('Cerrar', 'Close')}>
          <IconClose />
        </button>
      </div>
      {folded ? (
        active.length > 0 && <div className="dock-bar"><i style={{ width: `${overall ?? 0}%` }} /></div>
      ) : (
        <>
          <ul className="dock-list">
            {shown.map((d) => {
              const n = numbers(d, progress[d.id])
              const auto = autoInstall[d.project]
              const name = d.gameTitle ?? d.projectName ?? d.project
              const open = d.modSlug
                ? () => go({ name: 'mod', slug: d.modSlug! })
                : d.gameSlug ? () => go({ name: 'game', slug: d.gameSlug!, project: d.project }) : undefined
              let status: ReactNode
              if (d.state === 'running') {
                status = <>{fmtSize(n.done)}{n.total ? ` ${tr('de', 'of')} ${fmtSize(n.total)}` : ''}{n.speed ? ` · ${fmtSize(n.speed)}/s` : ''}{n.eta ? ` · ${fmtEta(n.eta)}` : ''}</>
              } else if (d.state === 'queued') status = tr('En cola', 'Queued')
              else if (d.state === 'paused') status = <>{tr('En pausa', 'Paused')}{n.pct != null ? ` · ${n.pct} %` : ''}</>
              else if (d.state === 'failed') status = <span className="err">{tr('No se pudo descargar', 'Could not download')}</span>
              else if (d.modSlug) status = <span className="yes">{tr('Descargado', 'Downloaded')}</span>
              else if (auto?.phase === 'started') status = auto.archive === false ? tr('Instalando…', 'Installing…') : tr('Descomprimiendo e instalando…', 'Unpacking and installing…')
              else if (auto?.phase === 'failed') status = <span className="err">{tr('Descargado, pero no se pudo instalar', 'Downloaded, but could not install')}</span>
              else if (auto?.phase === 'done') status = <span className="yes">{tr('En la biblioteca', 'In your library')}</span>
              else status = <span className="yes">{tr('Descargado', 'Downloaded')}</span>
              return (
                <li key={d.id} className="dock-row">
                  <div className="dock-line">
                    {open
                      ? <button type="button" className="dock-name" onClick={open} title={d.assetName ?? ''}>{name}</button>
                      : <span className="dock-name" title={d.assetName ?? ''}>{name}</span>}
                    {isActive(d) && n.pct != null && <span className="num">{n.pct} %</span>}
                  </div>
                  {isActive(d) && <div className={`dock-bar${d.state === 'running' ? '' : ' idle'}`}><i style={{ width: `${n.pct ?? 0}%` }} /></div>}
                  <div className="dock-line dock-meta">
                    <span className="num muted ellipsis">{status}</span>
                    <span className="dock-actions">
                      {d.state === 'running' && <button type="button" className="link" onClick={act(() => api.downloadPause(d.id))}>{tr('Pausar', 'Pause')}</button>}
                      {(d.state === 'paused' || d.state === 'failed') && <button type="button" className="link" onClick={act(() => api.downloadResume(d.id))}>{d.state === 'failed' ? tr('Reintentar', 'Retry') : tr('Reanudar', 'Resume')}</button>}
                      {auto?.phase === 'done' && !d.modSlug && <button type="button" className="link" onClick={() => go({ name: 'library' })}>{tr('Abrir', 'Open')}</button>}
                    </span>
                  </div>
                </li>
              )
            })}
          </ul>
          <div className="dock-foot">
            {hidden > 0 && <span className="muted">{tr(`y ${hidden} más`, `and ${hidden} more`)}</span>}
            <button type="button" className="link" onClick={() => go({ name: 'downloads' })}>{tr('Ver todas las descargas', 'See all downloads')}</button>
          </div>
        </>
      )}
    </aside>
  )
}
