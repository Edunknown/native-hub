import { describe, expect, it } from 'vitest'
import { nearest, type Rect } from './spatial'

const r = (left: number, top: number, width = 100, height = 30): Rect => ({ left, top, width, height, right: left + width, bottom: top + height })

describe('controller navigation', () => {
  // A side bar (x 0) and a two-column page.
  const items = [
    { el: 'home', r: r(0, 100, 60) },
    { el: 'library', r: r(0, 160, 60) },
    { el: 'title-btn', r: r(200, 100) },
    { el: 'left-1', r: r(200, 200) },
    { el: 'right-1', r: r(500, 200) },
    { el: 'left-2', r: r(200, 260) },
    { el: 'right-2', r: r(500, 260) },
  ]
  const from = (name: string) => items.find((i) => i.el === name)!.r
  const others = (name: string) => items.filter((i) => i.el !== name)

  it('moves down within the same column', () => {
    expect(nearest(from('left-1'), 'down', others('left-1'))).toBe('left-2')
    expect(nearest(from('right-1'), 'down', others('right-1'))).toBe('right-2')
  })
  it('moves sideways on the same row', () => {
    expect(nearest(from('left-2'), 'right', others('left-2'))).toBe('right-2')
    expect(nearest(from('left-1'), 'left', others('left-1'))).toBe('library')
  })
  it('goes up to the closest thing above', () => {
    expect(nearest(from('left-1'), 'up', others('left-1'))).toBe('title-btn')
  })
  it('returns null at the edge', () => {
    expect(nearest(from('right-2'), 'down', others('right-2'))).toBeNull()
    expect(nearest(from('right-1'), 'right', others('right-1'))).toBeNull()
    // Nothing on this row to the right: the far header is not a target.
    expect(nearest(r(200, 400), 'right', [{ el: 'header', r: r(1100, 10) }])).toBeNull()
  })
})
