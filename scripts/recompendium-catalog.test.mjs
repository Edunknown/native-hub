import { mkdtempSync, readFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { fetchCatalog, gameFromEntry, gamesFromEntry, modFromEntry, projectFromEntry } from './recompendium-catalog.mjs'

// 12 entradas reales de https://recompendium.com/datos/catalogo.json (12 dic 2026), con los textos recortados.
const SAMPLE = JSON.parse(readFileSync(new URL('../crates/core/tests/fixtures/recompendium-catalogo.json', import.meta.url), 'utf8'))
const byId = (id) => SAMPLE.entradas.find((e) => e.id === id)

describe('projectFromEntry', () => {
  it('maps a recomp entry', () => {
    const p = projectFromEntry(byId('recomps/007-agent-under-fire'), { stats: { 'hk21x/007-agentunderfire-recomp': { pushedAt: '2026-11-20T00:00:00Z', license: 'MIT' } } })
    expect(p).toMatchObject({
      sourceId: 'recomps/007-agent-under-fire',
      repo: 'hk21x/007-agentunderfire-recomp',
      repoUrl: null,
      name: '007-agentunderfire-recomp',
      game: '007-agent-under-fire',
      games: ['007-agent-under-fire'],
      platform: 'xbox',
      kind: 'static_recomp',
      devStatus: 'playable',
      developers: 'hk21x',
      toolchain: 'XboxXBE-Recomp',
      stars: 93,
      latestVersion: 'v1.0.3',
      latestVersionDate: '2026-11-15',
      pushedAt: '2026-11-20T00:00:00Z',
      license: 'MIT',
      withdrawn: false,
      takedown: false,
      noLink: false,
      tags: ['x86', 'fps', 'widescreen', '60fps+', 'ai-assisted'],
    })
    expect(p.recompendium).toEqual({
      id: 'recomps/007-agent-under-fire',
      updatedAt: '2026-11-08',
      url: { es: 'https://recompendium.com/es/recomp/007-agent-under-fire/', en: 'https://recompendium.com/en/recomp/007-agent-under-fire/' },
    })
    expect(p.summaryEn).toMatch(/^An unofficial native PC port/)
    expect(p.requirementsText).toMatch(/^Tu propia copia/)
    expect(p.requirementsTextEn).toMatch(/^Your own copy/)
  })

  it('keeps the systems Unricopie installs', () => {
    expect(projectFromEntry(byId('ports/2ship2harkinian')).recompendium.systems).toEqual(['windows', 'linux', 'macos'])
    expect(projectFromEntry(byId('recomps/banjo-kazooie')).recompendium.systems).toEqual(['windows', 'linux'])
  })

  it('maps ports by category and keeps distinct project names', () => {
    const p = projectFromEntry(byId('ports/2ship2harkinian'))
    expect(p.kind).toBe('decomp_port')
    expect(p.name).toBe('2 Ship 2 Harkinian')
    expect(p.toolchain).toBeNull()
  })

  it('treats «retirado» as a DMCA takedown', () => {
    const p = projectFromEntry(byId('recomps/ace-combat-6'))
    expect(p).toMatchObject({ takedown: true, withdrawn: true, name: 'AC6_recomp' })
    expect(p.latestVersion).toBeNull()
  })

  it('marks «sin_enlace»', () => {
    expect(projectFromEntry(byId('recomps/pokemon-pokopia')).noLink).toBe(true)
  })

  it('takes fields the JSON lacks from the YAML entry', () => {
    const yaml = { homepage: 'https://example.org', forkOf: { label: 'otro/repo' } }
    const p = projectFromEntry(byId('recomps/banjo-kazooie'), { yaml })
    expect(p).toMatchObject({ homepage: 'https://example.org', forkOf: 'otro/repo', takedown: false })
  })

  it('keeps every game of the entry', () => {
    const p = projectFromEntry(byId('recomps/anno-1404'))
    expect(p.games).toEqual(['anno-1404', 'anno-1404-venice'])
    expect(projectFromEntry(byId('recomps/ipod-click-wheel-recomps')).games).toHaveLength(6)
  })

  it('maps decompilations from the JSON', () => {
    const p = projectFromEntry(byId('decomps/super-mario-64'))
    expect(p).toMatchObject({ kind: 'decompilation', repo: 'n64decomp/sm64', game: 'super-mario-64', devStatus: 'unknown', requirementsText: null })
  })

  it('uses the YAML repoUrl when the repository is not on GitHub (empty forja), and skips entries without one', () => {
    expect(projectFromEntry(byId('recomps/digimon-world'))).toBeNull()
    const p = projectFromEntry(byId('recomps/digimon-world'), { yaml: { repoUrl: 'https://gitlab.com/x/digimon', repo: 'no/usar' } })
    expect(p.repo).toBeNull()
    expect(p.repoUrl).toBe('https://gitlab.com/x/digimon')
    expect(p.name).toBe('digimon')
  })

  it('skips entries without a game, mods and tools', () => {
    expect(projectFromEntry(byId('ports/scummvm'))).toBeNull()
    expect(projectFromEntry(byId('mods/age-of-wonders-unofficial-patch'))).toBeNull()
    expect(projectFromEntry(byId('tools/aurora'))).toBeNull()
  })

  it('still reads the previous format (entry, juego, consola)', () => {
    const p = projectFromEntry({ entry: 'ports/x', juego: 'g', nombre: 'Juego', proyecto: 'Proyecto X', repo: 'a/b', consola: 'n64', metodo: 'source-port' })
    expect(p).toMatchObject({ sourceId: 'ports/x', game: 'g', platform: 'n64', kind: 'source_port', name: 'Proyecto X' })
  })
})

describe('modFromEntry', () => {
  it('maps a mod and takes base and links from the YAML entry', () => {
    const m = modFromEntry(byId('mods/age-of-wonders-unofficial-patch'), { yaml: { base: 'recomps/x.yaml', links: [{ label: 'Web', url: 'https://example.org' }, { label: 'mal', url: 'http://x' }] } })
    expect(m).toMatchObject({
      sourceId: 'mods/age-of-wonders-unofficial-patch',
      kind: 'mod',
      platform: 'pc',
      games: ['age-of-wonders'],
      base: 'recomps/x',
      repo: 'int19h/aow-patch',
      devStatus: 'playable',
      stars: 47,
      latestVersion: 'v3',
      links: [{ label: 'Web', labelEn: 'Web', url: 'https://example.org' }],
    })
    expect(modFromEntry(byId('recomps/banjo-kazooie'))).toBeNull()
  })
})

describe('gamesFromEntry', () => {
  it('keeps the cover from Recompendium only, for the first game', () => {
    expect(gameFromEntry(byId('recomps/banjo-kazooie'))).toEqual({ slug: 'banjo-kazooie', title: 'Banjo-Kazooie', platform: 'n64', year: 1998, coverUrl: 'https://recompendium.com/portadas/banjo-kazooie.webp' })
    expect(gameFromEntry(byId('recomps/ipod-click-wheel-recomps'))).toMatchObject({ year: null, coverUrl: null })
    expect(gamesFromEntry(byId('recomps/anno-1404'))[1]).toEqual({ slug: 'anno-1404-venice', title: 'Anno 1404: Venice', platform: 'pc', year: null, coverUrl: null })
  })
})

describe('fetchCatalog', () => {
  const ok = (body, headers = {}) => ({ ok: true, status: 200, json: async () => body, headers: new Headers(headers) })

  it('sends ETag and Last-Modified and falls back to the saved copy', async () => {
    const path = join(mkdtempSync(join(tmpdir(), 'nh-rcp-')), 'c.json')
    const seen = []
    const first = await fetchCatalog(path, { fetchImpl: async (_u, o) => { seen.push(o.headers); return ok(SAMPLE, { etag: 'W/"1"', 'last-modified': 'Tue, 08 Dec 2026 17:07:33 GMT' }) } })
    expect(first.fromCache).toBe(false)
    expect(seen[0]['If-None-Match']).toBeUndefined()

    const second = await fetchCatalog(path, { fetchImpl: async (_u, o) => { seen.push(o.headers); return { ok: false, status: 304, headers: new Headers() } } })
    expect(seen[1]['If-None-Match']).toBe('W/"1"')
    expect(seen[1]['If-Modified-Since']).toBe('Tue, 08 Dec 2026 17:07:33 GMT')
    expect(second).toMatchObject({ fromCache: true })
    expect(second.catalog.entradas).toHaveLength(SAMPLE.entradas.length)

    const offline = await fetchCatalog(path, { fetchImpl: async () => { throw new Error('offline') } })
    expect(offline.catalog.entradas).toHaveLength(SAMPLE.entradas.length)
    const broken = await fetchCatalog(path, { fetchImpl: async () => ok({ hola: 1 }) })
    expect(broken.fromCache).toBe(true)
  })

  it('fails without a saved copy', async () => {
    const path = join(mkdtempSync(join(tmpdir(), 'nh-rcp-')), 'c.json')
    await expect(fetchCatalog(path, { fetchImpl: async () => { throw new Error('offline') } })).rejects.toThrow(/Recompendium/)
  })
})
