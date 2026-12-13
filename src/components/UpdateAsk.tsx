// «Hay una versión nueva»: after looking for new versions of an installed recomp, asks whether to
// update now. Nothing is downloaded or replaced without a yes; with «Ahora no» the game keeps its
// «Actualizar» button in its page and in the Library, to update whenever the user wants.

import { useEffect } from 'react'
import type { Installation } from '../lib/types'
import { tr } from '../lib/i18n'

export function UpdateAsk({ inst, onYes, onNo }: { inst: Installation; onYes: () => void; onNo: () => void }) {
  const p = inst.projectData
  const name = p?.gameTitle ?? p?.name ?? inst.project

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => { if (e.key === 'Escape') onNo() }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [onNo])

  return (
    <div className="task-backdrop" role="dialog" aria-modal="true" aria-labelledby="ask-title" aria-describedby="ask-body"
      onClick={(e) => { if (e.target === e.currentTarget) onNo() }}>
      <div className="ask">
        <div className="eyebrow">{tr('Versión nueva', 'New version')}</div>
        <h1 id="ask-title" className="ask-title">{tr('¿Actualizar', 'Update')} {name}?</h1>
        <p className="ask-tags mono">
          <span className="muted">{inst.releaseTag ?? '?'}</span>
          <span className="faint" aria-hidden="true">→</span>
          <span className="yes-plain">{inst.latestTag}</span>
        </p>
        <p id="ask-body" className="ask-body">
          {tr(
            'Se descarga la versión nueva desde la release oficial. Antes de reemplazar nada verás qué cambia, y tus partidas y tu configuración se conservan.',
            'The new version is downloaded from the official release. Before anything is replaced you will see what changes, and your saves and settings are kept.',
          )}
        </p>
        <div className="actions">
          <button type="button" className="btn-primary" onClick={onYes} autoFocus>{tr('Actualizar', 'Update')}</button>
          <button type="button" className="btn-line" onClick={onNo}>{tr('Ahora no', 'Not now')}</button>
        </div>
        <p className="note-line">{tr('Si eliges «Ahora no», podrás actualizar cuando quieras con el botón «Actualizar» de la ficha o de la biblioteca.', 'If you choose "Not now", you can update whenever you want with the "Update" button in the game page or the library.')}</p>
      </div>
    </div>
  )
}
