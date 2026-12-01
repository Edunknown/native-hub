// Mods de Recompendium en una lista: buscar por nombre o juego y filtrar por lo que tienes.

import { useState } from 'react'
import { useCatalog } from '../app/catalog'
import { useLibrary } from '../app/library'
import { useNav } from '../app/nav'
import { ErrorNote } from '../components/ErrorNote'
import { ModRow } from '../components/ModRow'
import { api, openExternal } from '../lib/api'
import { fmtNum } from '../lib/format'
import { tr } from '../lib/i18n'
import type { Mod } from '../lib/types'
import { useAsync } from '../lib/useAsync'

type Show = 'all' | 'recomp' | 'mine'

export function Mods({ game }: { game?: string }) {
  const { summary } = useCatalog()
  const lib = useLibrary()
  const { go } = useNav()
  const [q, setQ] = useState('')
  const [show, setShow] = useState<Show>('all')
  const all = useAsync(() => (game ? api.modsForGame(game) : api.mods()), [game, summary.generatedAt])

  const installedGames = new Set(lib.items.map((i) => i.projectData?.game).filter(Boolean) as string[])
  const filter = (m: Mod) => {
    if (show === 'recomp' && !m.baseSource) return false
    if (show === 'mine' && !(m.baseProject && lib.byProject(m.baseProject)) && !m.games.some((g) => installedGames.has(g))) return false
    if (!q.trim()) return true
    const hay = `${m.name} ${m.gameTitle ?? ''} ${m.gameLabel ?? ''} ${m.developers ?? ''} ${m.baseName ?? ''}`.toLowerCase()
    return q.toLowerCase().split(/\s+/).filter(Boolean).every((t) => hay.includes(t))
  }
  const items = all.status === 'ok' ? all.data.filter(filter) : []
  const gameTitle = game && all.status === 'ok' ? all.data[0]?.gameTitle : null

  const SHOW: { id: Show; label: string }[] = [
    { id: 'all', label: tr('Todos', 'All') },
    { id: 'recomp', label: tr('Para recompilaciones y ports', 'For recompilations and ports') },
    { id: 'mine', label: tr('Para tus juegos', 'For your games') },
  ]

  return (
    <main className="content tight">
      <div>
        <div className="page-head">
          <h1 className="page-title">{gameTitle ? `${tr('Mods de', 'Mods for')} ${gameTitle}` : 'Mods'}</h1>
          {all.status === 'ok' && <span className="muted num">{fmtNum(items.length)}</span>}
          {game && <span className="page-head-end"><button type="button" className="link" onClick={() => go({ name: 'mods' })}>{tr('Ver todos los mods', 'See all mods')}</button></span>}
        </div>
        <p className="page-lede">
          {tr('Mods, editores y gestores de mods de la base de datos de Recompendium. Muchos funcionan sobre una recompilación concreta: si no la tienes instalada, NATIVE HUB te lo dice antes de descargar nada.', 'Mods, editors and mod managers from the Recompendium database. Many run on top of a specific recompilation: if you do not have it installed, NATIVE HUB tells you before downloading anything.')}
        </p>
      </div>

      <div className="mods-bar">
        <input className="mods-q" type="search" value={q} onChange={(e) => setQ(e.target.value)}
          placeholder={tr('Buscar un mod o un juego', 'Search for a mod or a game')} aria-label={tr('Buscar mods', 'Search mods')} />
        <div className="seg-text" role="group" aria-label={tr('Mostrar', 'Show')}>
          {SHOW.map((o) => <button key={o.id} type="button" aria-pressed={show === o.id} onClick={() => setShow(o.id)}>{o.label}</button>)}
        </div>
      </div>

      {all.status === 'error' && <ErrorNote error={all.error} />}
      {all.status === 'loading' && <p className="empty">{tr('Cargando…', 'Loading…')}</p>}
      {all.status === 'ok' && all.data.length === 0 && (
        <p className="empty">{tr('El catálogo cargado no trae mods. Se añadirán con la próxima actualización del catálogo.', 'The loaded catalog has no mods. They will arrive with the next catalog update.')}</p>
      )}
      {all.status === 'ok' && all.data.length > 0 && items.length === 0 && (
        <p className="empty">{show === 'mine' ? tr('Ningún mod para los juegos de tu biblioteca.', 'No mods for the games in your library.') : tr('Ningún mod coincide.', 'No mod matches.')}</p>
      )}
      {items.length > 0 && <ul className="list">{items.map((m) => <ModRow key={m.slug} mod={m} />)}</ul>}

      <p className="note-line">
        {tr('Datos de', 'Data from')} <button type="button" className="link" onClick={() => openExternal('https://recompendium.com')}>Recompendium</button> {tr('bajo licencia CC BY-SA 4.0. Cada mod se descarga solo de las releases de su repositorio oficial.', 'under the CC BY-SA 4.0 license. Each mod is downloaded only from the releases of its official repository.')}
      </p>
    </main>
  )
}
