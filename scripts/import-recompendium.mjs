// Importa el catálogo de Recompendium (https://recompendium.com) a catalog/sources/recompendium.json.
//
// Fuente principal: los datos abiertos de Recompendium (https://recompendium.com/datos/catalogo.json,
// documentados en https://recompendium.com/es/datos/), con recomps, ports, decompilaciones y
// mods. Las herramientas no se importan (no son juegos). Las estadísticas de GitHub (stats.json),
// IGDB (games.yaml) y algunos campos que el JSON no trae (homepage, forkOf, el `base` de los
// mods, sus enlaces y la dirección de los repositorios fuera de GitHub) salen de su repositorio
// de datos, https://github.com/Nio03/unricopie (src/data/).
// Licencia de los datos y textos: CC BY-SA 4.0. Hay que mantener la atribución y,
// si se redistribuye el catálogo derivado, compartirlo con la misma licencia.
//
// Uso:  node scripts/import-recompendium.mjs
// Descarga el JSON (condicional, con ETag/Last-Modified, en .cache/recompendium-catalogo.json),
// clona (o actualiza) el repositorio en .cache/recompendium y lo convierte todo.

import { execFileSync } from 'node:child_process'
import { existsSync } from 'node:fs'
import { mkdir, readFile, writeFile } from 'node:fs/promises'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { parse } from 'yaml'
import { CATALOG_FORMAT, entryId, entryType, fetchCatalog, gamesFromEntry, modFromEntry, projectFromEntry } from './recompendium-catalog.mjs'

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

if (Number(catalog.formato) > CATALOG_FORMAT) console.warn(`Catálogo de Recompendium en formato ${catalog.formato} (este script entiende el ${CATALOG_FORMAT}): se lee lo que se entiende`)

const DATA = join(CACHE, 'src', 'data')
const gamesYaml = parse(await readFile(join(DATA, 'games.yaml'), 'utf8'))
// Datos de GitHub que Recompendium refresca a diario: estrellas, fechas, licencia y fork.
const stats = JSON.parse(await readFile(join(DATA, 'stats.json'), 'utf8'))

const readYaml = async (rel) => {
  try { return parse(await readFile(join(DATA, `${rel}.yaml`), 'utf8')) } catch { return null }
}

const projects = []
const mods = []
const usedGames = new Set()
// Juegos que aporta el JSON (título, consola y año); games.yaml añade plataformas e IGDB.
const jsonGames = new Map()
const counts = { recomp: 0, port: 0, decomp: 0, mod: 0, tool: 0, skipped: 0 }

for (const e of catalog.entradas ?? catalog.entries ?? []) {
  const id = entryId(e)
  const type = entryType(e)
  // Las herramientas (recompiladores, bibliotecas, launchers) no son juegos: no entran.
  if (!id || type === 'tool') { if (type === 'tool') counts.tool++; continue }
  const yaml = await readYaml(id)
  const item = type === 'mod' ? modFromEntry(e, { yaml, stats }) : projectFromEntry(e, { yaml, stats, gamesYaml })
  if (!item) { counts.skipped++; continue }
  counts[type] = (counts[type] ?? 0) + 1
  ;(type === 'mod' ? mods : projects).push(item)
  for (const g of gamesFromEntry(e)) if (!jsonGames.has(g.slug)) jsonGames.set(g.slug, g)
  for (const g of item.games) usedGames.add(g)
}
// Un mod sin juegos propios va sobre los de su ficha base.
const bySource = new Map(projects.map((p) => [p.sourceId, p]))
for (const m of mods) {
  if (!m.games.length && m.base) m.games = bySource.get(m.base)?.games ?? (await readYaml(m.base))?.games ?? []
  m.games = m.games.filter((g) => gamesYaml[g] || jsonGames.has(g))
  for (const g of m.games) usedGames.add(g)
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
console.log(`Recompendium · catálogo JSON ${catalog.generado ?? '?'}${fromCache ? ' (sin cambios o copia guardada)' : ''} · repo ${commit.slice(0, 7)} (${commitDate}) · ${games.length} juegos · ${counts.recomp} recomps · ${counts.port} ports · ${counts.decomp} decomps · ${counts.mod} mods · ${counts.tool} herramientas sin importar · ${counts.skipped} sin repositorio o sin juego`)
