import type { ReactNode } from 'react'
import { CoverImage } from './CoverImage'

function initials(title: string) {
  const words = title.replace(/^The Legend of Zelda:\s*/i, '').split(/[\s:]+/).filter((w) => /^[\p{Lu}0-9]/u.test(w))
  return words.slice(0, 2).map((w) => w[0]).join('').toUpperCase() || title.slice(0, 2).toUpperCase()
}

/**
 * Portada 3:4. Sin imagen (o sin conexión) queda la portada tipográfica de debajo.
 * `label` pone la plataforma en una franja fina sobre la portada; `mods`, cuántos mods hay.
 */
export function CoverArt({ cover, title, platform, label, mods, className }: {
  cover?: string | null; title: string; platform?: string | null; label?: string | null; mods?: number; className?: string
}) {
  return (
    <span className={`art${label ? ' has-label' : ''}${className ? ` ${className}` : ''}`} aria-hidden="true">
      <span className="art-fallback">
        <span className="art-glyph">{initials(title)}</span>
        {platform && !label && <span className="art-plat">{platform}</span>}
      </span>
      <CoverImage id={cover} size="big" className="art-img" />
      {label && <span className="art-label">{label}</span>}
      {mods ? <span className="art-mods">{mods} {mods === 1 ? 'mod' : 'mods'}</span> : null}
    </span>
  )
}

/** Juego con portada: lo que se ve en la Biblioteca, Explorar y la búsqueda. */
export function GameCard({ cover, title, platform, label, mods, meta, action, onOpen }: {
  cover?: string | null; title: string; platform?: string | null; label?: string | null; mods?: number; meta?: ReactNode
  /** A button under the card, such as «Actualizar» in the Library. */
  action?: ReactNode
  onOpen: () => void
}) {
  const card = (
    <button type="button" className="gcard" onClick={onOpen} title={title}>
      <CoverArt cover={cover} title={title} platform={platform} label={label} mods={mods} />
      <span className="gcard-t">{title}</span>
      {meta != null && <span className="gcard-m">{meta}</span>}
    </button>
  )
  return action ? <div className="gcard-wrap">{card}{action}</div> : card
}
