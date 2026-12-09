// Catálogo público de Recompendium: https://recompendium.com/unricopie/catalogo.json
// (CC BY-SA 4.0; se regenera con cada actualización del sitio). Lo usan
// scripts/import-recompendium.mjs y sus pruebas (recompendium-catalog.test.mjs).
//
// La misma conversión existe en la app (crates/core/src/sync.rs, suggestion_from_entry).

import { existsSync } from 'node:fs'
import { readFile, writeFile } from 'node:fs/promises'

export const CATALOG_URL = 'https://recompendium.com/unricopie/catalogo.json'
const USER_AGENT = 'NATIVE-HUB-catalog-import'

const KIND_BY_CATEGORY = {
  'decomp-port': 'decomp_port',
  'fan-remake': 'fan_remake',
  'game-engine': 'engine_reimpl',
  'native-layer': 'native_layer',
  'source-port': 'source_port',
}
const STATUS = { fully: 'complete', playable: 'playable', experimental: 'experimental', stable: 'stable', usable: 'playable', beta: 'beta' }

const es = (v) => (v == null ? null : typeof v === 'string' ? v : (v.es ?? v.en ?? null))
const en = (v) => (v == null ? null : typeof v === 'string' ? v : (v.en ?? v.es ?? null))
/** Primer texto no vacío entre varios nombres de campo (el JSON puede ir ganando campos). */
const text = (e, ...keys) => {
  for (const k of keys) {
    const v = e?.[k]
    if (typeof v === 'string' && v.trim()) return v.trim()
  }
  return null
}
/** Solo imágenes del propio Recompendium, por https. */
const image = (v) => (typeof v === 'string' && v.startsWith('https://recompendium.com/') ? v : null)

/**
 * Descarga el catálogo con petición condicional (ETag / Last-Modified) y lo guarda en `cachePath`.
 * Si falla la red o la respuesta no es válida, usa la copia guardada.
 */
export async function fetchCatalog(cachePath, { fetchImpl = fetch, url = CATALOG_URL } = {}) {
  const cached = existsSync(cachePath) ? JSON.parse(await readFile(cachePath, 'utf8')) : null
  const headers = { 'User-Agent': USER_AGENT }
  if (cached?.etag) headers['If-None-Match'] = cached.etag
  if (cached?.lastModified) headers['If-Modified-Since'] = cached.lastModified
  try {
    const r = await fetchImpl(url, { headers })
    if (r.status === 304 && cached) return { catalog: cached.body, url, fromCache: true }
    if (!r.ok) throw new Error(`HTTP ${r.status}`)
    const body = await r.json()
    if (!Array.isArray(body?.entradas ?? body?.entries) || !(body.entradas ?? body.entries).length) throw new Error('el catálogo no trae entradas')
    await writeFile(cachePath, JSON.stringify({ etag: r.headers.get('etag'), lastModified: r.headers.get('last-modified'), body }))
    return { catalog: body, url, fromCache: false }
  } catch (err) {
    if (!cached) throw new Error(`No se pudo leer el catálogo de Recompendium (${url}): ${err.message}`)
    console.warn(`Catálogo de Recompendium: ${err.message}; se usa la copia guardada`)
    return { catalog: cached.body, url, fromCache: true }
  }
}

/** Juego de una entrada: título, consola, año y portada. */
export function gameFromEntry(e) {
  return {
    slug: e.juego,
    title: text(e, 'nombre') ?? e.juego,
    platform: text(e, 'consola', 'console') ?? 'other',
    year: Number(e.anio) > 0 ? Number(e.anio) : null,
    coverUrl: image(e.arte?.portada),
  }
}

/**
 * Entrada del catálogo → proyecto de catalog/sources/recompendium.json (mismo formato que las
 * fichas YAML). `yaml` es la ficha del repositorio, si existe, para los campos que el JSON aún
 * no trae; `stats`, el stats.json del repositorio; `gamesYaml`, su games.yaml.
 */
