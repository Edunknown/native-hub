import { IconFilter } from '../app/icons'
import { kindLabel, statusLabel } from '../lib/format'
import { tr } from '../lib/i18n'
import { advancedCount, KINDS, STATUSES, toggleIn, type Advanced, type Sort } from '../lib/filters'
import { Popover } from './Popover'

/** Icon-only button that opens the advanced filters of Explore. Changes apply at once. */
export function FilterManager({ value, onChange, onReview }: {
  value: Advanced
  onChange: (patch: Advanced) => void
  onReview: () => void
}) {
  const n = advancedCount(value)
  const SORTS: { id: Sort; label: string }[] = [
    { id: 'updated', label: tr('Novedades', 'Latest') },
    { id: 'stars', label: tr('Más populares', 'Most popular') },
    { id: 'newest', label: tr('Recién llegados', 'Just added') },
    { id: 'title', label: tr('Por nombre', 'By name') },
  ]
  const sort = value.sort ?? 'updated'

  return (
    <Popover className="fm" label={tr('Filtros avanzados', 'Advanced filters')}
      trigger={({ open, toggle: t, props }) => (
        <button type="button" className={`icon-btn${n ? ' on' : ''}${open ? ' open' : ''}`} {...props} onClick={t}
          aria-label={n ? tr(`Filtros avanzados, ${n} activos`, `Advanced filters, ${n} on`) : tr('Filtros avanzados', 'Advanced filters')}
          title={tr('Filtros avanzados', 'Advanced filters')}>
          <IconFilter />
          {n > 0 && <span className="icon-count num">{n}</span>}
        </button>
      )}>
      {(close) => (
        <div className="fm-body">
          <div className="fm-head">
            <h3>{tr('Filtros', 'Filters')}</h3>
            <button type="button" className="link" disabled={!n && sort === 'updated'}
              onClick={() => onChange({ kinds: undefined, statuses: undefined, hideInactive: undefined, sort: undefined })}>{tr('Restablecer', 'Reset')}</button>
          </div>

          <section className="fm-sec">
            <p className="fm-label">{tr('Ordenar por', 'Sort by')}</p>
            <div className="fm-seg" role="radiogroup" aria-label={tr('Ordenar por', 'Sort by')}>
              {SORTS.map((o) => (
                <button key={o.id} type="button" role="radio" aria-checked={sort === o.id} onClick={() => onChange({ sort: o.id === 'updated' ? undefined : o.id })}>{o.label}</button>
              ))}
            </div>
          </section>

          <div className="fm-cols">
            <section className="fm-sec">
              <p className="fm-label">{tr('Tipo de proyecto', 'Project type')}</p>
              <ul className="fm-list">
                {KINDS.map((k) => (
                  <li key={k}><button type="button" role="checkbox" className="fm-check" aria-checked={Boolean(value.kinds?.includes(k))}
                    onClick={() => onChange({ kinds: toggleIn(value.kinds, k) })}><i />{kindLabel[k]}</button></li>
                ))}
              </ul>
            </section>
            <section className="fm-sec">
              <p className="fm-label">{tr('Estado del desarrollo', 'Development status')}</p>
              <ul className="fm-list">
                {STATUSES.map((x) => (
                  <li key={x}><button type="button" role="checkbox" className="fm-check" aria-checked={Boolean(value.statuses?.includes(x))}
                    onClick={() => onChange({ statuses: toggleIn(value.statuses, x) })}><i />{statusLabel[x]}</button></li>
                ))}
              </ul>
            </section>
          </div>

          <section className="fm-sec">
            <button type="button" role="switch" className="fm-switch" aria-checked={Boolean(value.hideInactive)} onClick={() => onChange({ hideInactive: value.hideInactive ? undefined : true })}>
              <i /><span>{tr('Ocultar abandonados y retirados', 'Hide abandoned and taken down')}</span>
            </button>
          </section>

          <div className="fm-foot">
            <button type="button" className="link" onClick={() => { close(); onReview() }}>{tr('Proyectos por revisar', 'Projects to review')} ›</button>
            <button type="button" className="btn-line" onClick={close}>{tr('Listo', 'Done')}</button>
          </div>
        </div>
      )}
    </Popover>
  )
}
