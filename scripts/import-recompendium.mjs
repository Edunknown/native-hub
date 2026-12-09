// Importa el catálogo de Recompendium (https://recompendium.com) a catalog/sources/recompendium.json.
//
// Fuente principal de recompilaciones y ports: el catálogo público JSON de Recompendium
// (https://recompendium.com/unricopie/catalogo.json, el mismo que usa su launcher Unricopie).
// Las decompilaciones, los mods, las estadísticas de GitHub (stats.json) y algunos campos que
// el JSON aún no trae (homepage, tags, forkOf, abandoned, takedown, repoUrl fuera de GitHub)
// salen de su repositorio de datos, https://github.com/Nio03/unricopie (src/data/).
// Licencia de los datos y textos: CC BY-SA 4.0. Hay que mantener la atribución y,
// si se redistribuye el catálogo derivado, compartirlo con la misma licencia.
//
// Uso:  node scripts/import-recompendium.mjs
// Descarga el JSON (condicional, con ETag/Last-Modified, en .cache/recompendium-catalogo.json),
// clona (o actualiza) el repositorio en .cache/recompendium y lo convierte todo.

import { execFileSync } from 'node:child_process'
import { existsSync } from 'node:fs'
import { mkdir, readdir, readFile, writeFile } from 'node:fs/promises'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { parse } from 'yaml'
import { fetchCatalog, gameFromEntry, projectFromEntry } from './recompendium-catalog.mjs'

const ROOT = fileURLToPath(new URL('..', import.meta.url))
const CACHE = join(ROOT, '.cache', 'recompendium')
const REPO_URL = 'https://github.com/Nio03/unricopie'

await mkdir(join(ROOT, '.cache'), { recursive: true })
const { catalog, url: CATALOG_URL, fromCache } = await fetchCatalog(join(ROOT, '.cache', 'recompendium-catalogo.json'))
if (existsSync(join(CACHE, '.git'))) {
  execFileSync('git', ['-C', CACHE, 'pull', '--ff-only', '-q'], { stdio: 'inherit' })
} else {
  execFileSync('git', ['clone', '--depth', '1', '-q', REPO_URL, CACHE], { stdio: 'inherit' })
}
const commit = execFileSync('git', ['-C', CACHE, 'rev-parse', 'HEAD']).toString().trim()
const commitDate = execFileSync('git', ['-C', CACHE, 'log', '-1', '--format=%cI']).toString().trim()

const DATA = join(CACHE, 'src', 'data')
const gamesYaml = parse(await readFile(join(DATA, 'games.yaml'), 'utf8'))
// Datos de GitHub que Recompendium refresca a diario: estrellas, fechas, licencia y fork.
const stats = JSON.parse(await readFile(join(DATA, 'stats.json'), 'utf8'))

// Carpeta de Recompendium → tipo de proyecto de NATIVE HUB.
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
const readYaml = async (rel) => {
  try { return parse(await readFile(join(DATA, `${rel}.yaml`), 'utf8')) } catch { return null }
}

const projects = []
const usedGames = new Set()
// Juegos que aporta el JSON (título, consola y año); games.yaml añade plataformas e IGDB.
const jsonGames = new Map()

// 1. Recompilaciones y ports: catálogo público JSON.
for (const e of catalog.entradas ?? catalog.entries ?? []) {
  const yaml = e.entry ? await readYaml(e.entry) : null
  const p = projectFromEntry(e, { yaml, stats, gamesYaml })
  if (!p) continue
  projects.push(p)
  if (!jsonGames.has(p.game)) jsonGames.set(p.game, gameFromEntry(e))
  for (const g of p.games) usedGames.add(g)
}
const jsonIds = new Set(projects.map((p) => p.sourceId))

// 2. Decompilaciones: aún no están en el JSON, salen de las fichas YAML del repositorio.
for (const folder of ['decomps']) {
  for (const file of (await readdir(join(DATA, folder))).filter((f) => /\.ya?ml$/.test(f)).sort()) {
    if (jsonIds.has(`${folder}/${file.replace(/\.ya?ml$/, '')}`)) continue
    const y = parse(await readFile(join(DATA, folder, file), 'utf8'))
    if (!y || (!y.repo && !y.repoUrl)) continue
    const gameSlug = y.games?.[0]
    if (!gameSlug || !gamesYaml[gameSlug]) continue
    const kind = folder === 'recomps' ? 'static_recomp' : folder === 'decomps' ? 'decompilation' : (KIND_BY_CATEGORY[y.category] ?? 'other')
    const gameTitle = gamesYaml[gameSlug].name
    const repoName = y.repo ? y.repo.split('/')[1] : null
    // Muchas fichas se llaman como el juego («Pokémon Pokopia (featureJosh)»): para el selector
    // de recompilador se usa el nombre del repositorio, que es lo que distingue a cada proyecto.
    const baseTitle = gameTitle.replace(/\s*\(\d{4}\)$/, '')
    const name = (y.name.startsWith(gameTitle) || y.name.startsWith(baseTitle)) && repoName ? repoName : y.name
    projects.push({
      sourceId: `${folder}/${file.replace(/\.ya?ml$/, '')}`,
      repo: y.repo ?? null,
      repoUrl: y.repoUrl ?? null,
      name,
      game: gameSlug,
      games: y.games,
      platform: y.console,
      kind,
      devStatus: STATUS[y.status] ?? 'unknown',
      abandoned: Boolean(y.abandoned),
      takedown: Boolean(y.takedown),
      developers: y.author ?? (y.repo ? y.repo.split('/')[0] : null),
      toolchain: y.toolchain ?? null,
      homepage: y.homepage ?? null,
      summary: es(y.desc),
      summaryEn: en(y.desc),
      requirementsText: es(y.requirements),
      requirementsTextEn: en(y.requirements),
      tags: y.tags ?? [],
      stars: stats[y.repo]?.stars ?? null,
      createdAt: stats[y.repo]?.createdAt ?? null,
      pushedAt: stats[y.repo]?.pushedAt ?? null,
      license: stats[y.repo]?.license ?? null,
      forkOf: y.forkOf?.label ?? stats[y.repo]?.fork ?? null,
    })
    for (const g of y.games ?? []) usedGames.add(g)
  }
}

