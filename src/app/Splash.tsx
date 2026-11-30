// Animación de inicio: un bloque pesado vuelca casilla a casilla por la rejilla y va dejando
// la N detrás (sube por la izquierda, baja en diagonal y sube por la derecha, donde la columna
// se vuelve sólida). Cada paso gira sobre una esquina, frena en seco y hace temblar la marca.
// Arriba se eleva, crece, se vuelve lima y cae sobre el palo de la N, que se hunde un poco con
// el golpe. Luego aparece el nombre y todo se desvanece.
// Se salta con un clic o una tecla. Con «reducir movimiento» dura menos y no se mueve.

import { useEffect, useRef, useState } from 'react'
import { playStartupChime, startupSoundEnabled } from './sound'
import { tr } from '../lib/i18n'

// Recorrido del bloque en la rejilla 5x5 (columna, fila). Los 8 primeros quedan como píxeles sueltos.
const PATH: [number, number][] = [[0, 4], [0, 3], [0, 2], [0, 1], [0, 0], [1, 1], [2, 2], [3, 3], [4, 4], [4, 3], [4, 2], [4, 1], [4, 0]]
const LOOSE = PATH.slice(0, 8)
const START = 150 // ms
const MOVE = 170 // ms que tarda en volcar
const REST = 90 // ms parado tras cada golpe
const STEP = MOVE + REST
const STEPS = PATH.length - 1
const ARRIVE = START + STEPS * STEP - REST // llega arriba a la derecha
const RISE_AT = ARRIVE + 140
const RISE = 340 // sube y crece
const HANG = 70
const FALL = 170
const IMPACT = RISE_AT + RISE + HANG + FALL // cae sobre el palo
const SINK = 380 // el palo se hunde y recupera
const SPLASH_MIN = IMPACT + SINK + 900
const TIP = 'cubic-bezier(.55,0,.85,.45)' // arranca despacio y frena de golpe: pesa

const reduced = typeof window !== 'undefined' && window.matchMedia?.('(prefers-reduced-motion: reduce)').matches

