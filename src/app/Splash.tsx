// Animación de inicio: un píxel rueda por la rejilla y va dejando la N detrás (sube por la
// izquierda, baja en diagonal y sube por la derecha, donde la columna se vuelve sólida);
// al llegar arriba se queda como el píxel lima. Luego aparece el nombre y todo se desvanece.
// Se salta con un clic o una tecla. Con «reducir movimiento» dura menos y no se mueve.

import { useEffect, useRef, useState } from 'react'
import { playStartupChime, startupSoundEnabled } from './sound'
import { tr } from '../lib/i18n'

// Recorrido del píxel en la rejilla 5x5 (columna, fila). Los 8 primeros quedan como píxeles sueltos.
const PATH: [number, number][] = [[0, 4], [0, 3], [0, 2], [0, 1], [0, 0], [1, 1], [2, 2], [3, 3], [4, 4], [4, 3], [4, 2], [4, 1], [4, 0]]
const LOOSE = PATH.slice(0, 8)
const START = 0.12 // s
const STEP = 0.075 // s por casilla
const ARRIVE = START + (PATH.length - 1) * STEP // el píxel llega arriba a la derecha

const reduced = typeof window !== 'undefined' && window.matchMedia?.('(prefers-reduced-motion: reduce)').matches

export function Splash({ ready, onDone }: { ready: boolean; onDone: () => void }) {
  const [minPassed, setMinPassed] = useState(false)
  const [leaving, setLeaving] = useState(false)
  const runner = useRef<SVGRectElement>(null)

  useEffect(() => {
    const el = runner.current
    if (reduced || !el?.animate) return
    const at = ([c, r]: [number, number]) => `translate(${c * 10}px, ${r * 10}px)`
    const frames: Keyframe[] = []
    const n = PATH.length - 1
    PATH.forEach((p, i) => {
      if (i > 0) {
        // A mitad de cada paso el píxel está girado 45° y un poco más grande: parece que vuelca.
        const [c0, r0] = PATH[i - 1]
        const mid: [number, number] = [(c0 + p[0]) / 2, (r0 + p[1]) / 2]
        frames.push({ offset: (i - 0.5) / n * 0.86, transform: `${at(mid)} rotate(${-(i - 0.5) * 90}deg) scale(1.14)` })
      }
      frames.push({ offset: i / n * 0.86, transform: `${at(p)} rotate(${-i * 90}deg) scale(1)`, fill: 'var(--fg)' })
    })
    // Al llegar se vuelve lima con un pequeño rebote.
    frames.push({ offset: 0.93, transform: `${at(PATH[n])} rotate(${-n * 90}deg) scale(1.3)`, fill: 'var(--accent)' })
    frames.push({ offset: 1, transform: `${at(PATH[n])} rotate(${-n * 90}deg) scale(1)`, fill: 'var(--accent)' })
    const a = el.animate(frames, { duration: (ARRIVE - START) * 1000 / 0.86, delay: START * 1000, fill: 'both', easing: 'linear' })
    return () => a.cancel()
  }, [])

  useEffect(() => {
    if (startupSoundEnabled()) {
      // El acorde entra justo cuando aparece el punto lima.
      const t = setTimeout(() => playStartupChime(), reduced ? 0 : Math.round(ARRIVE * 1000))
      return () => clearTimeout(t)
    }
  }, [])

  useEffect(() => {
    const t = setTimeout(() => setMinPassed(true), reduced ? 600 : 2300)
    return () => clearTimeout(t)
  }, [])

  const done = ready && minPassed
  useEffect(() => {
    if (!done) return
    setLeaving(true)
    const t = setTimeout(onDone, reduced ? 150 : 450)
    return () => clearTimeout(t)
  }, [done, onDone])

  useEffect(() => {
    const skip = () => { if (ready) setMinPassed(true) }
    window.addEventListener('keydown', skip)
    return () => window.removeEventListener('keydown', skip)
  }, [ready])

  return (
    <div className={`splash${leaving ? ' out' : ''}${reduced ? ' still' : ''}`} onClick={() => ready && setMinPassed(true)} role="presentation">
      <div className="splash-inner">
        <svg className="splash-mark" viewBox="0 0 48 48" shapeRendering="crispEdges" aria-hidden="true">
          {LOOSE.map(([c, r], i) => (
            <rect key={i} className="splash-px" style={{ animationDelay: `${START + (i + 1) * STEP}s` }} x={c * 10} y={r * 10} width="8" height="8" fill="currentColor" />
          ))}
          <rect className="splash-bar" style={{ animationDelay: `${START + 8 * STEP}s`, animationDuration: `${3.4 * STEP}s` }} x="40" y="10" width="8" height="38" fill="currentColor" />
          <rect ref={runner} className="splash-runner" x="0" y="0" width="8" height="8" fill="var(--accent)" style={reduced ? { transform: 'translate(40px, 0px)' } : undefined} />
        </svg>
        <div className="splash-word">NATIVE <span>HUB</span></div>
        <div className="splash-line"><i /></div>
        <div className="splash-sub">{ready ? tr('Recompilaciones y ports nativos', 'Native recompilations and ports') : tr('Abriendo el catálogo…', 'Opening the catalog…')}</div>
      </div>
    </div>
  )
}
