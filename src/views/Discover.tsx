import { useState } from 'react'
import { useCatalog } from '../app/catalog'
import { useNav } from '../app/nav'
import { CatalogGrid, Shelf } from '../components/CatalogGrid'
import { ConsolePicker } from '../components/ConsolePicker'
import { FilterManager } from '../components/FilterManager'
import { advancedCount, KINDS, STATUSES, type Advanced, type Sort } from '../lib/filters'
import { familyLabel, fmtNum } from '../lib/format'
import type { DiscoverFilter, Listing } from '../lib/types'
import { tr } from '../lib/i18n'

const KEY = 'nh-explore'

interface State extends Advanced {
  listing?: Listing
  platform?: string
  family?: string
  /** Grid of everything instead of shelves. */
  all?: boolean
}

const DEFAULT: State = { listing: 'library' }

/** Filters survive a visit to Settings or a game and a restart (kept per computer). */
function load(): State {
  let v: unknown = null
  try { v = JSON.parse(localStorage.getItem(KEY) ?? sessionStorage.getItem(KEY) ?? 'null') } catch { /* no storage */ }
  if (!v || typeof v !== 'object') return DEFAULT
  const o = v as Omit<State, 'listing'> & { listing?: string | null; kind?: string; status?: string; sort?: string }
  // Earlier versions kept a single kind and status.
  const kinds = (o.kinds ?? (o.kind ? [o.kind] : [])).filter((k) => (KINDS as string[]).includes(k))
  const statuses = (o.statuses ?? (o.status ? [o.status] : [])).filter((x) => (STATUSES as string[]).includes(x))
  return {
    // «Everything» is saved as null (JSON drops undefined).
    listing: o.listing === 'library' || o.listing === 'in_development' ? o.listing : o.listing === null ? undefined : 'library',
    platform: o.platform || undefined,
    family: o.family || undefined,
    kinds: kinds.length ? kinds as State['kinds'] : undefined,
    statuses: statuses.length ? statuses as State['statuses'] : undefined,
    hideInactive: o.hideInactive || undefined,
    sort: (['stars', 'newest', 'title'] as string[]).includes(o.sort ?? '') ? o.sort as Sort : undefined,
    all: o.all || undefined,
  }
}

function save(s: State) {
  try { localStorage.setItem(KEY, JSON.stringify({ ...s, listing: s.listing ?? null })) } catch { /* no storage */ }
}

export function Discover({ platform }: { platform?: string }) {
  const { platforms, summary, platformOf } = useCatalog()
  const { go } = useNav()
  const [s, setS] = useState<State>(() => {
    if (!platform) return load()
    const next = { ...load(), platform, family: undefined, all: true }
    save(next)
    return next
  })
  const set = (patch: Partial<State>) => setS((prev) => {
    const next = { ...prev, ...patch }
    save(next)
    return next
  })

  const base: DiscoverFilter = { listing: s.listing, platform: s.platform, family: s.family, kinds: s.kinds, status: s.statuses, hideInactive: s.hideInactive || undefined }
  const filtered = Boolean(s.platform || s.family || advancedCount(s))
  const grid = Boolean(s.all || filtered)
  const showStatus = s.listing !== 'library'
  const plat = s.platform ? platformOf(s.platform) : undefined
  const count = (p: { projectCount: number; installableCount: number }) => (s.listing === 'library' ? p.installableCount : s.listing === 'in_development' ? p.projectCount - p.installableCount : p.projectCount)
  const clear = () => set({ platform: undefined, family: undefined, kinds: undefined, statuses: undefined, hideInactive: undefined, sort: undefined, all: undefined })

  const LISTINGS: { id: Listing | undefined; label: string }[] = [
    { id: 'library', label: tr('Se pueden jugar', 'Playable') },
    { id: 'in_development', label: tr('En desarrollo', 'In development') },
    { id: undefined, label: tr('Todo', 'Everything') },
  ]
  const SORT_LABEL: Record<Sort, string> = {
    updated: tr('Novedades', 'Latest'),
    stars: tr('Más populares', 'Most popular'),
    newest: tr('Recién llegados', 'Just added'),
    title: tr('Por nombre', 'By name'),
  }
  const sort = s.sort ?? 'updated'

  return (
    <main className="content">
      <div className="explore-bar">
        <div className="seg-text" role="group" aria-label={tr('Mostrar', 'Show')}>
          {LISTINGS.map((o) => <button key={o.label} type="button" aria-pressed={s.listing === o.id} onClick={() => set({ listing: o.id })}>{o.label}</button>)}
        </div>
        <ConsolePicker platform={s.platform} family={s.family} count={count} onPick={(v) => set({ platform: v.platform, family: v.family })} />
        <div className="explore-tools">
          <FilterManager value={s} onChange={(patch) => set({ ...patch, ...('sort' in patch && patch.sort ? { all: true } : {}) })} onReview={() => go({ name: 'review' })} />
          <button type="button" className="link clear-link" disabled={!filtered && !s.all && !s.sort} onClick={clear}>{tr('Limpiar filtros', 'Clear filters')}</button>
        </div>
        <span className="explore-count muted num">{fmtNum(s.listing === 'library' ? summary.installableCount : summary.projectCount)} {s.listing === 'library' ? tr('se pueden jugar', 'playable') : tr('en el catálogo', 'in the catalog')}</span>
      </div>

      {grid ? (
        <section className="explore-grid">
          <div className="shelf-head">
            <h2>{plat?.name ?? (s.family ? familyLabel(s.family) : filtered ? tr('Resultados', 'Results') : SORT_LABEL[sort])}{(plat || s.family || filtered) && s.sort ? <span className="h2-sub"> · {SORT_LABEL[sort]}</span> : null}</h2>
            <button type="button" className="link" onClick={clear}>{tr('Volver a Explorar', 'Back to Explore')}</button>
          </div>
          <CatalogGrid filter={{ ...base, sort }} showStatus={showStatus}
            empty={tr('No hay juegos con estos filtros.', 'No games match these filters.')} />
        </section>
      ) : (
        <>
          <Shelf title={tr('Novedades', 'Latest')} filter={{ ...base, sort: 'updated' }} showStatus={showStatus} onAll={() => set({ all: true, sort: undefined })} />
          <Shelf title={tr('Lo más popular', 'Most popular')} filter={{ ...base, sort: 'stars' }} showStatus={showStatus} onAll={() => set({ all: true, sort: 'stars' })} />
          <Shelf title={tr('Recién llegados', 'Just added')} filter={{ ...base, sort: 'newest' }} showStatus={showStatus} onAll={() => set({ all: true, sort: 'newest' })} />
          <section className="shelf">
            <div className="shelf-head"><h2>{tr('Por consola', 'By console')}</h2></div>
            <div className="consoles">
              {summary.families.map((fam) => {
                const list = platforms.filter((p) => p.family === fam && count(p) > 0)
                if (!list.length) return null
                return (
                  <div key={fam} className="console-fam">
                    <p className="label">{familyLabel(fam)}</p>
                    <ul>
                      {list.map((p) => (
                        <li key={p.slug}><button type="button" className="console-link" onClick={() => set({ platform: p.slug, family: undefined })}>
                          {p.name} <span className="muted num">{fmtNum(count(p))}</span>
                        </button></li>
                      ))}
                    </ul>
                  </div>
                )
              })}
            </div>
          </section>
        </>
      )}
    </main>
  )
}
