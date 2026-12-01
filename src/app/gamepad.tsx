// Controller and keyboard navigation (Steam Deck game mode has no mouse).
//
// - D-pad / left stick / arrow keys: move the focus to the nearest button, link or field in
//   that direction (spatial navigation), scrolling it into view.
// - A / Enter: press the focused element. B / Escape: back. LB / RB: previous / next section
//   of the side bar. Y: search. In a list (<select>), left / right change the option.
// - Mouse back / forward side buttons: the same as B (close what is open, else back) and
//   forward (redo the last back).
//
// Gamepad buttons come from the Rust side (`gamepad` events, Linux) and, where the WebView
// supports it, from the browser Gamepad API.

import { useEffect, useRef } from 'react'
import { useNav } from './nav'
import { isTauri } from '../lib/api'
import type { View } from '../lib/types'
import { nearest, type Dir } from '../lib/spatial'

const SECTIONS: View['name'][] = ['library', 'discover', 'mods', 'downloads']

const FOCUSABLE = 'button:not([disabled]), a[href], a.link, input:not([disabled]):not([type=hidden]), select:not([disabled]), textarea, [role=radio], [tabindex]:not([tabindex="-1"])'

function visible(el: HTMLElement): boolean {
  const r = el.getBoundingClientRect()
  if (r.width === 0 && r.height === 0) return false
  const st = getComputedStyle(el)
  return st.visibility !== 'hidden' && st.display !== 'none'
}

function candidates(): HTMLElement[] {
  // A dialog or task overlay, if open, keeps the focus inside it.
  const modal = document.querySelector<HTMLElement>('[role=dialog], [aria-modal=true]')
  const els = [...(modal ?? document).querySelectorAll<HTMLElement>(FOCUSABLE)].filter(visible)
  // Links drawn as <a> without href (they act on click) are not focusable by default.
  for (const e of els) if (e.tagName === 'A' && !e.hasAttribute('href') && !e.hasAttribute('tabindex')) e.setAttribute('tabindex', '0')
  return els
}

function move(dir: Dir) {
  const els = candidates()
  if (!els.length) return
  const active = document.activeElement as HTMLElement | null
  if (!active || active === document.body || !els.includes(active)) {
    // First move: the first element in the content, else the side bar.
    const first = els.find((e) => e.closest('.scroll')) ?? els[0]
    focus(first)
    return
  }
  if (active instanceof HTMLSelectElement && (dir === 'left' || dir === 'right')) {
    const i = active.selectedIndex + (dir === 'right' ? 1 : -1)
    if (i >= 0 && i < active.options.length) {
      active.selectedIndex = i
      active.dispatchEvent(new Event('change', { bubbles: true }))
    }
    return
  }
  const next = nearest(active.getBoundingClientRect(), dir, els.filter((e) => e !== active).map((el) => ({ el, r: el.getBoundingClientRect() })))
  if (next) focus(next)
  else if (dir === 'up' || dir === 'down') active.closest('.scroll')?.scrollBy({ top: dir === 'down' ? 240 : -240, behavior: 'smooth' })
}

function focus(el: HTMLElement) {
  el.focus({ preventScroll: true })
  el.scrollIntoView({ block: 'nearest', inline: 'nearest', behavior: 'smooth' })
}

const typing = (el: Element | null) => el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement

