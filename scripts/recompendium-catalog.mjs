// Datos abiertos de Recompendium: https://recompendium.com/datos/catalogo.json
// (documentación: https://recompendium.com/es/datos/). Fichas CC BY-SA 4.0; se regenera con
// cada actualización del sitio y pide leerlo como mucho una vez al día, de forma condicional.
// Trae recomps, ports, decompilaciones, mods y herramientas. Lo usan
// scripts/import-recompendium.mjs y sus pruebas (recompendium-catalog.test.mjs).
//
// La misma conversión existe en la app (crates/core/src/sync.rs, suggestion_from_entry).

import { existsSync } from 'node:fs'
import { readFile, writeFile } from 'node:fs/promises'

export const CATALOG_URL = 'https://recompendium.com/datos/catalogo.json'
/** Formato (`formato`) que entiende este script. Uno mayor se lee igual, con aviso. */
export const CATALOG_FORMAT = 1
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

/** Id estable de la ficha («recomps/zelda-majoras-mask»). `entry` es el nombre del formato anterior. */
export const entryId = (e) => text(e, 'id', 'entry')

const TYPE_BY_FOLDER = { recomps: 'recomp', ports: 'port', decomps: 'decomp', mods: 'mod', tools: 'tool' }
/** recomp, port, decomp, mod o tool. */
export const entryType = (e) => text(e, 'tipo') ?? TYPE_BY_FOLDER[(entryId(e) ?? '').split('/')[0]] ?? null

/** Juegos de la entrada, en orden: [{ id, nombre }]. */
export function entryGames(e) {
  if (Array.isArray(e?.juegos)) return e.juegos.filter((g) => typeof g?.id === 'string' && g.id).map((g) => ({ id: g.id, nombre: text(g, 'nombre') ?? g.id }))
  const g = text(e, 'juego', 'game')
  return g ? [{ id: g, nombre: text(e, 'nombre') ?? g }] : []
}

/** Consola original (la primera, si hay varias). */
const consoleOf = (e) => (Array.isArray(e?.consolas) ? e.consolas.find((c) => typeof c === 'string' && c) : null) ?? text(e, 'consola', 'console')

/**
 * Repositorio de GitHub («owner/repo»). Con `forja` vacía el repositorio está en otra dirección
 * que el JSON no da: se usa la de la ficha YAML, si existe.
 */
function githubRepo(e) {
  const forja = text(e, 'forja')
  if ('forja' in (e ?? {}) && forja !== 'github') return null
  const r = text(e, 'repo')
  return r && /^[\w.-]+\/[\w.-]+$/.test(r) ? r : null
}

/** Datos propios de Recompendium que la app enseña: id, última edición, sistemas y ficha. */
function extraOf(e) {
  const extra = {}
  const id = entryId(e)
  if (id) extra.id = id
  const updated = text(e, 'actualizado', 'updated_at')
  if (updated) extra.updatedAt = updated
  const systems = (Array.isArray(e.sistemas) ? e.sistemas : Array.isArray(e.plataformas) ? e.plataformas : []).filter((s) => ['windows', 'linux', 'macos'].includes(s))
  if (systems.length) extra.systems = systems
  const url = e.url && typeof e.url === 'object' ? e.url : null
  const page = (v) => (typeof v === 'string' && v.startsWith('https://recompendium.com/') ? v : null)
  if (page(url?.es) || page(url?.en)) extra.url = { es: page(url?.es) ?? page(url?.en), en: page(url?.en) ?? page(url?.es) }
  return extra
}

/** Juegos de una entrada: título, consola, año y portada (la portada y el año, del primero). */
export function gamesFromEntry(e) {
  const platform = consoleOf(e) ?? 'other'
  return entryGames(e).map((g, i) => ({
    slug: g.id,
    title: g.nombre,
    platform,
    year: i === 0 && Number(e.anio) > 0 ? Number(e.anio) : null,
    coverUrl: i === 0 ? image(e.portada ?? e.arte?.portada) : null,
  }))
}

/** Primer juego de la entrada (compatibilidad con las llamadas anteriores). */
export const gameFromEntry = (e) => gamesFromEntry(e)[0] ?? null

/**
 * Entrada del catálogo (recomp, port o decomp) → proyecto de catalog/sources/recompendium.json
 * (mismo formato que las fichas YAML). `yaml` es la ficha del repositorio, si existe, para los
 * campos que el JSON no trae; `stats`, el stats.json del repositorio; `gamesYaml`, su games.yaml.
 */
