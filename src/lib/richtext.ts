// Textos largos del catálogo (descripción y requisitos de un proyecto) con algo de formato.
//
// Los textos vienen de Recompendium como un solo bloque, sin saltos ni estilos. Aquí:
// - Se respeta un Markdown mínimo si el texto lo trae (p. ej. una corrección a mano en
//   manual.json): párrafos con línea en blanco, listas con «- », **negrita**, *cursiva* y `código`.
// - Un bloque largo sin saltos se parte en párrafos de dos o tres frases.
// - El nombre al principio («RondoRecomp: …») va en negrita, y los nombres de archivo
//   (setup.cmd, rondo.exe, .cue…) en monoespaciada.

export type Inline = { t: 'text' | 'b' | 'i' | 'code'; v: string }
export type Block = { t: 'p'; v: Inline[] } | { t: 'ul'; v: Inline[][] }

const PARA_MIN = 220 // un párrafo se cierra al pasar de este largo…
const PARA_TAIL = 90 // …salvo que lo que quede sea más corto que esto: se une al anterior

/** Parte un texto en frases. No corta en abreviaturas (EE. UU., p. ej.) ni en versiones (v1.2). */
export function sentences(text: string): string[] {
  const out: string[] = []
  let start = 0
  const re = /([.!?…])\s+(?=[¿¡«"(]?[A-ZÁÉÍÓÚÜÑ0-9])/g
  for (let m = re.exec(text); m; m = re.exec(text)) {
    const before = text.slice(start, m.index + 1)
    // Abreviatura: la última palabra es corta y en mayúsculas o una sola letra (EE., UU., Sr., S.)
    const last = /([^\s(«"¿¡]+)$/.exec(before)?.[1] ?? ''
    const next = /^\S+/.exec(text.slice(m.index + m[0].length))?.[0] ?? ''
    // «EE. UU.», «S. A.»: dos abreviaturas seguidas. «PC. Sus…» sí es fin de frase.
    if (/^[A-ZÁÉÍÓÚ]{1,2}\.$/.test(last) && /^[A-ZÁÉÍÓÚ]{1,2}\./.test(next)) continue
    if (/^(?:[a-z]|vs|Sr|Sra|Dr|Mr|Mrs|St|núm|vol|aprox|etc)\.$/i.test(last) && last.length <= 6 && !/^etc\.$/i.test(last)) continue
    if (/^\w(?:\.\w)+\.$/.test(last)) continue // siglas con puntos: A.I.R., S.A.
    out.push(before.trim())
    start = m.index + m[0].length
  }
  const rest = text.slice(start).trim()
  if (rest) out.push(rest)
  return out
}

/** Agrupa frases en párrafos de un largo cómodo de leer. */
export function paragraphs(text: string): string[] {
  const out: string[] = []
  let cur = ''
  for (const s of sentences(text)) {
    cur = cur ? `${cur} ${s}` : s
    if (cur.length >= PARA_MIN) { out.push(cur); cur = '' }
  }
  if (cur) {
    if (out.length && cur.length < PARA_TAIL) out[out.length - 1] += ` ${cur}`
    else out.push(cur)
  }
  return out
}

const FILE = /(^|[\s(«"])((?:[\w-]+)?\.(?:exe|cmd|bat|sh|cue|chd|bin|iso|wad|wbfs|rvz|xci|nsp|nca|z64|n64|v64|sfc|smc|gba|nds|3ds|cia|ipa|app|apk|pak|pk3|wad|zip|7z|rar|xex|elf|pkg|dol|ini|json|toml))(?=$|[\s),;:.»"])/gi

function inline(src: string, leadBold: boolean): Inline[] {
  const out: Inline[] = []
  const text = (t: 'text' | 'b' | 'i', v: string) => {
    // Dentro del texto normal, los nombres de archivo van como código.
    let last = 0
    for (const m of v.matchAll(FILE)) {
      const at = m.index! + m[1].length
      if (at > last) out.push({ t, v: v.slice(last, at) })
      out.push({ t: 'code', v: m[2] })
      last = at + m[2].length
    }
    if (last < v.length) out.push({ t, v: v.slice(last) })
  }
  let s = src
  // «Nombre: resto» al principio: el nombre en negrita (si es corto y no hay ya formato).
  const lead = leadBold && !/[*`]/.test(s) ? /^([^\s:][^:]{0,40}):\s/.exec(s) : null
  if (lead && !/[.;,]/.test(lead[1])) { out.push({ t: 'b', v: lead[1] }); out.push({ t: 'text', v: ': ' }); s = s.slice(lead[0].length) }
  const re = /\*\*(.+?)\*\*|\*(?!\s)(.+?)\*|`([^`]+)`/g
  let last = 0
  for (const m of s.matchAll(re)) {
    if (m.index! > last) text('text', s.slice(last, m.index))
    if (m[1] != null) out.push({ t: 'b', v: m[1] })
    else if (m[2] != null) out.push({ t: 'i', v: m[2] })
    else out.push({ t: 'code', v: m[3] })
    last = m.index! + m[0].length
  }
  if (last < s.length) text('text', s.slice(last))
  return out
}

export function richText(src: string, { leadBold = true } = {}): Block[] {
  const text = src.replace(/\r\n?/g, '\n').trim()
  if (!text) return []
  const marked = /\n/.test(text)
  const chunks = marked ? text.split(/\n\s*\n/) : paragraphs(text)
  const blocks: Block[] = []
  chunks.forEach((chunk, i) => {
    const lines = chunk.split('\n').map((l) => l.trim()).filter(Boolean)
    if (lines.length && lines.every((l) => /^[-*•]\s+/.test(l))) {
      blocks.push({ t: 'ul', v: lines.map((l) => inline(l.replace(/^[-*•]\s+/, ''), false)) })
    } else {
      blocks.push({ t: 'p', v: inline(lines.join(' '), leadBold && i === 0) })
    }
  })
  return blocks
}