export function GamepadNav() {
  const { view, go, back, forward, canGoBack } = useNav()
  const state = useRef({ view, go, back, forward, canGoBack })
  useEffect(() => { state.current = { view, go, back, forward, canGoBack } })

  useEffect(() => {
    const padMode = () => { document.documentElement.dataset.input = 'pad' }
    const press = (b: string) => {
      const s = state.current
      const active = document.activeElement as HTMLElement | null
      switch (b) {
        case 'up': case 'down': case 'left': case 'right':
          padMode()
          move(b)
          break
        case 'a':
          padMode()
          if (active && active !== document.body) active.click()
          else move('down')
          break
        case 'b': {
          // Close what is open first (a confirmation, the search), then go back.
          const cancel = [...document.querySelectorAll<HTMLElement>('.cand-actions .link, [data-cancel]')].filter(visible).pop()
          if (cancel) cancel.click()
          else if (typing(active)) active!.blur()
          else if (s.canGoBack) s.back()
          break
        }
        case 'lb': case 'rb': {
          const i = Math.max(0, SECTIONS.indexOf(s.view.name))
          const n = (i + (b === 'rb' ? 1 : SECTIONS.length - 1)) % SECTIONS.length
          s.go({ name: SECTIONS[n] } as View)
          ;(document.activeElement as HTMLElement | null)?.blur()
          break
        }
        case 'y': {
          const q = document.getElementById('q') as HTMLInputElement | null
          q?.focus()
          q?.select()
          break
        }
        case 'start':
          s.go({ name: 'settings' })
          break
      }
    }

    const onKey = (e: KeyboardEvent) => {
      if (e.ctrlKey || e.metaKey || e.altKey) return
      const t = e.target as Element | null
      const arrows: Record<string, Dir> = { ArrowUp: 'up', ArrowDown: 'down', ArrowLeft: 'left', ArrowRight: 'right' }
      if (arrows[e.key]) {
        // Inside a text field left/right move the cursor; up/down leave the field.
        if (typing(t) && (e.key === 'ArrowLeft' || e.key === 'ArrowRight')) return
        if (t instanceof HTMLSelectElement && (e.key === 'ArrowUp' || e.key === 'ArrowDown')) return
        e.preventDefault()
        move(arrows[e.key])
      } else if (e.key === 'Escape' && !typing(t)) {
        press('b')
      } else if (e.key === 'Backspace' && !typing(t)) {
        e.preventDefault()
        press('b')
      }
    }
    window.addEventListener('keydown', onKey)
    // Side buttons of the mouse (3 = back, 4 = forward). The default is cancelled so the
    // WebView does not try to navigate its own page history.
    const onMouseDown = (e: MouseEvent) => { if (e.button === 3 || e.button === 4) e.preventDefault() }
    const onMouseUp = (e: MouseEvent) => {
      if (e.button !== 3 && e.button !== 4) return
      e.preventDefault()
      if (e.button === 3) press('b')
      else state.current.forward()
    }
    window.addEventListener('mousedown', onMouseDown)
    window.addEventListener('mouseup', onMouseUp)
    // The mouse brings the pointer look back.
    const onMouse = () => { delete document.documentElement.dataset.input }
    window.addEventListener('mousemove', onMouse)

    let unlisten: (() => void) | undefined
    let stopped = false
    if (isTauri) {
      import('@tauri-apps/api/event').then(({ listen }) => listen<string>('gamepad', (e) => { if (document.hasFocus()) press(e.payload) })).then((u) => {
        if (stopped) u()
        else unlisten = u
      }, () => {})
    }

    // Browser Gamepad API, where the WebView offers it (standard mapping).
    const MAP: Record<number, string> = { 0: 'a', 1: 'b', 2: 'x', 3: 'y', 4: 'lb', 5: 'rb', 9: 'start', 12: 'up', 13: 'down', 14: 'left', 15: 'right' }
    const prev = new Map<number, boolean[]>()
    let raf = 0
    const poll = () => {
      const pads = typeof navigator.getGamepads === 'function' ? navigator.getGamepads() : []
      for (const p of pads) {
        if (!p || p.mapping !== 'standard') continue
        const was = prev.get(p.index) ?? []
        const now = p.buttons.map((b) => b.pressed)
        now.forEach((down, i) => { if (down && !was[i] && MAP[i] && document.hasFocus()) press(MAP[i]) })
        prev.set(p.index, now)
      }
      raf = requestAnimationFrame(poll)
    }
    // Only when the Rust side is not there (browser preview), so buttons are not doubled.
    if (!isTauri) raf = requestAnimationFrame(poll)

    return () => {
      stopped = true
      window.removeEventListener('keydown', onKey)
      window.removeEventListener('mousemove', onMouse)
      window.removeEventListener('mousedown', onMouseDown)
      window.removeEventListener('mouseup', onMouseUp)
      unlisten?.()
      cancelAnimationFrame(raf)
    }
  }, [])
  return null
}
