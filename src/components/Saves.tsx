// Save games synced between the PC and the Steam Deck (local network only). The PC compares
// both every minute while the Deck is on, before a game opens and after it closes. When both
// changed, the user chooses; the other copy is always kept as a backup.

import { useEffect, useState } from 'react'
import { api, isTauri, onSavesSynced, pickPath } from '../lib/api'
import { fmtDateTime } from '../lib/format'
import { tr } from '../lib/i18n'
import type { SavesInfo, SavesReport, SavesSettings } from '../lib/types'
import { ErrorNote } from './ErrorNote'

const when = (secs: number | null | undefined) => (secs ? fmtDateTime(new Date(secs * 1000).toISOString()) : '?')

/** Library: where a game keeps its saves, last sync and, if both changed, the choice. */
export function SavesRow({ installation, highlight }: { installation: number; highlight?: boolean }) {
  const [info, setInfo] = useState<SavesInfo | null>(null)
  const [busy, setBusy] = useState(false)
  const [err, setErr] = useState<string | null>(null)
  const reload = () => api.savesInfo(installation).then(setInfo, () => {})
  useEffect(() => {
    const load = () => api.savesInfo(installation).then(setInfo, () => {})
    load()
    let off: (() => void) | undefined
    onSavesSynced(load).then((f) => { off = f })
    return () => off?.()
  }, [installation])
  if (!info) return null
  const keep = (k: 'pc' | 'deck') => {
    setBusy(true); setErr(null)
    api.savesSyncNow(info.project, k).then(reload, (e) => setErr(String(e))).finally(() => setBusy(false))
  }
  const choose = () => pickPath({ directory: true, title: tr('Carpeta de partidas', 'Saves folder') }).then((p) => { if (p) api.setSavesPath(installation, p).then(setInfo, (e) => setErr(String(e))) })
  return (
    <div className={`saves${highlight ? ' saves-attention' : ''}`}>
      {info.conflict && (
        <p className="cand-actions">
          <span className="flag">
            {tr('Las partidas han cambiado en los dos equipos', 'The saves changed on both computers')}
            {` (PC ${when(info.conflict.pcModified)}, Steam Deck ${when(info.conflict.deckModified)}). `}
            {tr('¿Con cuál te quedas? La otra se guarda como copia.', 'Which do you keep? The other is kept as a backup.')}
          </span>
          <button type="button" className="btn-primary" disabled={busy} onClick={() => keep('pc')}>{tr('La del PC', 'The PC one')}</button>
          <button type="button" className="btn-primary" disabled={busy} onClick={() => keep('deck')}>{tr('La de la Steam Deck', 'The Steam Deck one')}</button>
        </p>
      )}
      <p className="note-line">
        {tr('Partidas', 'Saves')}:{' '}
        {info.path
          ? <><span className="mono">{info.path}</span>{info.source === 'custom' ? ` (${tr('elegida por ti', 'chosen by you')})` : ''}{!info.hasSaves && ` · ${tr('todavía no hay', 'none yet')}`}</>
          : tr('no se sabe dónde las guarda este juego; elige la carpeta para sincronizarlas', 'it is not known where this game keeps them; choose the folder to sync them')}
        {info.lastSync && <> · {tr('sincronizadas con la Steam Deck el', 'synced with the Steam Deck on')} {fmtDateTime(info.lastSync)}</>}
      </p>
      {isTauri && (
        <p className="note-line">
          {info.path && <><button type="button" className="link" onClick={() => api.openSavesFolder(installation, false).catch((e) => setErr(String(e)))}>{tr('Abrir carpeta', 'Open folder')}</button>{' · '}</>}
          <button type="button" className="link" onClick={choose}>{tr('Elegir otra carpeta', 'Choose another folder')}</button>
          {info.source === 'custom' && <>{' · '}<button type="button" className="link" onClick={() => api.setSavesPath(installation, null).then(setInfo)}>{tr('Usar la del adaptador', 'Use the adapter one')}</button></>}
          {' · '}<button type="button" className="link" onClick={() => api.openSavesFolder(installation, true).catch((e) => setErr(String(e)))}>{tr('Copias de seguridad', 'Backups')}</button>
        </p>
      )}
      {info.error && <p className="note-line err">{info.error}</p>}
      {err && <ErrorNote error={err} />}
    </div>
  )
}

