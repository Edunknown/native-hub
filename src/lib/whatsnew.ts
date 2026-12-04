// «What's new» after an update: the release notes of docs/releases/v<version>.md, bundled
// into the app, split into the language of the interface.
//
// Notes format (see docs/releases/README.md): a first paragraph (the summary), Spanish
// sections («## Novedades», «## Límites conocidos»…) and a «## New (English)» section.

export interface Section { title: string; body: string }
export interface Notes { version: string; summary: string | null; sections: Section[] }

/** Compares two versions like 1.3.5 and 1.4.0 (numbers only; anything else counts as 0). */
export function cmpVersion(a: string, b: string): number {
  const pa = a.replace(/^v/, '').split(/[.-]/).map((x) => Number.parseInt(x, 10) || 0)
  const pb = b.replace(/^v/, '').split(/[.-]/).map((x) => Number.parseInt(x, 10) || 0)
  for (let i = 0; i < Math.max(pa.length, pb.length, 3); i++) {
    const d = (pa[i] ?? 0) - (pb[i] ?? 0)
    if (d) return d
  }
  return 0
}

/** The notes of one version in `lang`. English shows the «New (English)» section; Spanish,
 *  everything before it. */
export function parseNotes(version: string, md: string, lang: 'es' | 'en'): Notes {
  const text = md.replace(/\r\n?/g, '\n').trim()
  const blocks: { title: string | null; lines: string[] }[] = [{ title: null, lines: [] }]
  for (const line of text.split('\n')) {
    const h = /^#{1,3}\s+(.+)$/.exec(line)
    if (h) blocks.push({ title: h[1].trim(), lines: [] })
    else blocks[blocks.length - 1].lines.push(line)
  }
  const body = (b: { lines: string[] }) => b.lines.join('\n').trim()
  const isEnglish = (t: string | null) => t != null && /\(english\)\s*$/i.test(t)
  const intro = body(blocks[0])
  const english = blocks.filter((b) => isEnglish(b.title) && body(b))
  if (lang === 'en' && english.length) {
    return { version, summary: null, sections: english.map((b) => ({ title: (b.title ?? '').replace(/\s*\(english\)\s*$/i, ''), body: body(b) })) }
  }
  return {
    version,
    summary: intro || null,
    sections: blocks.slice(1).filter((b) => !isEnglish(b.title) && body(b)).map((b) => ({ title: b.title ?? '', body: body(b) })),
  }
}

/**
 * Versions whose news to show, newest first: those after `lastSeen` up to `current`, or only
 * `current` when nothing was recorded (an update from before this window existed). None on a
 * fresh install or when `current` was already shown.
 */
export function versionsToShow(available: string[], current: string, lastSeen: string | null, fresh: boolean): string[] {
  if (fresh || (lastSeen && cmpVersion(lastSeen, current) >= 0)) return []
  const picked = available.filter((v) => cmpVersion(v, current) <= 0 && (lastSeen ? cmpVersion(v, lastSeen) > 0 : cmpVersion(v, current) === 0))
  return picked.sort((a, b) => cmpVersion(b, a))
}

/** Release notes bundled at build time: version → Markdown. */
const FILES = import.meta.glob('../../docs/releases/v*.md', { query: '?raw', import: 'default', eager: true }) as Record<string, string>

export const bundledNotes: Record<string, string> = Object.fromEntries(
  Object.entries(FILES).map(([path, md]) => [/v([\d.]+[^/]*)\.md$/.exec(path)?.[1] ?? path, md]),
)
