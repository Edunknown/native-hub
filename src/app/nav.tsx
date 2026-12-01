import { createContext, useCallback, useContext, useMemo, useState, type ReactNode } from 'react'
import type { View } from '../lib/types'

interface Nav {
  view: View
  go: (v: View) => void
  back: () => void
  /** Rehace el último «atrás» (botón adelante del ratón). */
  forward: () => void
  canGoBack: boolean
  canGoForward: boolean
  stack: View[]
}

const NavCtx = createContext<Nav | null>(null)

export function NavProvider({ children }: { children: ReactNode }) {
  // `ahead` guarda las vistas de las que se ha vuelto atrás, para poder ir adelante otra vez.
  const [hist, setHist] = useState<{ stack: View[]; ahead: View[] }>({ stack: [{ name: 'library' }], ahead: [] })
  const go = useCallback((v: View) => setHist(({ stack: s }) => {
    const top = s[s.length - 1]
    // A tab starts its own history: going back from it leaves the app where it was.
    if (v.name === 'library' || v.name === 'discover' || v.name === 'mods' || v.name === 'downloads') return { stack: [v], ahead: [] }
    // La búsqueda se reemplaza en sitio para no llenar el historial con cada tecla.
    if (top.name === 'search' && v.name === 'search') return { stack: [...s.slice(0, -1), v], ahead: [] }
    return { stack: [...s, v], ahead: [] }
  }), [])
  const back = useCallback(() => setHist((h) => (h.stack.length > 1
    ? { stack: h.stack.slice(0, -1), ahead: [h.stack[h.stack.length - 1], ...h.ahead] }
    : h)), [])
  const forward = useCallback(() => setHist((h) => (h.ahead.length
    ? { stack: [...h.stack, h.ahead[0]], ahead: h.ahead.slice(1) }
    : h)), [])
  const { stack, ahead } = hist
  const value = useMemo(
    () => ({ view: stack[stack.length - 1], go, back, forward, canGoBack: stack.length > 1, canGoForward: ahead.length > 0, stack }),
    [stack, ahead, go, back, forward],
  )
  return <NavCtx.Provider value={value}>{children}</NavCtx.Provider>
}

export function useNav() {
  const n = useContext(NavCtx)
  if (!n) throw new Error('useNav fuera de NavProvider')
  return n
}