export function projectFromEntry(e, { yaml = null, stats = {}, gamesYaml = {} } = {}) {
  const sourceId = text(e, 'entry')
  const game = text(e, 'juego', 'game')
  if (!sourceId || !game) return null
  const folder = sourceId.split('/')[0]
  const jsonRepo = text(e, 'repo')
  const repo = jsonRepo && /^[\w.-]+\/[\w.-]+$/.test(jsonRepo) ? jsonRepo : (yaml?.repo ?? null)
  const repoUrl = text(e, 'repo_url', 'repoUrl') ?? yaml?.repoUrl ?? null
  if (!repo && !repoUrl) return null

  const gameTitle = text(e, 'nombre') ?? gamesYaml[game]?.name ?? game
  const repoName = repo ? repo.split('/')[1] : repoUrl.replace(/\/+$/, '').split('/').pop()
  // Muchas fichas se llaman como el juego («Pokémon Pokopia (featureJosh)»): para el selector
  // de recompilador se usa el nombre del repositorio, que es lo que distingue a cada proyecto.
  const baseTitle = gameTitle.replace(/\s*\(\d{4}\)$/, '')
  const raw = text(e, 'proyecto', 'project') ?? yaml?.name ?? repoName
  const name = raw.startsWith(gameTitle) || raw.startsWith(baseTitle) ? repoName : raw
  const kind = folder === 'recomps' ? 'static_recomp' : folder === 'decomps' ? 'decompilation' : (KIND_BY_CATEGORY[text(e, 'metodo', 'category')] ?? 'other')
  const st = repo ? stats[repo] : undefined
  const extra = {}
  for (const [k, keys] of [['id', ['id']], ['updatedAt', ['updated_at', 'actualizado']], ['platforms', ['plataformas', 'platforms']], ['assetPattern', ['patron_assets', 'asset_pattern', 'assets']], ['userFiles', ['archivos_usuario', 'user_files']]]) {
    const v = keys.map((key) => e[key]).find((x) => x != null)
    if (v != null) extra[k] = v
  }
  return {
    sourceId,
    repo,
    repoUrl: repo ? null : repoUrl,
    name,
    game,
    games: yaml?.games?.length ? yaml.games : [game],
    platform: text(e, 'consola', 'console') ?? yaml?.console ?? null,
    kind,
    devStatus: STATUS[text(e, 'estado', 'status')] ?? 'unknown',
    abandoned: Boolean(e.abandonado ?? e.abandoned ?? yaml?.abandoned),
    takedown: Boolean(e.takedown ?? yaml?.takedown),
    // «retirado» y «sin_enlace» del catálogo de Recompendium.
    withdrawn: Boolean(e.retirado),
    noLink: Boolean(e.sin_enlace),
    developers: text(e, 'autor', 'author') ?? yaml?.author ?? (repo ? repo.split('/')[0] : null),
    toolchain: text(e, 'toolchain') ?? yaml?.toolchain ?? null,
    homepage: text(e, 'homepage', 'web') ?? yaml?.homepage ?? null,
    summary: es(e.desc) ?? es(yaml?.desc),
    summaryEn: en(e.desc) ?? en(yaml?.desc),
    requirementsText: es(e.requisitos) ?? es(yaml?.requirements),
    requirementsTextEn: en(e.requisitos) ?? en(yaml?.requirements),
    tags: Array.isArray(e.tags) ? e.tags : (yaml?.tags ?? []),
    stars: typeof e.estrellas === 'number' ? e.estrellas : (st?.stars ?? null),
    latestVersion: text(e, 'version'),
    latestVersionDate: text(e, 'fecha'),
    createdAt: st?.createdAt ?? null,
    pushedAt: st?.pushedAt ?? null,
    license: st?.license ?? null,
    forkOf: yaml?.forkOf?.label ?? st?.fork ?? null,
    ...(Object.keys(extra).length ? { recompendium: extra } : {}),
  }
}
