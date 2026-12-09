import { mkdtempSync, readFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { fetchCatalog, gameFromEntry, projectFromEntry } from './recompendium-catalog.mjs'

// 8 entradas reales del catálogo (8 dic 2026), con los textos recortados.
const SAMPLE = JSON.parse(readFileSync(new URL('../crates/core/tests/fixtures/recompendium-catalogo.json', import.meta.url), 'utf8'))
const byId = (id) => SAMPLE.entradas.find((e) => e.entry === id)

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
      stars: 90,
      latestVersion: 'v1.0.3',
      pushedAt: '2026-11-20T00:00:00Z',
      license: 'MIT',
      withdrawn: false,
      takedown: false,
    })
    expect(p.summaryEn).toMatch(/^An unofficial native PC port/)
    expect(p.requirementsText).toMatch(/^Tu propia copia/)
  })

  it('maps ports by method and keeps distinct project names', () => {
    const p = projectFromEntry(byId('ports/2ship2harkinian'))
    expect(p.kind).toBe('decomp_port')
    expect(p.name).toBe('2 Ship 2 Harkinian')
    expect(p.toolchain).toBeNull()
  })

  it('takes fields the JSON lacks from the YAML entry', () => {
    const yaml = { homepage: 'https://example.org', tags: ['vulkan'], takedown: true, forkOf: { label: 'otro/repo' }, games: ['ace-combat-6-fires-of-liberation', 'extra'] }
    const p = projectFromEntry(byId('recomps/ace-combat-6'), { yaml })
    expect(p).toMatchObject({ homepage: 'https://example.org', tags: ['vulkan'], takedown: true, withdrawn: true, forkOf: 'otro/repo' })
    expect(p.games).toEqual(['ace-combat-6-fires-of-liberation', 'extra'])
    expect(p.latestVersion).toBeNull()
  })

  it('uses the YAML repoUrl when the JSON has no GitHub repo, and skips entries without one', () => {
    expect(projectFromEntry(byId('recomps/digimon-world'))).toBeNull()
    const p = projectFromEntry(byId('recomps/digimon-world'), { yaml: { repoUrl: 'https://gitlab.com/x/digimon' } })
    expect(p.repo).toBeNull()
    expect(p.repoUrl).toBe('https://gitlab.com/x/digimon')
    expect(p.name).toBe('digimon')
  })

  it('skips entries without a game', () => {
    expect(projectFromEntry(byId('ports/scummvm'))).toBeNull()
  })

  it('accepts fields Recompendium may add later', () => {
    const p = projectFromEntry({ ...byId('recomps/banjo-kazooie'), id: 'b1', updated_at: '2026-12-20', plataformas: ['windows'], archivos_usuario: [{ tipo: 'rom' }] })
    expect(p.recompendium).toEqual({ id: 'b1', updatedAt: '2026-12-20', platforms: ['windows'], userFiles: [{ tipo: 'rom' }] })
  })
})

describe('gameFromEntry', () => {
  it('keeps the cover from Recompendium only', () => {
    expect(gameFromEntry(byId('recomps/banjo-kazooie'))).toEqual({ slug: 'banjo-kazooie', title: 'Banjo-Kazooie', platform: 'n64', year: 1998, coverUrl: 'https://recompendium.com/portadas/banjo-kazooie.webp' })
    expect(gameFromEntry(byId('recomps/ipod-click-wheel-recomps'))).toMatchObject({ year: null, coverUrl: null })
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
