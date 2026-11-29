// Importar a la biblioteca un proyecto que ya estaba instalado en otra carpeta: se elige la
// carpeta, se propone a qué proyecto del catálogo corresponde (el usuario confirma), y se mueve
// a la carpeta de juegos de NATIVE HUB solo cuando el usuario lo pide. Nada se ejecuta.

import { useEffect, useState } from 'react'
import { useLibrary } from '../app/library'
import { useTask } from '../app/task'
import { api } from '../lib/api'
import { fmtNum, fmtSize } from '../lib/format'
import type { ImportCandidate, ImportMode, ImportPreview } from '../lib/types'
import { tr } from '../lib/i18n'
import { ErrorNote } from './ErrorNote'

function ProjectSearch({ onPick }: { onPick: (slug: string) => void }) {
  const [q, setQ] = useState('')
  const [items, setItems] = useState<{ slug: string; name: string; gameTitle: string }[]>([])
  useEffect(() => {
    if (q.trim().length < 2) return
    const t = setTimeout(() => { api.search(q, 8).then(setItems, () => setItems([])) }, 200)
    return () => clearTimeout(t)
  }, [q])
  return (
    <div className="import-search">
      <label className="search">
        <input type="search" value={q} onChange={(e) => setQ(e.target.value)} placeholder={tr('Buscar el proyecto en el catálogo', 'Search the catalog for the project')} />
      </label>
      {q.trim().length >= 2 && items.length > 0 && (
        <ul className="exe-list">
          {items.map((p) => (
            <li key={p.slug}><button type="button" className="link" onClick={() => { onPick(p.slug); setQ('') }}>{p.gameTitle} <span className="muted">· {p.name}</span></button></li>
          ))}
        </ul>
      )}
    </div>
  )
}

