import { describe, expect, it } from 'vitest'
import { paragraphs, richText, sentences } from './richtext'

describe('richText', () => {
  it('no corta en abreviaturas ni versiones', () => {
    expect(sentences('Valen el .wad de Wii (EE. UU. o Europa). La v1.2 es del 14. Sus 47 commits en tu PC. Plants vs. Zombies y Sonic 3 A.I.R. Bien. Fin.')).toEqual([
      'Valen el .wad de Wii (EE. UU. o Europa).', 'La v1.2 es del 14.', 'Sus 47 commits en tu PC.', 'Plants vs. Zombies y Sonic 3 A.I.R. Bien.', 'Fin.',
    ])
  })

  it('parte un bloque largo en párrafos y no deja una cola corta suelta', () => {
    const s = 'Frase número uno bastante larga para ocupar sitio en el párrafo y algo más de texto aquí. '.repeat(6) + 'Corta.'
    const ps = paragraphs(s)
    expect(ps.length).toBeGreaterThan(1)
    expect(ps[ps.length - 1].endsWith('Corta.')).toBe(true)
    expect(ps.every((p) => p.length >= 90)).toBe(true)
  })

  it('pone en negrita el nombre inicial y en código los archivos', () => {
    const [b] = richText('RondoRecomp: construye rondo.exe; acepta un .cue o un .chd.')
    expect(b).toEqual({ t: 'p', v: [
      { t: 'b', v: 'RondoRecomp' }, { t: 'text', v: ': ' }, { t: 'text', v: 'construye ' }, { t: 'code', v: 'rondo.exe' },
      { t: 'text', v: '; acepta un ' }, { t: 'code', v: '.cue' }, { t: 'text', v: ' o un ' }, { t: 'code', v: '.chd' }, { t: 'text', v: '.' },
    ] })
  })

  it('respeta el Markdown mínimo', () => {
    expect(richText('Uno **fuerte** y *suave*.\n\n- a\n- `b`')).toEqual([
      { t: 'p', v: [{ t: 'text', v: 'Uno ' }, { t: 'b', v: 'fuerte' }, { t: 'text', v: ' y ' }, { t: 'i', v: 'suave' }, { t: 'text', v: '.' }] },
      { t: 'ul', v: [[{ t: 'text', v: 'a' }], [{ t: 'code', v: 'b' }]] },
    ])
  })
})