// Mods, editores y gestores de mods (src/data/mods). `base` apunta a la ficha del port o la
// recompilación sobre la que funciona («recomps/zelda-majoras-mask»): la app avisa de que hay
// que instalarla antes. Sin `base`, el mod va sobre el juego original (casi siempre de PC).
const MOD_STATUS = { usable: 'playable', stable: 'stable', beta: 'beta', experimental: 'experimental' }
const baseGames = async (base) => {
  try { return parse(await readFile(join(DATA, `${base}.yaml`), 'utf8'))?.games ?? [] } catch { return [] }
}
const mods = []
for (const file of (await readdir(join(DATA, 'mods'))).filter((f) => /\.ya?ml$/.test(f)).sort()) {
  const y = parse(await readFile(join(DATA, 'mods', file), 'utf8'))
  if (!y || (!y.repo && !y.repoUrl && !y.homepage)) continue
  const base = y.base ? String(y.base).replace(/\.ya?ml$/, '') : null
  const modGames = (y.games?.length ? y.games : base ? await baseGames(base) : []).filter((g) => gamesYaml[g])
  mods.push({
    sourceId: `mods/${file.replace(/\.ya?ml$/, '')}`,
    name: y.name,
    kind: y.kind ?? 'mod',
    platform: y.console ?? 'pc',
    games: modGames,
    gameLabel: es(y.game),
    gameLabelEn: en(y.game),
    base,
    repo: y.repo ?? null,
    repoUrl: y.repoUrl ?? null,
    homepage: y.homepage ?? null,
    developers: y.author ?? (y.repo ? y.repo.split('/')[0] : null),
    devStatus: MOD_STATUS[y.status] ?? 'unknown',
    abandoned: Boolean(y.abandoned),
    takedown: Boolean(y.takedown),
    forkOf: y.forkOf?.label ?? stats[y.repo]?.fork ?? null,
    summary: es(y.desc),
    summaryEn: en(y.desc),
    requirementsText: es(y.requirements),
    requirementsTextEn: en(y.requirements),
    tags: y.tags ?? [],
    links: (y.links ?? []).filter((l) => /^https:\/\//.test(l?.url ?? '')).map((l) => ({ label: es(l.label), labelEn: en(l.label), url: l.url })),
    stars: stats[y.repo]?.stars ?? null,
    pushedAt: stats[y.repo]?.pushedAt ?? null,
    license: stats[y.repo]?.license ?? null,
  })
  for (const g of modGames) usedGames.add(g)
}

const games = [...usedGames]
  .filter((slug) => gamesYaml[slug] || jsonGames.has(slug))
  .sort()
  .map((slug) => {
    const g = gamesYaml[slug]
    const j = jsonGames.get(slug)
    return {
      slug,
      title: j?.title ?? g.name,
      platform: g?.platforms?.[0] ?? j?.platform ?? 'other',
      platforms: g?.platforms ?? (j?.platform ? [j.platform] : []),
      year: g?.year ?? j?.year ?? null,
      igdb: g?.igdb ?? null,
      // Portada del catálogo de Recompendium: build-catalog la usa si IGDB no da una.
      coverUrl: j?.coverUrl ?? null,
    }
  })

const out = {
  source: {
    name: 'Recompendium',
    url: 'https://recompendium.com',
    catalog: CATALOG_URL,
    catalogFormat: catalog.formato ?? catalog.schema_version ?? null,
    catalogGenerated: catalog.generado ?? null,
    data: REPO_URL,
    license: 'CC BY-SA 4.0',
    commit,
    commitDate,
  },
  games,
  projects,
  mods,
}
await mkdir(join(ROOT, 'catalog', 'sources'), { recursive: true })
await writeFile(join(ROOT, 'catalog', 'sources', 'recompendium.json'), JSON.stringify(out, null, 1) + '\n')
console.log(`Recompendium · catálogo JSON ${catalog.generado ?? '?'}${fromCache ? ' (sin cambios o copia guardada)' : ''} · repo ${commit.slice(0, 7)} (${commitDate}) · ${games.length} juegos · ${projects.length} proyectos (${jsonIds.size} del JSON) · ${mods.length} mods`)
