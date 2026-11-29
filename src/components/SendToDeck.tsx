// «Send to Steam Deck»: on the PC, link a Steam Deck with the code it shows and send installed
// games to it; on the Deck, receive games from linked PCs. Everything stays on the local
// network, encrypted; the Deck only accepts games from PCs linked with its code.

import { useEffect, useState } from 'react'
import { api, onDeckEvents, onDeckSend, type DeckReceive } from '../lib/api'
import { fmtSize } from '../lib/format'
import { AddToSteam } from './AddToSteam'
import { tr } from '../lib/i18n'
import type { DeckFound, LinkedDevice, ReceiverStatus } from '../lib/types'
import { ErrorNote } from './ErrorNote'

const fmtBytes = (n: number) => fmtSize(n) ?? '0 B'

// ---------- Deck side ----------

/** Settings on the Steam Deck: receive games, show a pairing code, linked PCs. */
export function DeckReceiverSetting() {
  const [st, setSt] = useState<ReceiverStatus | null>(null)
  const [err, setErr] = useState<string | null>(null)
  const [last, setLast] = useState<DeckReceive | null>(null)
  const reload = () => api.receiverStatus().then(setSt, (e) => setErr(String(e)))
  useEffect(() => {
    reload()
    let off: (() => void) | undefined
    onDeckEvents((e) => { setLast(e); if (e.phase === 'done' || e.phase === 'linked') reload() }).then((f) => { off = f })
    return () => off?.()
  }, [])
  // The code counts down while it is shown.
  const pairingCode = st?.pairing?.code
  useEffect(() => {
    if (!pairingCode) return
    const t = setInterval(() => reload(), 15_000)
    return () => clearInterval(t)
  }, [pairingCode])
  const run = (p: Promise<ReceiverStatus>) => { setErr(null); p.then(setSt, (e) => setErr(String(e))) }
  if (!st) return <span className="tbd">…</span>
  return (
    <>
      <p>
        <span className="seg">
          <button type="button" aria-pressed={st.enabled} onClick={() => !st.enabled && run(api.receiverSet(true))}>{tr('Activado', 'On')}</button>
          <button type="button" aria-pressed={!st.enabled} onClick={() => st.enabled && run(api.receiverSet(false))}>{tr('Desactivado', 'Off')}</button>
        </span>
      </p>
      {st.enabled && st.running && <p className="note-line yes">{tr('Esperando juegos en', 'Waiting for games on')} {st.name}{st.addresses[0] ? ` · ${st.addresses[0]}` : ''}</p>}
      {st.error && <p className="err">{st.error}</p>}
      {st.pairing ? (
        <div className="pair-code">
          <p className="note-line">{tr('En el PC, abre NATIVE HUB › Ajustes › Steam Deck, elige esta Deck y escribe:', 'On the PC, open NATIVE HUB › Settings › Steam Deck, pick this Deck and type:')}</p>
          <p className="code mono" aria-label={tr('Código de vinculación', 'Pairing code')}>{st.pairing.code.slice(0, 3)} {st.pairing.code.slice(3)}</p>
          <p className="note-line">
            {tr('Caduca en', 'Expires in')} {Math.max(1, Math.ceil(st.pairing.secondsLeft / 60))} min · {tr('sirve una sola vez', 'works once')}{' · '}
            <button type="button" className="link" onClick={() => run(api.receiverPairStop())}>{tr('Cancelar', 'Cancel')}</button>
          </p>
        </div>
      ) : (
        <p><button type="button" className="link" onClick={() => run(api.receiverPairStart())}>{tr('Vincular un PC', 'Link a PC')}</button></p>
      )}
      {st.linked.length > 0 && (
        <ul className="linked">
          {st.linked.map((l) => (
            <li key={l.id}>
              {l.name} <span className="muted">· {tr('vinculado', 'linked')}</span>{' '}
              <button type="button" className="link" onClick={() => run(api.receiverForget(l.id))}>{tr('Desvincular', 'Unlink')}</button>
            </li>
          ))}
        </ul>
      )}
      {err && <ErrorNote error={err} />}
      <ReceiveLine e={last} />
      <p className="note-line">
        {tr(
          'Recibe los juegos que instalas o recompilas en tu PC, sin cables. Solo acepta juegos de los PC vinculados con un código, y todo va cifrado por tu red local. Al llegar, el juego se añade a Steam con sus imágenes; los de Windows se abren con Proton. NATIVE HUB tiene que estar abierto en la Deck mientras llega.',
          'Receives the games you install or recompile on your PC, without cables. It only accepts games from PCs linked with a code, and everything travels encrypted over your local network. When a game arrives it is added to Steam with its artwork; Windows games open with Proton. NATIVE HUB has to be open on the Deck while it arrives.',
        )}{' '}{tr('Las partidas se sincronizan solas con el PC vinculado mientras los dos estén encendidos en la misma red (lo coordina el PC).', 'Saves sync on their own with the linked PC while both are on in the same network (the PC coordinates it).')}
      </p>
    </>
  )
}

