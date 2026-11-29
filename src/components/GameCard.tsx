import type { ReactNode } from 'react'
import { CoverImage } from './CoverImage'

function initials(title: string) {
  const words = title.replace(/^The Legend of Zelda:\s*/i, '').split(/[\s:]+/).filter((w) => /^[\p{Lu}0-9]/u.test(w))
  return words.slice(0, 2).map((w) => w[0]).join('').toUpperCase() || title.slice(0, 2).toUpperCase()
}

/** Portada 3:4. Sin imagen (o sin conexión) queda la portada tipográfica de debajo. */
export function CoverArt({ cover, title, platform, className }: { cover?: string | null; title: string; platform?: string | null; className?: string }) {
  return (
    <span className={`art${className ? ` ${className}` : ''}`} aria-hidden="true">
      <span className="art-fallback">
        <span className="art-glyph">{initials(title)}</span>
        {platform && <span className="art-plat">{platform}</span>}
      </span>
      <CoverImage id={cover} size="big" className="art-img" />
    </span>
  )
}

/** Juego con portada: lo que se ve en la Biblioteca, Explorar y la búsqueda. */
export function GameCard({ cover, title, platform, meta, onOpen }: {
  cover?: string | null; title: string; platform?: string | null; meta?: ReactNode; onOpen: () => void
}) {
  return (
    <button type="button" className="gcard" onClick={onOpen} title={title}>
      <CoverArt cover={cover} title={title} platform={platform} />
      <span className="gcard-t">{title}</span>
      {meta != null && <span className="gcard-m">{meta}</span>}
    </button>
  )
}
