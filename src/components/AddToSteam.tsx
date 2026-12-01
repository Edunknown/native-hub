// «Add to Steam» (Windows, Linux, Steam Deck): adds NATIVE HUB or an installed game to Steam as
// a non-Steam game, with artwork (cover, header, icon), so it opens from the Steam Library.

import { useState } from 'react'
import { api } from '../lib/api'
import { tr } from '../lib/i18n'
import { platform } from '../lib/platform'
import { ErrorNote } from './ErrorNote'

type Phase = { kind: 'idle' } | { kind: 'busy' } | { kind: 'running' } | { kind: 'done'; restarted: boolean } | { kind: 'error'; error: string }

export function AddToSteam({ installation, label }: { installation?: number; label?: string }) {
  const [phase, setPhase] = useState<Phase>({ kind: 'idle' })
  const add = (restart: boolean) => {
    setPhase({ kind: 'busy' })
    api.steamAdd(installation ?? null, restart).then(
      (r) => setPhase({ kind: 'done', restarted: r.restarted }),
      (e) => {
        const msg = String(e)
        setPhase(msg.includes('STEAM_RUNNING') ? { kind: 'running' } : { kind: 'error', error: msg })
      },
    )
  }
  return (
    <span className="add-steam">
      <button type="button" className="link" disabled={phase.kind === 'busy'} onClick={() => add(false)}>
        {phase.kind === 'busy' ? tr('Añadiendo a Steam…', 'Adding to Steam…') : (label ?? tr('Añadir a Steam', 'Add to Steam'))}
      </button>
      {phase.kind === 'running' && (
        platform.gameMode
          ? <span className="note-line">{tr('Steam tiene que estar cerrado para añadirlo, y en el modo Juego no se puede cerrar. Hazlo desde el modo Escritorio.', 'Steam has to be closed to add it, and it cannot be closed in game mode. Do it from desktop mode.')}</span>
          : (
            <span className="cand-actions">
              <span>{tr('Steam está abierto y, al cerrarse, borraría el acceso nuevo. ¿Cerrar Steam, añadirlo y volver a abrirlo?', 'Steam is open and would drop the new shortcut when it closes. Close Steam, add it and open Steam again?')}</span>
              <button type="button" className="btn-primary" onClick={() => add(true)}>{tr('Sí, cerrar Steam', 'Yes, close Steam')}</button>
              <button type="button" className="link" onClick={() => setPhase({ kind: 'idle' })}>{tr('Cancelar', 'Cancel')}</button>
            </span>
          )
      )}
      {phase.kind === 'done' && (
        <span className="note-line yes">
          {tr('Añadido a Steam con su portada, cabecera e icono. Está en la Biblioteca de Steam, en «No de Steam».', 'Added to Steam with its cover, header and icon. It is in the Steam Library, under "Non-Steam".')}
          {phase.restarted ? ` ${tr('Steam se ha vuelto a abrir.', 'Steam has been opened again.')}` : ` ${tr('Lo verás la próxima vez que abras Steam.', 'You will see it the next time you open Steam.')}`}
        </span>
      )}
      {phase.kind === 'error' && <ErrorNote error={phase.error} />}
    </span>
  )
}
