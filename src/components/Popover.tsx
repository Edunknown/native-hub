import { useEffect, useRef, useState, type ReactNode } from 'react'

/**
 * A trigger and a panel that opens under it. Closes on a click outside, on Escape and on the
 * controller's B (the trigger carries `data-cancel` while it is open, see app/gamepad.tsx).
 */
export function Popover({ trigger, label, className, align = 'start', children }: {
  trigger: (p: { open: boolean; toggle: () => void; props: Record<string, unknown> }) => ReactNode
  label: string
  className?: string
  align?: 'start' | 'end'
  children: (close: () => void) => ReactNode
}) {
  const [open, setOpen] = useState(false)
  const box = useRef<HTMLDivElement>(null)
  const close = () => setOpen(false)

  useEffect(() => {
    if (!open) return
    const onDown = (e: PointerEvent) => { if (!box.current?.contains(e.target as Node)) setOpen(false) }
    document.addEventListener('pointerdown', onDown)
    return () => document.removeEventListener('pointerdown', onDown)
  }, [open])

  return (
    <div className={`pop ${className ?? ''}`} ref={box}
      onKeyDown={(e) => {
        if (open && e.key === 'Escape') {
          // Handled here so the app-wide Escape (go back) does not also run.
          e.stopPropagation()
          setOpen(false)
          box.current?.querySelector<HTMLElement>('[aria-haspopup]')?.focus()
        }
      }}>
      {trigger({
        open,
        toggle: () => setOpen((o) => !o),
        props: { 'aria-haspopup': 'dialog', 'aria-expanded': open, ...(open ? { 'data-cancel': '' } : {}) },
      })}
      {open && <div className={`pop-panel ${align}`} role="dialog" aria-label={label}>{children(close)}</div>}
    </div>
  )
}
