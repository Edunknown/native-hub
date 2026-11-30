import { useState } from 'react'
import { useLibrary } from '../app/library'
import { useTask } from '../app/task'
import { useNav } from '../app/nav'
import { useCatalog } from '../app/catalog'
import { api, isTauri, pickPath } from '../lib/api'
import { locale, tr } from '../lib/i18n'
import { ErrorNote } from '../components/ErrorNote'
import { ImportPanel } from '../components/ImportPanel'
import { GameCard } from '../components/GameCard'
import type { ImportPreview, Installation } from '../lib/types'

type Filter = 'all' | 'updates' | 'name'

const rel = new Intl.RelativeTimeFormat(locale, { numeric: 'auto' })
function ago(iso: string) {
  const days = Math.round((new Date(iso).setHours(0, 0, 0, 0) - new Date().setHours(0, 0, 0, 0)) / 86400000)
  if (days > -7) return rel.format(days, 'day')
  if (days > -60) return rel.format(Math.round(days / 7), 'week')
  return rel.format(Math.round(days / 30), 'month')
}

function cardMeta(i: Installation, running: boolean) {
  if (running) return <span className="yes-plain">{tr('Jugando', 'Playing')}</span>
  if (i.state !== 'ready') return <span className="warn">{tr('Falta un paso', 'One step left')}</span>
  if (i.updateAvailable) return <span className="upd"><span className="udot" />{tr('Actualización', 'Update')}</span>
  if (i.lastPlayedAt) { const s = ago(i.lastPlayedAt); return s.charAt(0).toUpperCase() + s.slice(1) }
  return tr('Sin jugar', 'Not played yet')
}

function ImportButton({ onPreview }: { onPreview: (p: ImportPreview) => void }) {
  const task = useTask()
  const [err, setErr] = useState<string | null>(null)
  const start = async () => {
    setErr(null)
    const path = await pickPath({ directory: true, title: tr('Elige la carpeta del juego que ya tenías instalado', 'Choose the folder of the game you already had installed') })
    if (!path) return
    try {
      const p = await task({ title: tr('Mirando la carpeta', 'Looking at the folder'), steps: [tr('Contando los archivos', 'Counting the files'), tr('Buscando ejecutables', 'Finding executables'), tr('Buscando el proyecto en el catálogo', 'Finding the project in the catalog')], minMs: 1200 }, () => api.importPreview(path))
      onPreview(p)
    } catch (e) { setErr(String(e)) }
  }
  return (
    <>
      <button type="button" className="link strong" onClick={start}>+ {tr('Añadir un juego que ya tengo', 'Add a game I already have')}</button>
      {err && <ErrorNote error={err} />}
    </>
  )
}

export function Library() {
  const lib = useLibrary()
  const { items } = lib
  const { go } = useNav()
  const { platformOf } = useCatalog()
  const [preview, setPreview] = useState<ImportPreview | null>(null)
  const [filter, setFilter] = useState<Filter>('all')
  const updates = items.filter((i) => i.updateAvailable).length
  const time = (i: Installation) => i.lastPlayedAt ?? i.installedAt
  const shown = (filter === 'updates' ? items.filter((i) => i.updateAvailable) : items)
    .slice().sort((a, b) => filter === 'name'
      ? (a.projectData?.gameTitle ?? a.project).localeCompare(b.projectData?.gameTitle ?? b.project)
      : time(b).localeCompare(time(a)))
  return (
    <main className="content">
      <div className="page-head">
        <h1 className="page-title">{tr('Biblioteca', 'Library')}</h1>
        {items.length > 0 && <span className="muted num">{items.length} {items.length === 1 ? tr('juego', 'game') : tr('juegos', 'games')}</span>}
        <div className="page-head-end">
          {items.length > 1 && (
            <div className="seg-text" role="group" aria-label={tr('Mostrar', 'Show')}>
              <button type="button" aria-pressed={filter === 'all'} onClick={() => setFilter('all')}>{tr('Recientes', 'Recent')}</button>
              {updates > 0 && <button type="button" aria-pressed={filter === 'updates'} onClick={() => setFilter('updates')}>{tr('Con actualización', 'With an update')} · {updates}</button>}
              <button type="button" aria-pressed={filter === 'name'} onClick={() => setFilter('name')}>{tr('Por nombre', 'By name')}</button>
            </div>
          )}
          {isTauri && !preview && <ImportButton onPreview={setPreview} />}
        </div>
      </div>
      {preview && <ImportPanel key={preview.source} preview={preview} onClose={() => setPreview(null)} />}
      {!isTauri && items.length === 0 ? (
        <p className="empty">{tr('La biblioteca solo funciona en la app de escritorio.', 'The library only works in the desktop app.')}</p>
      ) : items.length === 0 ? (
        <div className="empty-state">
          <p className="empty-title">{tr('Aún no tienes juegos', 'No games yet')}</p>
          <p className="muted">{tr('Busca uno en Explorar y pulsa «Descargar». Si ya tienes alguno en tu PC, añádelo desde aquí.', 'Find one in Explore and press "Download". If you already have one on your PC, add it from here.')}</p>
          <div className="actions"><button type="button" className="btn-primary" onClick={() => go({ name: 'discover' })}>{tr('Explorar juegos', 'Explore games')}</button></div>
        </div>
      ) : (
        <div className="cards">
          {shown.map((i) => {
            const p = i.projectData
            return (
              <GameCard key={i.id} cover={p?.cover} title={p?.gameTitle ?? i.project} platform={platformOf(p?.platform ?? '')?.short}
                meta={cardMeta(i, lib.isRunning(i.id))}
                onOpen={() => go({ name: 'game', slug: p?.game ?? i.project, project: i.project })} />
            )
          })}
        </div>
      )}
    </main>
  )
}