function ReceiveLine({ e }: { e: DeckReceive | null }) {
  if (!e) return null
  if (e.phase === 'error') return <ErrorNote error={e.error ?? ''} />
  if (e.phase === 'linked') return <p className="note-line yes">{tr('Vinculado con', 'Linked with')} {e.name}.</p>
  if (e.phase === 'done') {
    return (
      <p className="note-line yes">
        {e.title} {tr('ha llegado de', 'arrived from')} {e.from}.{' '}
        {e.steam === 'added'
          ? tr('Ya está en Steam, en «No de Steam»; lo verás al abrir Steam.', 'It is in Steam, under "Non-Steam"; you will see it when Steam opens.')
          : tr('Steam está abierto, así que falta añadirlo:', 'Steam is open, so it still has to be added:')}
        {e.steam !== 'added' && e.installation != null && <> <AddToSteam installation={e.installation} /></>}
      </p>
    )
  }
  const pct = e.total ? Math.floor((e.done / e.total) * 100) : 0
  return <p className="note-line">{tr('Recibiendo', 'Receiving')} {e.title ?? ''} · {fmtBytes(e.done)} / {fmtBytes(e.total)} · {pct}%</p>
}

// ---------- PC side ----------

/** Settings on the PC: link a Steam Deck with its code. */
export function DeckLinkSetting() {
  const [decks, setDecks] = useState<LinkedDevice[] | null>(null)
  const [found, setFound] = useState<DeckFound[] | null>(null)
  const [searching, setSearching] = useState(false)
  const [host, setHost] = useState('')
  const [code, setCode] = useState('')
  const [busy, setBusy] = useState(false)
  const [err, setErr] = useState<string | null>(null)
  const [ok, setOk] = useState<string | null>(null)
  useEffect(() => { api.decksList().then(setDecks, () => setDecks([])) }, [])
  const search = () => {
    setSearching(true); setErr(null)
    api.deckDiscover().then((f) => { setFound(f); if (f.length === 1) setHost(f[0].host) }, (e) => setErr(String(e))).finally(() => setSearching(false))
  }
  const pair = () => {
    setBusy(true); setErr(null); setOk(null)
    api.deckPair(host, code).then(
      (d) => { setOk(d.name); setCode(''); setFound(null); api.decksList().then(setDecks) },
      (e) => setErr(String(e)),
    ).finally(() => setBusy(false))
  }
  const digits = code.replace(/\D/g, '')
  return (
    <>
      {decks && decks.length > 0 && (
        <ul className="linked">
          {decks.map((d) => (
            <li key={d.id}>
              <span className="yes">{d.name}</span> <span className="muted mono">· {d.host}</span>{' '}
              <button type="button" className="link" onClick={() => api.deckForget(d.id).then(setDecks)}>{tr('Desvincular', 'Unlink')}</button>
            </li>
          ))}
        </ul>
      )}
      {ok && <p className="note-line yes">{tr('Vinculado con', 'Linked with')} {ok}. {tr('Ya puedes enviarle juegos desde la Biblioteca.', 'You can now send it games from the Library.')}</p>}
      <p>
        <button type="button" className="link" disabled={searching} onClick={search}>
          {searching ? tr('Buscando en la red…', 'Searching the network…') : decks?.length ? tr('Vincular otra Steam Deck', 'Link another Steam Deck') : tr('Vincular una Steam Deck', 'Link a Steam Deck')}
        </button>
      </p>
      {found && (
        <div className="pair-form">
          {found.length === 0
            ? <p className="note-line">{tr('No aparece ninguna Deck. En la Deck: NATIVE HUB › Ajustes › Recibir juegos › Vincular un PC. Si sigue sin aparecer, escribe la dirección que muestra.', 'No Deck shows up. On the Deck: NATIVE HUB › Settings › Receive games › Link a PC. If it still does not show up, type the address it shows.')}</p>
            : (
              <p className="seg">
                {found.map((f) => (
                  <button key={f.id} type="button" aria-pressed={host === f.host} onClick={() => setHost(f.host)}>{f.name} <span className="mono muted">{f.host}</span></button>
                ))}
              </p>
            )}
          <p className="pair-inputs">
            <input className="mono" value={host} onChange={(e) => setHost(e.target.value)} placeholder={tr('Dirección (192.168.1.40)', 'Address (192.168.1.40)')} aria-label={tr('Dirección de la Deck', 'Deck address')} />
            <input className="mono code-input" value={code} inputMode="numeric" maxLength={7} onChange={(e) => setCode(e.target.value)} placeholder="000 000" aria-label={tr('Código de la Deck', 'Deck code')}
              onKeyDown={(e) => e.key === 'Enter' && digits.length === 6 && host && pair()} />
            <button type="button" className="btn-primary" disabled={busy || digits.length !== 6 || !host.trim()} onClick={pair}>{busy ? tr('Vinculando…', 'Linking…') : tr('Vincular', 'Link')}</button>
          </p>
          <p className="note-line">{tr('Escribe el código de 6 cifras que aparece en la Deck. Caduca a los 10 minutos y sirve una vez.', 'Type the 6-digit code shown on the Deck. It expires after 10 minutes and works once.')}</p>
        </div>
      )}
      {err && <ErrorNote error={err} />}
      <p className="note-line">
        {tr(
          'Envía a la Steam Deck los juegos instalados o recompilados en este PC, por tu red local y cifrados. La Deck los coloca, los añade a Steam con sus imágenes y abre los de Windows con Proton. NATIVE HUB tiene que estar abierto en la Deck con «Recibir juegos» activado. Las partidas no se copian.',
          'Sends the games installed or recompiled on this PC to the Steam Deck, over your local network and encrypted. The Deck places them, adds them to Steam with their artwork and opens Windows games with Proton. NATIVE HUB has to be open on the Deck with "Receive games" on. Saves are not copied.',
        )}
      </p>
    </>
  )
}

