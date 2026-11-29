// Spatial navigation for the controller: which element is next in a direction.

export type Dir = 'up' | 'down' | 'left' | 'right'
export interface Rect { left: number; right: number; top: number; bottom: number; width: number; height: number }

/** Nearest element in `dir` from `from`: distance along the direction, plus the sideways gap weighted more. */
export function nearest<T>(from: Rect, dir: Dir, rects: { el: T; r: Rect }[]): T | null {
  const cx = from.left + from.width / 2
  const cy = from.top + from.height / 2
  let best: T | null = null
  let bestScore = Infinity
  for (const { el, r } of rects) {
    const x = r.left + r.width / 2
    const y = r.top + r.height / 2
    let main: number
    let side: number
    switch (dir) {
      case 'up': main = from.top - r.bottom; side = Math.max(0, Math.max(r.left - from.right, from.left - r.right)); break
      case 'down': main = r.top - from.bottom; side = Math.max(0, Math.max(r.left - from.right, from.left - r.right)); break
      case 'left': main = from.left - r.right; side = Math.max(0, Math.max(r.top - from.bottom, from.top - r.bottom)); break
      case 'right': main = r.left - from.right; side = Math.max(0, Math.max(r.top - from.bottom, from.top - r.bottom)); break
    }
    // Must lie in that direction (a little overlap is fine).
    const ahead = dir === 'up' ? y < cy - 1 : dir === 'down' ? y > cy + 1 : dir === 'left' ? x < cx - 1 : x > cx + 1
    if (!ahead) continue
    // Sideways moves stay on roughly the same row (no jumping to the header).
    if ((dir === 'left' || dir === 'right') && side > 120) continue
    const score = Math.max(main, 0) + side * 3 + (side === 0 ? 0 : 40)
    if (score < bestScore) { bestScore = score; best = el }
  }
  return best
}

