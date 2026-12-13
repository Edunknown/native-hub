import { tr } from '../lib/i18n'
import { useEffect, useRef, type ReactNode } from 'react'
import { AppUpdateBanner } from './appUpdate'
import { useLive } from './live'
import { useDownloads } from './downloads'
import type { View } from '../lib/types'
import { useNav } from './nav'
import { GamepadNav } from './gamepad'
import { DownloadDock } from './DownloadDock'
import { IconSearch, IconSettings, Mark } from './icons'

type Section = 'library' | 'discover' | 'mods' | 'downloads'

const TABS: { name: Section; label: string }[] = [
  { name: 'library', label: tr('Biblioteca', 'Library') },
  { name: 'discover', label: tr('Explorar', 'Explore') },
  { name: 'mods', label: 'Mods' },
  { name: 'downloads', label: tr('Descargas', 'Downloads') },
]

/** Tab a view belongs to (a game page opened from the library stays under Library). */
function sectionOf(v: View, from: View | undefined): Section | null {
  if (v.name === 'library' || v.name === 'home') return 'library'
  if (v.name === 'discover' || v.name === 'consoles' || v.name === 'search' || v.name === 'review') return 'discover'
  if (v.name === 'downloads') return 'downloads'
  if (v.name === 'mods' || v.name === 'mod') return 'mods'
  if (v.name === 'game' && from) return sectionOf(from, undefined)
  return null
}

export function Shell({ children }: { children: ReactNode }) {
  const { view, go, back, stack } = useNav()
  const origin = [...stack].reverse().find((v) => v.name !== 'game')
  const active = sectionOf(view, origin)
  const q = view.name === 'search' ? view.query : ''
  const input = useRef<HTMLInputElement>(null)
  const scroller = useRef<HTMLDivElement>(null)
  const live = useLive()
  const dls = useDownloads()
  const running = dls.items.find((d) => d.state === 'running')
  const queued = dls.items.filter((d) => d.state === 'running' || d.state === 'queued').length
  const rp = running ? dls.progress[running.id] : undefined
  const rTotal = rp?.total ?? running?.total
  const rPct = running && rTotal ? Math.round(((rp?.done ?? running.done) / rTotal) * 100) : null

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') { e.preventDefault(); input.current?.focus(); input.current?.select() }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])

  useEffect(() => { if (view.name !== 'search') scroller.current?.scrollTo({ top: 0 }) }, [view])

  const onSearch = (value: string) => {
    if (value.trim()) go({ name: 'search', query: value })
    else if (view.name === 'search') back()
  }

  const job = live.progress
    ? `${live.progress.job === 'scan' ? tr('Buscando proyectos', 'Searching for projects') : live.progress.job === 'sync' ? tr('Sincronizando', 'Syncing') : live.progress.job === 'catalog' ? tr('Actualizando el catálogo', 'Updating the catalog') : tr('Buscando versiones nuevas', 'Checking for new versions')} · ${live.progress.done}/${live.progress.total}`
    : null

  return (
    <div className="app">
      <GamepadNav />
      <header className="top">
        <button type="button" className="brand" onClick={() => go({ name: 'library' })} aria-label="NATIVE HUB">
          <Mark className="mark" />
          <span className="wordmark">NATIVE HUB</span>
        </button>
        <nav className="tabs" aria-label={tr('Navegación principal', 'Main navigation')}>
          {TABS.map((t) => (
            <button key={t.name} type="button" className="tab" aria-current={active === t.name ? 'page' : undefined} onClick={() => go({ name: t.name })}>
              {t.label}
              {t.name === 'downloads' && queued > 0 && <span className="count num">{rPct != null ? `${rPct} %` : queued}</span>}
            </button>
          ))}
        </nav>
        {job && <span className="job muted" title={job}>{job}</span>}
        <label className="search" htmlFor="q">
          <IconSearch />
          <input id="q" ref={input} type="search" placeholder={tr('Buscar un juego', 'Search for a game')} autoComplete="off"
            value={q} onChange={(e) => onSearch(e.target.value)}
            onKeyDown={(e) => { if (e.key === 'Escape') { if (view.name === 'search') back(); input.current?.blur() } }} />
          <span className="kbd">Ctrl K</span>
        </label>
        <button type="button" className="gear" aria-label={tr('Ajustes', 'Settings')} title={tr('Ajustes', 'Settings')}
          aria-current={view.name === 'settings' || view.name === 'updates' ? 'page' : undefined} onClick={() => go({ name: 'settings' })}>
          <IconSettings />
        </button>
      </header>
      <AppUpdateBanner />
      <div className="scroll" ref={scroller}>{children}</div>
      <DownloadDock />
    </div>
  )
}
