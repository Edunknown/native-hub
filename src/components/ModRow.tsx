// Una fila de la lista de mods: portada del juego, nombre, consola y juego, y si la
// recompilación que necesita está instalada.

import { useCatalog } from '../app/catalog'
import { useLibrary } from '../app/library'
import { useNav } from '../app/nav'
import { lang, tr } from '../lib/i18n'
import { statusLabel } from '../lib/format'
import type { Mod, ModKind } from '../lib/types'
import { CoverImage } from './CoverImage'

export const modKindLabel: Record<ModKind, string> = {
  mod: 'Mod',
  editor: tr('Editor', 'Editor'),
  manager: tr('Gestor de mods', 'Mod manager'),
}

/** Juego para el que es el mod: el del catálogo, o la descripción de Recompendium. */
export function modGame(m: Mod) {
  return m.gameTitle ?? (lang === 'en' ? m.gameLabelEn ?? m.gameLabel : m.gameLabel)
}

export type BaseState = 'installed' | 'missing' | 'outside' | 'none'

/**
 * installed / missing: funciona sobre una recompilación del catálogo, instalada o no.
 * outside: Recompendium dice que va sobre un port que NATIVE HUB no tiene en el catálogo.
 * none: va sobre el juego original (casi siempre de PC).
 */
export function useBaseState(m: Mod): BaseState {
  const lib = useLibrary()
  if (m.baseProject) return lib.byProject(m.baseProject) ? 'installed' : 'missing'
  return m.baseSource ? 'outside' : 'none'
}

export function BaseLine({ mod: m }: { mod: Mod }) {
  const state = useBaseState(m)
  if (state === 'installed') return <span className="mod-need yes-plain">✓ {m.baseName} {tr('instalado', 'installed')}</span>
  if (state === 'missing') return <span className="mod-need missing">{tr('Necesita', 'Needs')} {m.baseName}</span>
  if (state === 'outside') return <span className="mod-need muted">{tr('Necesita un port fuera del catálogo', 'Needs a port outside the catalog')}</span>
  return <span className="mod-need muted">{m.platform === 'pc' ? tr('Sobre el juego original', 'On the original game') : tr('Sin recompilación', 'No recompilation')}</span>
}

export function ModRow({ mod: m }: { mod: Mod }) {
  const { go } = useNav()
  const { platformOf } = useCatalog()
  const plat = platformOf(m.platform)
  const game = modGame(m)
  return (
    <li>
      <button type="button" className="row mod-row" onClick={() => go({ name: 'mod', slug: m.slug })}>
        <span className="mod-thumb" aria-hidden="true"><CoverImage id={m.cover} size="small" /></span>
        <span className="t">
          <span className="game" style={{ display: 'block' }}>{m.name}</span>
          <span className="sub" style={{ display: 'block' }}>
            <span className="mod-plat">{plat?.name ?? m.platform}</span>
            {game && <> · {game}</>}
            {' · '}{modKindLabel[m.kind] ?? 'Mod'}
            {m.devStatus !== 'unknown' && <> · {statusLabel[m.devStatus]}</>}
            {m.takedown && <> · {tr('retirado', 'taken down')}</>}
          </span>
        </span>
        <span className="end"><BaseLine mod={m} /></span>
      </button>
    </li>
  )
}