export function Splash({ ready, onDone }: { ready: boolean; onDone: () => void }) {
  const [minPassed, setMinPassed] = useState(false)
  const [leaving, setLeaving] = useState(false)
  const runner = useRef<SVGRectElement>(null)
  const bar = useRef<SVGRectElement>(null)
  const body = useRef<SVGGElement>(null)

  useEffect(() => {
    const el = runner.current, col = bar.current, g = body.current
    if (reduced || !el?.animate || !col || !g) return
    const total = IMPACT + SINK
    const off = (ms: number) => ms / total
    const px = (n: number) => `${n}px`
    // Volcar sobre una esquina: girar 90° alrededor de un punto P a 10 unidades del centro.
    const roll = (from: [number, number], to: [number, number], deg: number) => {
      const dx = to[0] - from[0], dy = to[1] - from[1]
      const pX = 4 + 5 * dx - 5 * dy, pY = 4 + 5 * dy + 5 * dx
      return `translate(${px(from[0] * 10)}, ${px(from[1] * 10)}) translate(${px(pX)}, ${px(pY)}) rotate(${deg}deg) translate(${px(-pX)}, ${px(-pY)})`
    }
    // Para el final: posición, desplazamiento vertical y escala alrededor del centro.
    const top = (y: number, k: number) => `translate(40px, ${px(y)}) translate(4px, 4px) scale(${k}) translate(-4px, -4px)`
    const fg = 'var(--fg)', lime = 'var(--accent)'
    const frames: Keyframe[] = [{ offset: 0, transform: roll(PATH[0], PATH[1], 0), fill: fg }]
    const thud: Keyframe[] = [{ offset: 0, transform: 'translateY(0px)' }]
    for (let i = 0; i < STEPS; i++) {
      const t0 = START + i * STEP, t1 = t0 + MOVE
      frames.push({ offset: off(t0), transform: roll(PATH[i], PATH[i + 1], 0), fill: fg, easing: TIP })
      frames.push({ offset: off(t1), transform: roll(PATH[i], PATH[i + 1], 90), fill: fg })
      if (i + 1 < STEPS) frames.push({ offset: off(t1), transform: roll(PATH[i + 1], PATH[i + 2], 0), fill: fg })
      thud.push({ offset: off(t1), transform: 'translateY(0px)' }, { offset: off(t1 + 35), transform: 'translateY(.7px)' }, { offset: off(t1 + 110), transform: 'translateY(0px)' })
    }
    // Final: se eleva y crece, queda un instante en el aire y cae.
    frames.push({ offset: off(ARRIVE), transform: top(0, 1), fill: fg })
    frames.push({ offset: off(RISE_AT), transform: top(0, 1), fill: fg, easing: 'cubic-bezier(.2,.7,.3,1)' })
    frames.push({ offset: off(RISE_AT + RISE), transform: top(-9, 1.6), fill: lime })
    frames.push({ offset: off(RISE_AT + RISE + HANG), transform: top(-9, 1.6), fill: lime, easing: 'cubic-bezier(.6,0,1,.6)' })
    // Al caer recupera su tamaño; luego baja y sube con el palo.
    frames.push({ offset: off(IMPACT), transform: top(0, 1), fill: lime, easing: 'cubic-bezier(.2,.6,.3,1)' })
    frames.push({ offset: off(IMPACT + 110), transform: top(4, 1), fill: lime, easing: 'cubic-bezier(.3,1.5,.5,1)' })
    frames.push({ offset: 1, transform: top(0, 1), fill: lime })
    thud.push({ offset: off(IMPACT), transform: 'translateY(0px)' }, { offset: off(IMPACT + 40), transform: 'translateY(1.2px)' }, { offset: off(IMPACT + 160), transform: 'translateY(0px)' }, { offset: 1, transform: 'translateY(0px)' })

    // El palo crece detrás del bloque mientras sube por la derecha y se hunde con el golpe.
    const h = (rows: number) => `scaleY(${(rows * 10 - 2) / 38})`
    const colFrames: Keyframe[] = [{ offset: 0, transform: 'scaleY(0)' }]
    for (let k = 0; k < 4; k++) {
      const t0 = START + (8 + k) * STEP
      colFrames.push({ offset: off(t0), transform: k === 0 ? 'scaleY(0)' : h(k), easing: TIP })
      colFrames.push({ offset: off(t0 + MOVE), transform: h(k + 1) })
    }
    colFrames.push({ offset: off(IMPACT), transform: 'scaleY(1)', easing: 'cubic-bezier(.2,.6,.3,1)' })
    colFrames.push({ offset: off(IMPACT + 110), transform: 'scaleY(.895)', easing: 'cubic-bezier(.3,1.5,.5,1)' })
    colFrames.push({ offset: 1, transform: 'scaleY(1)' })

    const opts: KeyframeAnimationOptions = { duration: total, fill: 'both', easing: 'linear' }
    const anims = [el.animate(frames, opts), col.animate(colFrames, opts), g.animate(thud, opts)]
    return () => anims.forEach((a) => a.cancel())
  }, [])

  useEffect(() => {
    if (startupSoundEnabled()) {
      // El acorde entra justo cuando el punto lima cae sobre la N.
      const t = setTimeout(() => playStartupChime(), reduced ? 0 : IMPACT)
      return () => clearTimeout(t)
    }
  }, [])

  useEffect(() => {
    const t = setTimeout(() => setMinPassed(true), reduced ? 600 : SPLASH_MIN)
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
        <svg className="splash-mark" viewBox="-4 -16 56 64" shapeRendering="crispEdges" aria-hidden="true">
          <g ref={body}>
            {LOOSE.map(([c, r], i) => (
              <rect key={i} className="splash-px" style={{ animationDelay: `${START + i * STEP + 40}ms` }} x={c * 10} y={r * 10} width="8" height="8" fill="currentColor" />
            ))}
            <rect ref={bar} className="splash-bar" x="40" y="10" width="8" height="38" fill="currentColor" />
            <rect ref={runner} className="splash-runner" x="0" y="0" width="8" height="8" fill="var(--accent)" style={reduced ? { transform: 'translate(40px, 0px)' } : undefined} />
          </g>
        </svg>
        <div className="splash-word">NATIVE <span>HUB</span></div>
        <div className="splash-line"><i /></div>
        <div className="splash-sub">{ready ? tr('Recompilaciones y ports nativos', 'Native recompilations and ports') : tr('Abriendo el catálogo…', 'Opening the catalog…')}</div>
      </div>
    </div>
  )
}
