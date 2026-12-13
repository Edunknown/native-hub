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
import type { ImportPreview, Installation, RescanResult } from '../lib/types'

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
  if (i.updateAvailable) return <span className="upd"><span className="udot" /><span className="mono">{i.releaseTag ?? '?'} → {i.latestTag}</span></span>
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

/** Busca en la carpeta de juegos lo que falta en la biblioteca. */
function RescanButton({ onResult }: { onResult: (r: RescanResult | null, err: string | null) => void }) {
  const task = useTask()
  const lib = useLibrary()
  const [busy, setBusy] = useState(false)
  const start = async () => {
    setBusy(true)
    onResult(null, null)
    try {
      const r = await task({ title: tr('Buscando juegos', 'Looking for games'), steps: [tr('Revisando la carpeta de juegos', 'Checking the games folder'), tr('Revisando lo descargado', 'Checking your downloads'), tr('Añadiendo los que faltan', 'Adding the missing ones')], minMs: 900 }, () => api.rescan())
      if (r.added.length > 0) lib.reload()
      onResult(r, null)
    } catch (e) { onResult(null, String(e)) } finally { setBusy(false) }
  }
  return <button type="button" className="link strong" disabled={busy} onClick={start} title={tr('Busca en la carpeta de juegos y en Descargas los que aún no están en la biblioteca', 'Looks in the games folder and in Downloads for games not yet in the library')}>{tr('Actualizar', 'Refresh')}</button>
}

function RescanNote({ result, onImport, onClose }: { result: RescanResult; onImport: (path: string) => void; onClose: () => void }) {
  const { added, unknown, failed } = result
  const nothing = added.length === 0 && unknown.length === 0 && failed.length === 0
  return (
    <div className="rescan-note">
      {nothing && <p className="muted">{tr('No hay juegos nuevos en la carpeta de juegos ni en Descargas.', 'No new games in the games folder or in Downloads.')}</p>}
      {added.length > 0 && (
        <p className="yes">{added.length === 1 ? tr('Añadido a la biblioteca:', 'Added to the library:') : tr('Añadidos a la biblioteca:', 'Added to the library:')} {added.map((a) => a.title).join(', ')}</p>
      )}
      {unknown.length > 0 && (
        <>
          <p className="note-line">{tr('Estas carpetas no se llaman como ningún proyecto. Revísalas para decir qué juego es cada una:', 'These folders are not named after any project. Review them to say which game each one is:')}</p>
          <ul className="rescan-list">
            {unknown.map((u) => (
              <li key={u.path}><button type="button" className="link" onClick={() => onImport(u.path)}>{u.name}</button></li>
            ))}
          </ul>
        </>
      )}
      {failed.map((f) => <p key={f.path} className="warn">{f.path}: {f.error}</p>)}
      <button type="button" className="link" onClick={onClose}>{tr('Cerrar', 'Close')}</button>
    </div>
  )
}

export function Library() {
  const lib = useLibrary()
  const { items } = lib
  const { go } = useNav()
  const { platformOf, modCount } = useCatalog()
  const [preview, setPreview] = useState<ImportPreview | null>(null)
  const [filter, setFilter] = useState<Filter>('all')
  const [rescan, setRescan] = useState<RescanResult | null>(null)
  const [rescanErr, setRescanErr] = useState<string | null>(null)
  const task = useTask()
  const review = async (path: string) => {
    setRescanErr(null)
    try {
      const p = await task({ title: tr('Mirando la carpeta', 'Looking at the folder'), steps: [tr('Contando los archivos', 'Counting the files'), tr('Buscando ejecutables', 'Finding executables'), tr('Buscando el proyecto en el catálogo', 'Finding the project in the catalog')], minMs: 1200 }, () => api.importPreview(path))
      setRescan((r) => r && { ...r, unknown: r.unknown.filter((u) => u.path !== path) })
      setPreview(p)
    } catch (e) { setRescanErr(String(e)) }
  }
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
          {isTauri && <RescanButton onResult={(r, e) => { setRescan(r); setRescanErr(e) }} />}
          {isTauri && !preview && <ImportButton onPreview={setPreview} />}
        </div>
      </div>
      {rescanErr && <ErrorNote error={rescanErr} />}
      {rescan && !preview && <RescanNote result={rescan} onImport={review} onClose={() => setRescan(null)} />}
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
                label={p ? platformOf(p.platform)?.name ?? p.platform : null} mods={p ? modCount(p.game) : 0}
                meta={cardMeta(i, lib.isRunning(i.id))}
                action={i.updateAvailable && i.state === 'ready' && !lib.isRunning(i.id)
                  ? <button type="button" className="link gcard-act" onClick={() => go({ name: 'game', slug: p?.game ?? i.project, project: i.project, update: true })}>{tr('Actualizar', 'Update')}</button>
                  : undefined}
                onOpen={() => go({ name: 'game', slug: p?.game ?? i.project, project: i.project })} />
            )
          })}
        </div>
      )}
    </main>
  )
}
