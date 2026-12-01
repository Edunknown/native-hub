import { useEffect, useMemo, useState } from 'react'
import { useCatalog } from '../app/catalog'
import { useLibrary } from '../app/library'
import { useLive } from '../app/live'
import { useNav } from '../app/nav'
import { api } from '../lib/api'
import type { DiscoverFilter, Project } from '../lib/types'
import { tr } from '../lib/i18n'
import { installableHere } from '../lib/platform'
import { ErrorNote } from './ErrorNote'
import { GameCard } from './GameCard'

/** One card per game: the catalog lists projects, and a game can have several. */
export function byGame(items: Project[]) {
  const seen = new Set<string>()
  return items.filter((p) => (seen.has(p.game) ? false : (seen.add(p.game), true)))
}

export function ProjectCard({ project: p, showStatus }: { project: Project; showStatus?: boolean }) {
  const { go } = useNav()
  const { platformOf, modCount } = useCatalog()
  const lib = useLibrary()
  const installed = lib.byProject(p.slug)
  const plat = platformOf(p.platform)
  const meta = installed
    ? <span className="yes-plain">✓ {tr('En tu biblioteca', 'In your library')}</span>
    : showStatus && !installableHere(p)
      ? <span className="faint">{p.takedown ? tr('retirado', 'taken down') : tr('en desarrollo', 'in development')}</span>
      // The console is on the cover strip; below it, which project this card opens.
      : p.name
  return <GameCard cover={p.cover} title={p.gameTitle} platform={plat?.short} label={plat?.name ?? p.platform} mods={modCount(p.game)} meta={meta} onOpen={() => go({ name: 'game', slug: p.game, project: p.slug })} />
}

/** Loads a catalog query page by page and shows it as a grid of covers. */
export function CatalogGrid({ filter, empty, showStatus }: { filter: DiscoverFilter; empty: string; showStatus?: boolean }) {
  const live = useLive()
  const { summary } = useCatalog()
  const PAGE = 120
  const [items, setItems] = useState<Project[]>([])
  const [total, setTotal] = useState<number | null>(null)
  const [error, setError] = useState<string | null>(null)
  const key = JSON.stringify(filter)
  // eslint-disable-next-line react-hooks/exhaustive-deps
  const f = useMemo(() => filter, [key])

  useEffect(() => {
    let alive = true
    setTotal(null)
    api.discover({ ...f, offset: 0, limit: PAGE }).then(
      (r) => { if (alive) { setItems(r.items); setTotal(r.total); setError(null) } },
      (e) => { if (alive) setError(String(e)) },
    )
    return () => { alive = false }
  }, [f, live.version, summary.generatedAt])

  const more = () => api.discover({ ...f, offset: items.length, limit: PAGE }).then((r) => setItems((prev) => [...prev, ...r.items]), (e) => setError(String(e)))
  const games = byGame(items)

  return (
    <>
      {error && <ErrorNote error={error} />}
      {total === 0 && <p className="empty">{empty}</p>}
      <div className="cards">
        {games.map((p) => <ProjectCard key={p.game} project={p} showStatus={showStatus} />)}
      </div>
      {total != null && items.length < total && (
        <div className="load-more"><button type="button" className="btn-line" onClick={more}>{tr('Ver más', 'Show more')}</button></div>
      )}
    </>
  )
}

/** A horizontal row of covers with a title. */
export function Shelf({ title, filter, onAll, showStatus }: { title: string; filter: DiscoverFilter; onAll?: () => void; showStatus?: boolean }) {
  const live = useLive()
  const { summary } = useCatalog()
  const [items, setItems] = useState<Project[] | null>(null)
  const key = JSON.stringify(filter)
  useEffect(() => {
    let alive = true
    api.discover({ ...filter, offset: 0, limit: 60 }).then((r) => { if (alive) setItems(byGame(r.items).slice(0, 14)) }, () => { if (alive) setItems([]) })
    return () => { alive = false }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, live.version, summary.generatedAt])
  if (items && items.length === 0) return null
  return (
    <section className="shelf">
      <div className="shelf-head">
        <h2>{title}</h2>
        {onAll && <button type="button" className="link" onClick={onAll}>{tr('Ver todo', 'See all')} ›</button>}
      </div>
      <div className="shelf-row">
        {(items ?? []).map((p) => <ProjectCard key={p.game} project={p} showStatus={showStatus} />)}
      </div>
    </section>
  )
}
