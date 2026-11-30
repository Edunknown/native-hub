import { useEffect, useState } from 'react'
import { useLive } from '../app/live'
import { useLibrary } from '../app/library'
import { useNav } from '../app/nav'
import { ProjectRow } from '../components/ProjectRow'
import { api } from '../lib/api'
import { fmtDate, fmtNum } from '../lib/format'
import type { UpdateEvent, UpdateKind } from '../lib/types'
import { locale, tr } from '../lib/i18n'

const GROUPS: { kind: UpdateKind; title: string }[] = [
  { kind: 'new_version', title: tr('Nuevas versiones', 'New versions') },
  { kind: 'windows_build', title: tr('Ahora se pueden jugar', 'Now playable') },
  { kind: 'withdrawn', title: tr('Releases retiradas', 'Withdrawn releases') },
  { kind: 'repo_missing', title: tr('Repositorios que ya no están', 'Repositories that are gone') },
  { kind: 'abandoned', title: tr('Proyectos abandonados', 'Abandoned projects') },
]

export function JobBar() {
  const { progress, cancel } = useLive()
  if (!progress) return null
  const pct = progress.total ? Math.round((progress.done / progress.total) * 100) : 0
  return (
    <div className="jobbar">
      <span>{progress.job === 'scan' ? tr('Buscando proyectos nuevos', 'Searching for new projects') : progress.job === 'sync' ? tr('Sincronizando con Recompendium', 'Syncing with Recompendium') : progress.job === 'catalog' ? tr('Actualizando el catálogo', 'Updating the catalog') : tr('Comprobando releases', 'Checking releases')}</span>
      <span className="bar"><i style={{ width: `${pct}%` }} /></span>
      <span className="num">{progress.done} / {progress.total}</span>
      {progress.current && <span className="mono muted ellipsis">{progress.current}</span>}
      <button type="button" className="link" onClick={cancel}>{tr('Cancelar', 'Cancel')}</button>
    </div>
  )
}

export function QuotaLine() {
  const { status } = useLive()
  const r = status?.rateLimit
  if (!r) return <span className="muted">{tr('Cuota de GitHub: sin datos todavía', 'GitHub quota: no data yet')}</span>
  const reset = new Date(r.reset * 1000)
  const expired = reset.getTime() < Date.now()
  return (
    <span className="num">
      {tr('Cuota de GitHub', 'GitHub quota')}: {expired ? <>{tr('renovada', 'reset')}</> : <>{fmtNum(r.remaining)} {tr('de', 'of')} {fmtNum(r.limit)} {tr('consultas, se renueva a las', 'requests, resets at')} {reset.toLocaleTimeString(locale, { hour: '2-digit', minute: '2-digit' })}</>}
      {status?.tokenConfigured ? tr(' · con token', ' · with token') : tr(' · sin token', ' · no token')}
    </span>
  )
}

export function Updates() {
  const live = useLive()
  const lib = useLibrary()
  const { go } = useNav()
  const mine = lib.items.filter((i) => i.updateAvailable)
  const { status, version } = live
  const [events, setEvents] = useState<UpdateEvent[] | null>(null)

  useEffect(() => {
    api.updateEvents(200).then((e) => {
      setEvents(e)
      if (e.some((x) => !x.seen)) api.markEventsSeen().then(live.reload, () => {})
    }, () => setEvents([]))
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [version])

  return (
    <main className="content">
      <div className="page-head">
        <h1 className="page-title">{tr('Historial de cambios', 'Change history')}</h1>
      </div>
      {status?.unsupported && <p className="empty">{tr('Solo en la app de escritorio.', 'Desktop app only.')}</p>}

      {mine.length > 0 && (
        <section>
          <div className="sec-head"><h2>{tr('Tus juegos con versión nueva', 'Your games with a new version')}</h2><button type="button" onClick={() => go({ name: 'library' })}>{tr('Ir a la biblioteca', 'Go to the library')}</button></div>
          <ul className="list">
            {mine.map((i) => (
              <ProjectRow key={i.id} project={i.projectData}
                end={<span className="mono">{i.releaseTag} → <span className="yes-plain">{i.latestTag}</span></span>} />
            ))}
          </ul>
        </section>
      )}

      {GROUPS.map(({ kind, title }) => {
        const list = (events ?? []).filter((e) => e.kind === kind)
        if (!list.length) return null
        return (
          <section key={kind}>
            <div className="sec-head"><h2>{title}</h2><span className="aside">{list.length}</span></div>
            <ul className="list">
              {list.map((e) => (
                <ProjectRow key={e.id} project={e.project}
                  end={<>
                    {e.toTag && <span className="mono">{e.fromTag ? `${e.fromTag} → ` : ''}<span className="yes-plain">{e.toTag}</span></span>}
                    <span className="num">{fmtDate(e.detectedAt)}{!e.seen && <span className="flag">{tr(' nuevo', ' new')}</span>}</span>
                  </>} />
              ))}
            </ul>
          </section>
        )
      })}
      {events && events.length === 0 && !status?.unsupported && (
        <p className="empty">{tr('Todavía no se ha detectado ningún cambio. Las novedades aparecerán aquí después de cada comprobación.', 'No changes detected yet. News will show up here after each check.')}</p>
      )}
    </main>
  )
}
