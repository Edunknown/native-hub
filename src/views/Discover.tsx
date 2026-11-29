import { useState } from 'react'
import { useCatalog } from '../app/catalog'
import { useNav } from '../app/nav'
import { CatalogGrid, Shelf } from '../components/CatalogGrid'
import { familyLabel, fmtNum, kindLabel, statusLabel } from '../lib/format'
import type { DevStatus, DiscoverFilter, Listing, ProjectKind, SortOrder } from '../lib/types'
import { tr } from '../lib/i18n'

const KEY = 'nh-explore'
const KINDS: ProjectKind[] = ['static_recomp', 'decomp_port', 'native_layer', 'engine_reimpl', 'source_port', 'fan_remake', 'decompilation', 'other']
const STATUSES: DevStatus[] = ['complete', 'stable', 'playable', 'beta', 'experimental', 'unknown']

interface State {
  listing?: Listing
  platform?: string
  family?: string
  kind?: ProjectKind
  status?: DevStatus
  hideInactive?: boolean
  /** Grid of everything instead of shelves, in this order. */
  sort?: SortOrder | 'title'
  all?: boolean
}

const DEFAULT: State = { listing: 'library' }

function load(): State {
  try { const v = JSON.parse(sessionStorage.getItem(KEY) ?? 'null'); if (v && typeof v === 'object') return v } catch { /* no storage */ }
  return DEFAULT
}

export function Discover({ platform }: { platform?: string }) {
  const { platforms, summary, platformOf } = useCatalog()
  const { go } = useNav()
  const [s, setS] = useState<State>(() => (platform ? { ...load(), platform, family: undefined, all: true } : load()))
  const [advanced, setAdvanced] = useState(Boolean(s.kind || s.status || s.hideInactive))
  const set = (patch: Partial<State>) => setS((prev) => {
    const next = { ...prev, ...patch }
    try { sessionStorage.setItem(KEY, JSON.stringify(next)) } catch { /* no storage */ }
    return next
  })

  const base: DiscoverFilter = { listing: s.listing, platform: s.platform, family: s.family, kind: s.kind, status: s.status ? [s.status] : undefined, hideInactive: s.hideInactive || undefined }
  const grid = Boolean(s.all || s.platform || s.family || s.kind || s.status || s.hideInactive)
  const showStatus = s.listing !== 'library'
  const plat = s.platform ? platformOf(s.platform) : undefined
  const count = (p: { projectCount: number; installableCount: number }) => (s.listing === 'library' ? p.installableCount : s.listing === 'in_development' ? p.projectCount - p.installableCount : p.projectCount)

  const LISTINGS: { id: Listing | undefined; label: string }[] = [
    { id: 'library', label: tr('Se pueden jugar', 'Playable') },
    { id: 'in_development', label: tr('En desarrollo', 'In development') },
    { id: undefined, label: tr('Todo', 'Everything') },
  ]
  const SORTS: { id: State['sort']; label: string }[] = [
    { id: 'updated', label: tr('Novedades', 'Latest') },
    { id: 'stars', label: tr('Más populares', 'Most popular') },
    { id: 'newest', label: tr('Recién llegados', 'Just added') },
    { id: 'title', label: tr('Por nombre', 'By name') },
  ]

  return (
    <main className="content">
      <div className="explore-bar">
        <div className="seg-text" role="group" aria-label={tr('Mostrar', 'Show')}>
          {LISTINGS.map((o) => <button key={o.label} type="button" aria-pressed={s.listing === o.id} onClick={() => set({ listing: o.id })}>{o.label}</button>)}
        </div>
        <label className="pick-inline">
          <span>{tr('Consola', 'Console')}</span>
          <select value={s.platform ?? (s.family ? `family:${s.family}` : '')} onChange={(e) => {
            const v = e.target.value
            set(v.startsWith('family:') ? { family: v.slice(7), platform: undefined } : { platform: v || undefined, family: undefined })
          }}>
            <option value="">{tr('Todas', 'All')}</option>
            {summary.families.map((fam) => (
              <optgroup key={fam} label={familyLabel(fam)}>
                <option value={`family:${fam}`}>{tr('Todo', 'All of')} {familyLabel(fam)}</option>
                {platforms.filter((p) => p.family === fam && p.projectCount > 0).map((p) => <option key={p.slug} value={p.slug}>{p.name}</option>)}
              </optgroup>
            ))}
          </select>
        </label>
        {grid && (
          <label className="pick-inline">
            <span>{tr('Orden', 'Sort')}</span>
            <select value={s.sort ?? 'updated'} onChange={(e) => set({ sort: e.target.value as State['sort'] })}>
              {SORTS.map((o) => <option key={o.label} value={o.id}>{o.label}</option>)}
            </select>
          </label>
        )}
        <button type="button" className="link" aria-expanded={advanced} onClick={() => setAdvanced(!advanced)}>{advanced ? tr('Menos filtros', 'Fewer filters') : tr('Más filtros', 'More filters')}</button>
        <span className="explore-count muted num">{fmtNum(s.listing === 'library' ? summary.installableCount : summary.projectCount)} {s.listing === 'library' ? tr('se pueden jugar', 'playable') : tr('en el catálogo', 'in the catalog')}</span>
      </div>

      {advanced && (
        <div className="explore-bar sub">
          <label className="pick-inline">
            <span>{tr('Tipo', 'Type')}</span>
            <select value={s.kind ?? ''} onChange={(e) => set({ kind: (e.target.value || undefined) as ProjectKind | undefined })}>
              <option value="">{tr('Todos', 'All')}</option>
              {KINDS.map((k) => <option key={k} value={k}>{kindLabel[k]}</option>)}
            </select>
          </label>
          <label className="pick-inline">
            <span>{tr('Estado', 'Status')}</span>
            <select value={s.status ?? ''} onChange={(e) => set({ status: (e.target.value || undefined) as DevStatus | undefined })}>
              <option value="">{tr('Cualquiera', 'Any')}</option>
              {STATUSES.map((x) => <option key={x} value={x}>{statusLabel[x]}</option>)}
            </select>
          </label>
          <label className="check">
            <input type="checkbox" checked={Boolean(s.hideInactive)} onChange={(e) => set({ hideInactive: e.target.checked || undefined })} />
            <span>{tr('Ocultar abandonados y retirados', 'Hide abandoned and taken down')}</span>
          </label>
          <button type="button" className="link" onClick={() => go({ name: 'review' })}>{tr('Proyectos por revisar', 'Projects to review')} ›</button>
        </div>
      )}

      {grid ? (
        <section className="explore-grid">
          <div className="shelf-head">
            <h2>{plat?.name ?? (s.family ? familyLabel(s.family) : SORTS.find((o) => o.id === (s.sort ?? 'updated'))?.label)}</h2>
            <button type="button" className="link" onClick={() => set({ all: false, platform: undefined, family: undefined, kind: undefined, status: undefined, hideInactive: undefined })}>{tr('Volver a Explorar', 'Back to Explore')}</button>
          </div>
          <CatalogGrid filter={{ ...base, sort: s.sort === 'title' ? undefined : (s.sort ?? 'updated') }} showStatus={showStatus}
            empty={tr('No hay juegos con estos filtros.', 'No games match these filters.')} />
        </section>
      ) : (
        <>
          <Shelf title={tr('Novedades', 'Latest')} filter={{ ...base, sort: 'updated' }} showStatus={showStatus} onAll={() => set({ all: true, sort: 'updated' })} />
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
                        <li key={p.slug}><button type="button" className="console-link" onClick={() => set({ platform: p.slug, family: undefined, sort: s.sort ?? 'updated' })}>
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