type SendPhase =
  | { kind: 'idle' }
  | { kind: 'confirm'; files: number; bytes: number }
  | { kind: 'sending'; done: number; total: number }
  | { kind: 'done'; deck: string; steam: string }
  | { kind: 'error'; error: string }

/** Library: «Send to Steam Deck» for an installed game. */
export function SendToDeck({ installation }: { installation: number }) {
  const [decks, setDecks] = useState<LinkedDevice[] | null>(null)
  const [deck, setDeck] = useState<string>('')
  const [phase, setPhase] = useState<SendPhase>({ kind: 'idle' })
  useEffect(() => { api.decksList().then((d) => { setDecks(d); setDeck(d[0]?.id ?? '') }, () => setDecks([])) }, [])
  if (!decks) return null
  if (decks.length === 0) return <p className="note-line">{tr('Para enviarlo a tu Steam Deck, vincúlala primero en Ajustes › Steam Deck.', 'To send it to your Steam Deck, link it first in Settings › Steam Deck.')}</p>
  const plan = () => api.deckSendPlan(installation).then((p) => setPhase({ kind: 'confirm', files: p.files, bytes: p.bytes }), (e) => setPhase({ kind: 'error', error: String(e) }))
  const send = () => {
    setPhase({ kind: 'sending', done: 0, total: 0 })
    let off: (() => void) | undefined
    onDeckSend(installation, (done, total) => setPhase({ kind: 'sending', done, total })).then((f) => { off = f })
    api.deckSend(installation, deck).then(
      (r) => setPhase({ kind: 'done', deck: r.deck, steam: r.result?.steam ?? '' }),
      (e) => setPhase({ kind: 'error', error: String(e) }),
    ).finally(() => off?.())
  }
  const name = decks.find((d) => d.id === deck)?.name ?? 'Steam Deck'
  return (
    <div className="send-deck">
      {phase.kind === 'idle' && (
        <p className="note-line">
          <button type="button" className="link" onClick={plan}>{tr('Enviar a Steam Deck', 'Send to Steam Deck')}</button>
          {decks.length > 1 && (
            <span className="refine"> <select value={deck} onChange={(e) => setDeck(e.target.value)} aria-label="Steam Deck">{decks.map((d) => <option key={d.id} value={d.id}>{d.name}</option>)}</select></span>
          )}
          {' '}{tr('Copia la carpeta del juego a', 'Copies the game folder to')} {name} {tr('y la añade a Steam allí.', 'and adds it to Steam there.')}
        </p>
      )}
      {phase.kind === 'confirm' && (
        <p className="cand-actions">
          <span>{tr('Enviar', 'Send')} {phase.files} {tr('archivos', 'files')} ({fmtBytes(phase.bytes)}) {tr('a', 'to')} {name}?</span>
          <button type="button" className="btn-primary" onClick={send}>{tr('Enviar', 'Send')}</button>
          <button type="button" className="link" onClick={() => setPhase({ kind: 'idle' })}>{tr('Cancelar', 'Cancel')}</button>
        </p>
      )}
      {phase.kind === 'confirm' && <p className="note-line">{tr('Si el juego crea archivos la primera vez que se abre (por ejemplo, al elegir la ROM), ábrelo antes una vez en el PC. Las recompilaciones que guardan datos en AppData, como Zelda64Recomp, los vuelven a pedir en la Deck.', 'If the game creates files the first time it opens (for example when choosing the ROM), open it once on the PC first. Recompilations that keep data in AppData, such as Zelda64Recomp, ask for them again on the Deck.')}</p>}
      {phase.kind === 'sending' && (
        <p className="note-line">
          {tr('Enviando a', 'Sending to')} {name} · {phase.total ? `${fmtBytes(phase.done)} / ${fmtBytes(phase.total)} · ${Math.floor((phase.done / phase.total) * 100)}%` : tr('conectando…', 'connecting…')}
          {phase.total > 0 && <span className="bar"><span style={{ width: `${(phase.done / phase.total) * 100}%` }} /></span>}
        </p>
      )}
      {phase.kind === 'done' && (
        <p className="note-line yes">
          {tr('Enviado a', 'Sent to')} {phase.deck}.{' '}
          {phase.steam === 'added'
            ? tr('Ya está añadido a Steam en la Deck, en «No de Steam».', 'It is already added to Steam on the Deck, under "Non-Steam".')
            : tr('Steam estaba abierto en la Deck: allí te pide reiniciarlo para añadirlo.', 'Steam was open on the Deck: it asks there to restart it to add the game.')}
        </p>
      )}
      {phase.kind === 'error' && <><ErrorNote error={phase.error} /> <button type="button" className="link" onClick={() => setPhase({ kind: 'idle' })}>{tr('Volver a probar', 'Try again')}</button></>}
    </div>
  )
}
