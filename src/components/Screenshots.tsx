import { useEffect, useRef, useState } from 'react'
import { IconBack, IconChevron } from '../app/icons'
import { igdbSrc } from '../lib/images'
import { tr } from '../lib/i18n'

// Capturas del juego (IGDB). Una tira de miniaturas en la ficha; al pulsar una se abre a
// pantalla completa. Si el juego no tiene capturas, o ninguna se puede cargar (sin conexión
// y sin caché), no se muestra nada.

export function Screenshots({ ids, title }: { ids: string[] | undefined; title: string }) {
  const [failed, setFailed] = useState<ReadonlySet<string>>(new Set())
  const [open, setOpen] = useState<number | null>(null)
  const shots = (ids ?? []).filter((id) => !failed.has(id))
  if (!shots.length) return null
  const fail = (id: string) => setFailed((f) => new Set(f).add(id))

  return (
    <section className="shots" aria-label={tr('Capturas', 'Screenshots')}>
      <ul className="shots-strip">
        {shots.map((id, i) => (
          <li key={id}>
            <button type="button" className="shot" onClick={() => setOpen(i)} aria-label={`${tr('Ver captura', 'View screenshot')} ${i + 1} ${tr('de', 'of')} ${shots.length}`}>
              <img
                src={igdbSrc(id, 't_screenshot_med')}
                srcSet={`${igdbSrc(id, 't_screenshot_med')} 1x, ${igdbSrc(id, 't_screenshot_big')} 2x`}
                alt=""
                loading="lazy"
                decoding="async"
                draggable={false}
                onError={() => fail(id)}
              />
            </button>
          </li>
        ))}
      </ul>
      {open != null && <Viewer ids={shots} start={Math.min(open, shots.length - 1)} title={title} onClose={() => setOpen(null)} />}
    </section>
  )
}

function Viewer({ ids, start, title, onClose }: { ids: string[]; start: number; title: string; onClose: () => void }) {
  const [i, setI] = useState(start)
  // Dirección del último paso: la foto nueva entra desde ese lado. 0 = recién abierto.
  const [dir, setDir] = useState<-1 | 0 | 1>(0)
  const closeRef = useRef<HTMLButtonElement>(null)
  const go = (d: 1 | -1) => { setDir(d); setI((n) => (n + d + ids.length) % ids.length) }
  const many = ids.length > 1

  useEffect(() => {
    const prev = document.activeElement as HTMLElement | null
    closeRef.current?.focus({ preventScroll: true })
    // Escape y las flechas son del visor mientras está abierto: se cogen antes que la
    // navegación con mando/teclado de la app, que si no volvería atrás o movería el foco.
    const onKey = (e: KeyboardEvent) => {
      if (e.ctrlKey || e.metaKey || e.altKey) return
      if (e.key === 'Escape' || e.key === 'Backspace') { e.preventDefault(); e.stopImmediatePropagation(); onClose() }
      else if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') { e.preventDefault(); e.stopImmediatePropagation(); go(e.key === 'ArrowRight' ? 1 : -1) }
    }
    // Botones laterales del ratón: atrás cierra el visor, adelante pasa a la siguiente foto.
    const onMouse = (e: MouseEvent) => {
      if (e.button !== 3 && e.button !== 4) return
      e.preventDefault(); e.stopImmediatePropagation()
      if (e.type !== 'mouseup') return
      if (e.button === 3) onClose()
      else if (ids.length > 1) go(1)
    }
    window.addEventListener('keydown', onKey, true)
    window.addEventListener('mousedown', onMouse, true)
    window.addEventListener('mouseup', onMouse, true)
    return () => {
      window.removeEventListener('keydown', onKey, true)
      window.removeEventListener('mousedown', onMouse, true)
      window.removeEventListener('mouseup', onMouse, true)
      prev?.focus({ preventScroll: true })
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])

  const id = ids[i]
  return (
    <div className="viewer" role="dialog" aria-modal="true" aria-label={`${title} · ${tr('captura', 'screenshot')} ${i + 1} ${tr('de', 'of')} ${ids.length}`} onClick={onClose}>
      <div className="viewer-stage">
        {many && (
          <button type="button" className="viewer-arrow prev" onClick={(e) => { e.stopPropagation(); go(-1) }} aria-label={tr('Anterior', 'Previous')}>
            <IconBack width={28} height={28} />
          </button>
        )}
        <img
          key={`${id}-${i}`}
          className={`viewer-img ${dir === 0 ? 'is-open' : dir > 0 ? 'from-right' : 'from-left'}`}
          src={igdbSrc(id, 't_1080p')}
          alt=""
          draggable={false}
          onClick={(e) => { e.stopPropagation(); if (many) go(1) }}
        />
        {many && (
          <button type="button" className="viewer-arrow next" onClick={(e) => { e.stopPropagation(); go(1) }} aria-label={tr('Siguiente', 'Next')}>
            <IconChevron width={28} height={28} />
          </button>
        )}
      </div>
      <div className="viewer-bar" onClick={(e) => e.stopPropagation()}>
        <button type="button" ref={closeRef} className="link" onClick={onClose} data-cancel>{tr('Cerrar', 'Close')}</button>
        {many && <span className="num">{i + 1} / {ids.length}</span>}
        <span className="viewer-src">IGDB</span>
      </div>
    </div>
  )
}