export function ImportPanel({ preview, onClose }: { preview: ImportPreview; onClose: () => void }) {
  const lib = useLibrary()
  const task = useTask()
  const [options, setOptions] = useState<ImportCandidate[]>(preview.candidates)
  const first = preview.candidates.find((c) => !c.installed)
  const [chosen, setChosen] = useState<string | null>(first?.slug ?? null)
  const [mode, setMode] = useState<ImportMode>(preview.programFiles ? 'in_place' : 'move')
  const [exe, setExe] = useState<string | null>(null)
  const [searching, setSearching] = useState(preview.candidates.length === 0)
  const [err, setErr] = useState<string | null>(null)
  const [done, setDone] = useState<{ name: string; leftover: string | null; needsExe: boolean } | null>(null)
  const target = options.find((c) => c.slug === chosen) ?? null

  const pick = async (slug: string) => {
    setErr(null)
    if (!options.some((c) => c.slug === slug)) {
      try {
        const c = await api.importTarget(slug)
        setOptions((o) => [...o, c])
      } catch (e) { setErr(String(e)); return }
    }
    setChosen(slug)
    setSearching(false)
  }

  const run = async () => {
    if (!target) return
    setErr(null)
    const steps = mode === 'in_place'
      ? [tr('Comprobando la carpeta', 'Checking the folder'), tr('Añadiéndolo a la biblioteca', 'Adding it to the library')]
      : preview.sameVolume && mode === 'move'
        ? [tr('Comprobando la carpeta', 'Checking the folder'), tr('Moviéndola a la carpeta de juegos', 'Moving it to the games folder'), tr('Añadiéndolo a la biblioteca', 'Adding it to the library')]
        : [tr('Copiando los archivos', 'Copying the files'), tr('Comprobando que la copia está completa', 'Checking the copy is complete'), ...(mode === 'move' ? [tr('Borrando la carpeta original', 'Deleting the original folder')] : []), tr('Añadiéndolo a la biblioteca', 'Adding it to the library')]
    try {
      const inst = await task({ title: `${tr('Importando', 'Importing')} ${target.name}`, steps, minMs: 1600, done: tr('En la biblioteca', 'In the library') }, () => api.importFolder({ source: preview.source, project: target.slug, mode, executable: exe }))
      setDone({ name: target.name, leftover: inst.leftover, needsExe: inst.state !== 'ready' })
      lib.reload()
    } catch (e) { setErr(String(e)) }
  }

  const verb = mode === 'move' ? tr('Mover e importar', 'Move and import') : mode === 'copy' ? tr('Copiar e importar', 'Copy and import') : tr('Añadir a la biblioteca', 'Add to the library')

  return (
    <div className="panel">
      <div className="panel-head">
        <div>
          <div className="eyebrow">{tr('Importar', 'Import')}</div>
          <p className="panel-title">{preview.folderName}</p>
          <div className="mono muted ellipsis-wide" title={preview.source}>{preview.source}</div>
          <div className="note-line">{fmtNum(preview.files)} {tr('archivos', 'files')} · {fmtSize(preview.bytes)}</div>
        </div>
        <button type="button" className="link" onClick={onClose}>{done ? tr('Cerrar', 'Close') : tr('Cancelar', 'Cancel')}</button>
      </div>

      {done ? (
        <>
          <p className="yes">{done.name} {tr('ya está en tu biblioteca.', 'is now in your library.')}</p>
          {done.needsExe && <p className="note-line">{tr('Falta elegir el ejecutable: hazlo en su fila de la biblioteca.', 'The executable still has to be chosen: do it in its library row.')}</p>}
          {done.leftover && <ErrorNote error={done.leftover} />}
          <p className="note-line">{tr('No sé qué versión tenías instalada, así que la biblioteca la marca como desconocida. Desde su fila puedes pasar a la última; tus partidas y tu configuración se conservan.', 'The installed version is not known, so the library marks it as unknown. From its row you can move to the latest one; your saves and settings are kept.')}</p>
        </>
      ) : (
        <>
          {preview.warnings.map((w) => <p key={w} className="note-line">{w}</p>)}

          <div>
            <div className="eyebrow">{tr('¿Qué proyecto es?', 'Which project is it?')}</div>
            {options.length === 0 && <p className="note-line">{tr('No he reconocido la carpeta. Búscalo en el catálogo.', 'The folder was not recognised. Search for it in the catalog.')}</p>}
            <ul className="import-picks">
              {options.map((c) => (
                <li key={c.slug}>
                  <button type="button" className="import-pick" aria-pressed={chosen === c.slug} disabled={c.installed} onClick={() => setChosen(c.slug)}>
                    <span className="game">{c.gameTitle}</span> <span className="muted">· {c.name}</span>
                    {c.installed && <span className="muted"> · {tr('ya está en la biblioteca', 'already in the library')}</span>}
                  </button>
                  {c.reasons.length > 0 && <div className="note-line">{c.reasons.join(' · ')}</div>}
                </li>
              ))}
            </ul>
            {searching
              ? <ProjectSearch onPick={pick} />
              : <button type="button" className="link" onClick={() => setSearching(true)}>{tr('No es ninguno de estos', 'It is none of these')}</button>}
          </div>

          {preview.executables.length > 1 && (
            <div>
              <div className="eyebrow">{tr('Ejecutable', 'Executable')}</div>
              <ul className="import-picks">
                <li><button type="button" className="import-pick" aria-pressed={exe === null} onClick={() => setExe(null)}>{tr('Detectarlo solo (si hay dudas, te preguntaré)', 'Detect it (you will be asked if unsure)')}</button></li>
                {preview.executables.map((e) => (
                  <li key={e}><button type="button" className="import-pick mono" aria-pressed={exe === e} onClick={() => setExe(e)}>{e}</button></li>
                ))}
              </ul>
            </div>
          )}

          {target && (
            <div>
              <div className="eyebrow">{tr('Qué hacer con la carpeta', 'What to do with the folder')}</div>
              <ul className="import-picks">
                <li><button type="button" className="import-pick" aria-pressed={mode === 'move'} onClick={() => setMode('move')}>{tr('Moverla a la carpeta de juegos', 'Move it to the games folder')}</button></li>
                <li><button type="button" className="import-pick" aria-pressed={mode === 'copy'} onClick={() => setMode('copy')}>{tr('Copiarla y dejar el original', 'Copy it and keep the original')}</button></li>
                <li><button type="button" className="import-pick" aria-pressed={mode === 'in_place'} onClick={() => setMode('in_place')}>{tr('Dejarla donde está', 'Leave it where it is')}</button></li>
              </ul>
              <p className="note-line">
                {mode === 'in_place'
                  ? tr('Se añade a la biblioteca sin mover nada. Desinstalar desde NATIVE HUB no borrará esa carpeta.', 'It is added to the library without moving anything. Uninstalling from NATIVE HUB will not delete that folder.')
                  : <>
                      {mode === 'move' ? tr('Se moverá a', 'It will be moved to') : tr('Se copiará a', 'It will be copied to')} <span className="mono">{target.targetDir}</span>.{' '}
                      {mode === 'move' && preview.sameVolume
                        ? tr('Está en la misma unidad, así que es instantáneo y no se copia nada.', 'It is on the same drive, so it is instant and nothing is copied.')
                        : mode === 'move'
                          ? tr('Está en otra unidad: primero se copia, se comprueba que no falta nada y solo entonces se borra el original.', 'It is on another drive: it is copied first, checked that nothing is missing, and only then is the original deleted.')
                          : tr('Se comprueba que la copia está completa.', 'The copy is checked to be complete.')}{' '}
                      {tr('Partidas, configuración y mods que tenga dentro van con él.', 'Saves, settings and mods inside it go with it.')}
                    </>}
                {' '}{tr('Cierra el juego antes. Si algo falla, el original queda como estaba. Nada se ejecuta.', 'Close the game first. If anything fails, the original is left as it was. Nothing is run.')}
              </p>
            </div>
          )}

          <div className="actions">
            <button type="button" className="btn-primary" disabled={!target || target.installed} onClick={run}>{verb}</button>
            <button type="button" className="link" onClick={onClose}>{tr('Cancelar', 'Cancel')}</button>
          </div>
        </>
      )}
      {err && <ErrorNote error={err} />}
    </div>
  )
}
