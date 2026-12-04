import { describe, expect, it } from 'vitest'
import { cmpVersion, parseNotes, versionsToShow } from './whatsnew'

const MD = `NATIVE HUB 1.4.0 llega a macOS.

## Novedades

- **Versión para macOS.** Disco universal.
- Otra cosa.

## Límites conocidos

- Sin firmar.

## New (English)

- **macOS version**: a universal disk image.
`

describe('whats new', () => {
  it('compares versions', () => {
    expect(cmpVersion('1.4.0', '1.3.5')).toBeGreaterThan(0)
    expect(cmpVersion('v1.3.10', '1.3.9')).toBeGreaterThan(0)
    expect(cmpVersion('1.4', '1.4.0')).toBe(0)
  })

  it('splits the notes by language', () => {
    const es = parseNotes('1.4.0', MD, 'es')
    expect(es.summary).toBe('NATIVE HUB 1.4.0 llega a macOS.')
    expect(es.sections.map((s) => s.title)).toEqual(['Novedades', 'Límites conocidos'])
    const en = parseNotes('1.4.0', MD, 'en')
    expect(en.summary).toBeNull()
    expect(en.sections).toEqual([{ title: 'New', body: '- **macOS version**: a universal disk image.' }])
    // Notes without an English section stay in Spanish.
    expect(parseNotes('1.0.0', 'Hola.\n\n## Novedades\n\n- Algo', 'en').sections[0].title).toBe('Novedades')
  })

  it('shows the versions since the last one seen', () => {
    const all = ['1.3.4', '1.3.5', '1.4.0', '1.5.0']
    expect(versionsToShow(all, '1.4.0', null, true)).toEqual([])
    expect(versionsToShow(all, '1.4.0', '1.4.0', false)).toEqual([])
    expect(versionsToShow(all, '1.4.0', null, false)).toEqual(['1.4.0'])
    expect(versionsToShow(all, '1.5.0', '1.3.4', false)).toEqual(['1.5.0', '1.4.0', '1.3.5'])
    // A version without notes (a development build) shows nothing.
    expect(versionsToShow(all, '1.4.1', '1.4.0', false)).toEqual([])
  })
})