const RESULT: Record<string, () => string> = {
  sent: () => tr('enviadas a la Deck', 'sent to the Deck'),
  received: () => tr('traídas de la Deck', 'brought from the Deck'),
  same: () => tr('iguales', 'in sync'),
  conflict: () => tr('cambiadas en los dos: elige en la Biblioteca', 'changed on both: choose in the Library'),
  skip: () => tr('sin tocar', 'left alone'),
  error: () => tr('error', 'error'),
}

function Report({ r }: { r: SavesReport }) {
  const shown = r.games.filter((g) => g.result !== 'skip')
  return (
    <>
      <p className="note-line">{tr('Última comprobación con', 'Last check with')} {r.deck}: {fmtDateTime(r.at)}</p>
      {shown.length > 0 && (
        <ul className="linked">
          {shown.map((g) => (
            <li key={g.project} className={g.result === 'conflict' || g.result === 'error' ? 'flag' : ''}>
              <span className="mono">{g.project}</span> <span className="muted">· {RESULT[g.result]?.() ?? g.result}{g.result === 'error' && g.detail ? `: ${g.detail}` : ''}</span>
            </li>
          ))}
        </ul>
      )}
    </>
  )
}

/** Settings (PC): automatic sync on/off and a manual check. */
export function SavesSetting() {
  const [st, setSt] = useState<SavesSettings | null>(null)
  const [busy, setBusy] = useState(false)
  const [err, setErr] = useState<string | null>(null)
  const reload = () => api.savesSettings().then(setSt, () => {})
  useEffect(() => {
    reload()
    let off: (() => void) | undefined
    onSavesSynced(() => reload()).then((f) => { off = f })
    return () => off?.()
  }, [])
  if (!st) return <span className="tbd">…</span>
  const now = () => { setBusy(true); setErr(null); api.savesSyncNow(null, null).then(reload, (e) => setErr(String(e))).finally(() => setBusy(false)) }
  const conflicts = Object.keys(st.conflicts ?? {}).length
  return (
    <>
      <p>
        <span className="seg">
          <button type="button" aria-pressed={st.enabled} onClick={() => !st.enabled && api.savesSetEnabled(true).then(setSt)}>{tr('Automática', 'Automatic')}</button>
          <button type="button" aria-pressed={!st.enabled} onClick={() => st.enabled && api.savesSetEnabled(false).then(setSt)}>{tr('Desactivada', 'Off')}</button>
        </span>
      </p>
      <p><button type="button" className="link" disabled={busy} onClick={now}>{busy ? tr('Comprobando las partidas…', 'Checking the saves…') : tr('Sincronizar ahora', 'Sync now')}</button></p>
      {conflicts > 0 && <p className="note-line flag">{conflicts} {conflicts === 1 ? tr('juego tiene partidas cambiadas en los dos equipos: elige cuál quedarte en la Biblioteca.', 'game has saves changed on both computers: choose which to keep in the Library.') : tr('juegos tienen partidas cambiadas en los dos equipos: elige cuáles quedarte en la Biblioteca.', 'games have saves changed on both computers: choose which to keep in the Library.')}</p>}
      {st.last && <Report r={st.last} />}
      {err && <ErrorNote error={err} />}
      <p className="note-line">
        {tr(
          'Mientras el PC y la Steam Deck vinculada estén encendidos en la misma red, el PC compara cada minuto las partidas de los juegos instalados en los dos y deja cada equipo al día. También trae las de la Deck antes de abrir un juego aquí y le manda las tuyas al cerrarlo. Nunca toca las partidas de un juego abierto, siempre guarda una copia antes de reemplazarlas y, si cambiaron en los dos, te pregunta. Solo por tu red local, cifradas; nada pasa por internet. Solo entre la misma recompilación.',
          'While the PC and the linked Steam Deck are on in the same network, the PC compares every minute the saves of the games installed on both and brings each one up to date. It also brings the Deck ones before a game opens here and sends yours when it closes. It never touches the saves of an open game, always keeps a backup before replacing them and, if they changed on both, asks you. Only over your local network, encrypted; nothing goes through the internet. Only between the same recompilation.',
        )}
      </p>
    </>
  )
}