export function projectFromEntry(e, { yaml = null, stats = {}, gamesYaml = {} } = {}) {
  const sourceId = entryId(e)
  const type = entryType(e)
  if (!sourceId || !['recomp', 'port', 'decomp'].includes(type)) return null
  const games = entryGames(e)
  if (!games.length) return null
  const game = games[0].id
  const repo = githubRepo(e) ?? ('forja' in e ? null : (yaml?.repo ?? null))
  const repoUrl = repo ? null : (text(e, 'repo_url', 'repoUrl') ?? yaml?.repoUrl ?? null)
  if (!repo && !repoUrl) return null

  const gameTitle = games[0].nombre ?? gamesYaml[game]?.name ?? game
  const repoName = repo ? repo.split('/')[1] : repoUrl.replace(/\/+$/, '').split('/').pop()
  // Muchas fichas se llaman como el juego («Pokémon Pokopia (featureJosh)»): para el selector
  // de recompilador se usa el nombre del repositorio, que es lo que distingue a cada proyecto.
  const baseTitle = gameTitle.replace(/\s*\(\d{4}\)$/, '')
  const raw = text(e, 'tipo') ? (text(e, 'nombre') ?? repoName) : (text(e, 'proyecto', 'project') ?? yaml?.name ?? repoName)
  const name = raw.startsWith(gameTitle) || raw.startsWith(baseTitle) ? repoName : raw
  const kind = type === 'recomp' ? 'static_recomp' : type === 'decomp' ? 'decompilation' : (KIND_BY_CATEGORY[text(e, 'categoria', 'metodo', 'category')] ?? 'other')
  const st = repo ? stats[repo] : undefined
  const tags = Array.isArray(e.etiquetas) ? e.etiquetas : Array.isArray(e.tags) ? e.tags : (yaml?.tags ?? [])
  const extra = extraOf(e)
  return {
    sourceId,
    repo,
    repoUrl,
    name,
    game,
    games: games.map((g) => g.id),
    platform: consoleOf(e) ?? yaml?.console ?? null,
    kind,
    devStatus: STATUS[text(e, 'estado', 'status')] ?? 'unknown',
    abandoned: Boolean(e.abandonado ?? e.abandoned ?? yaml?.abandoned),
    // «retirado»: retirado por un aviso legal (DMCA). La ficha se queda, pero no se instala.
    takedown: Boolean(e.retirado || e.takedown || yaml?.takedown),
    withdrawn: Boolean(e.retirado),
    // «sin_enlace»: Recompendium no enlaza el repositorio (p. ej. Switch 2 que aún no cumple su regla).
    noLink: Boolean(e.sin_enlace),
    developers: text(e, 'autor', 'author') ?? yaml?.author ?? (repo ? repo.split('/')[0] : null),
    toolchain: text(e, 'toolchain') ?? yaml?.toolchain ?? null,
    homepage: text(e, 'homepage', 'web') ?? yaml?.homepage ?? null,
    summary: es(e.desc) ?? es(yaml?.desc),
    summaryEn: en(e.desc) ?? en(yaml?.desc),
    requirementsText: es(e.requisitos) ?? es(yaml?.requirements),
    requirementsTextEn: en(e.requisitos) ?? en(yaml?.requirements),
    tags,
    stars: typeof e.estrellas === 'number' ? e.estrellas : (st?.stars ?? null),
    latestVersion: text(e, 'version'),
    latestVersionDate: text(e, 'fecha_version', 'fecha'),
    createdAt: st?.createdAt ?? null,
    pushedAt: st?.pushedAt ?? null,
    license: st?.license ?? null,
    forkOf: yaml?.forkOf?.label ?? st?.fork ?? null,
    ...(Object.keys(extra).length ? { recompendium: extra } : {}),
  }
}

const MOD_STATUS = { usable: 'playable', stable: 'stable', beta: 'beta', experimental: 'experimental' }
const MOD_KINDS = new Set(['mod', 'editor', 'manager'])

/**
 * Entrada `mod` del catálogo → mod de catalog/sources/recompendium.json. El JSON no dice sobre
 * qué ficha funciona (`base`) ni trae enlaces o web: eso sale de la ficha YAML, si existe.
 */
export function modFromEntry(e, { yaml = null, stats = {} } = {}) {
  const sourceId = entryId(e)
  if (!sourceId || entryType(e) !== 'mod') return null
  const repo = githubRepo(e) ?? ('forja' in e ? null : (yaml?.repo ?? null))
  const repoUrl = repo ? null : (yaml?.repoUrl ?? null)
  const homepage = yaml?.homepage ?? null
  if (!repo && !repoUrl && !homepage) return null
  const st = repo ? stats[repo] : undefined
  const category = text(e, 'categoria') ?? yaml?.kind
  const extra = extraOf(e)
  return {
    sourceId,
    name: text(e, 'nombre') ?? yaml?.name ?? sourceId.split('/')[1],
    kind: MOD_KINDS.has(category) ? category : 'mod',
    platform: consoleOf(e) ?? yaml?.console ?? 'pc',
    games: entryGames(e).map((g) => g.id),
    gameLabel: es(yaml?.game),
    gameLabelEn: en(yaml?.game),
    base: yaml?.base ? String(yaml.base).replace(/\.ya?ml$/, '') : null,
    repo,
    repoUrl,
    homepage,
    developers: text(e, 'autor') ?? yaml?.author ?? (repo ? repo.split('/')[0] : null),
    devStatus: MOD_STATUS[text(e, 'estado')] ?? 'unknown',
    abandoned: Boolean(e.abandonado ?? yaml?.abandoned),
    takedown: Boolean(e.retirado || yaml?.takedown),
    noLink: Boolean(e.sin_enlace),
    forkOf: yaml?.forkOf?.label ?? st?.fork ?? null,
    summary: es(e.desc) ?? es(yaml?.desc),
    summaryEn: en(e.desc) ?? en(yaml?.desc),
    requirementsText: es(e.requisitos) ?? es(yaml?.requirements),
    requirementsTextEn: en(e.requisitos) ?? en(yaml?.requirements),
    tags: Array.isArray(e.etiquetas) ? e.etiquetas : (yaml?.tags ?? []),
    links: (yaml?.links ?? []).filter((l) => /^https:\/\//.test(l?.url ?? '')).map((l) => ({ label: es(l.label), labelEn: en(l.label), url: l.url })),
    stars: typeof e.estrellas === 'number' ? e.estrellas : (st?.stars ?? null),
    latestVersion: text(e, 'version'),
    latestVersionDate: text(e, 'fecha_version'),
    pushedAt: st?.pushedAt ?? null,
    license: st?.license ?? null,
    ...(Object.keys(extra).length ? { recompendium: extra } : {}),
  }
}
