// Busca la página de donación que publica el autor de cada proyecto del catálogo y la
// guarda en catalog/sources/funding.json. La app la muestra como «Apoyar al autor».
//
// Es lo mismo que usa GitHub para el botón «Sponsor»: el archivo FUNDING.yml del
// repositorio (.github/, raíz o docs/) o, si no tiene, el del repositorio «.github» de su
// dueño. Solo se miran repositorios de GitHub. Si no hay archivo, no hay enlace.
//
// Uso:
//   node scripts/fetch-funding.mjs           comprueba lo no comprobado en los últimos 7 días
//   node scripts/fetch-funding.mjs --force   vuelve a comprobarlo todo
//
// Después, `npm run catalog:build` (o `-- --offline`) vuelca los enlaces en catalog/catalog.json.

import { existsSync } from 'node:fs'
import { readFile, writeFile } from 'node:fs/promises'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { FUNDING_PATHS, parseFunding } from './funding.mjs'

const ROOT = fileURLToPath(new URL('..', import.meta.url))
const FORCE = process.argv.includes('--force')
const OUT = join(ROOT, 'catalog/sources/funding.json')
const MAX_AGE_MS = 7 * 24 * 3600 * 1000
const CONCURRENCY = 8
const UA = { 'User-Agent': 'native-hub-catalog-builder' }

const readJson = async (p, fallback) => (existsSync(p) ? JSON.parse(await readFile(p, 'utf8')) : fallback)
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))

const catalog = await readJson(join(ROOT, 'catalog/catalog.json'))
const prev = await readJson(OUT, { repos: {} })
const repos = { ...prev.repos }

const ghRepos = [...new Set([
  ...catalog.projects.filter((p) => p.repo?.host === 'github' && p.repo.owner && p.repo.name).map((p) => `${p.repo.owner}/${p.repo.name}`),
  ...catalog.mods.map((m) => m.repoUrl?.match(/^https:\/\/github\.com\/([^/]+\/[^/]+?)\/?$/)?.[1]).filter(Boolean),
])]

/** Texto del archivo o null si no existe. Reintenta los errores del servidor. */
async function raw(repo, path) {
  for (let attempt = 0; attempt < 5; attempt++) {
    const res = await fetch(`https://raw.githubusercontent.com/${repo}/HEAD/${path}`, { headers: UA })
    if (res.status === 404) return null
    if (res.status === 429 || res.status >= 500) { await sleep(2000 * 2 ** attempt); continue }
    if (!res.ok) throw new Error(`HTTP ${res.status}`)
    return await res.text()
  }
  throw new Error('demasiados reintentos')
}

async function fundingOf(repo) {
  for (const path of FUNDING_PATHS) {
    const text = await raw(repo, path)
    if (text != null) return { links: parseFunding(text), file: path }
  }
  return null
}

// El repositorio «.github» de cada dueño se consulta una sola vez.
const owners = new Map()
const ownerFunding = (owner) => {
  if (!owners.has(owner)) owners.set(owner, fundingOf(`${owner}/.github`))
  return owners.get(owner)
}

const todo = ghRepos.filter((r) => FORCE || !repos[r] || Date.now() - Date.parse(repos[r].checkedAt) > MAX_AGE_MS)
console.log(`${ghRepos.length} repositorios de GitHub · ${todo.length} por comprobar`)

let done = 0, failed = 0
async function worker() {
  while (todo.length) {
    const repo = todo.shift()
    try {
      // Como GitHub: el archivo del repositorio manda, aunque no tenga enlaces válidos.
      let found = await fundingOf(repo)
      let from = 'repo'
      if (!found) { found = await ownerFunding(repo.split('/')[0]); from = 'owner' }
      repos[repo] = { links: found?.links ?? [], from: found ? from : null, checkedAt: new Date().toISOString() }
    } catch (err) {
      failed++
      console.warn(`  ${repo}: ${err.message} (se mantiene la comprobación anterior)`)
    }
    if (++done % 100 === 0) console.log(`  ${done} comprobados…`)
  }
}
await Promise.all(Array.from({ length: CONCURRENCY }, worker))

// Un fork o una copia suele traer el FUNDING.yml del original sin tocar: el enlace sería
// del autor del original, no de quien hace este proyecto. Si los mismos enlaces salen en
// repositorios de dueños distintos, se quedan solo en el del original: el que declara
// `forkOf` o, si no, aquel cuyo dueño aparece en los enlaces. Si no se sabe cuál es, se
// dejan en todos.
const forkOf = new Map(catalog.projects.filter((p) => p.forkOf && p.repo?.host === 'github').map((p) => [`${p.repo.owner}/${p.repo.name}`, p.forkOf]))
const sig = (links) => links.map((l) => l.url.toLowerCase()).sort().join(' ')
const bySig = new Map()
for (const [repo, r] of Object.entries(repos)) {
  delete r.copyOf
  if (!r.links?.length) continue
  const k = sig(r.links)
  bySig.set(k, [...(bySig.get(k) ?? []), repo])
}
for (const group of bySig.values()) {
  const owners = new Set(group.map((r) => r.split('/')[0].toLowerCase()))
  if (owners.size < 2) continue
  const named = group.filter((r) => repos[r].links.some((l) => l.url.toLowerCase().includes(r.split('/')[0].toLowerCase())))
  for (const repo of group) {
    const upstream = forkOf.get(repo)
    const original = upstream && group.some((r) => r.toLowerCase() === upstream.toLowerCase()) ? upstream
      : named.length && !named.includes(repo) ? named[0] : null
    if (original && original.split('/')[0].toLowerCase() !== repo.split('/')[0].toLowerCase()) repos[repo].copyOf = original
  }
}

// Solo repositorios que siguen en el catálogo, en orden, para que el diff sea legible.
const keep = new Set(ghRepos)
const sorted = Object.fromEntries(Object.entries(repos).filter(([r]) => keep.has(r)).sort(([a], [b]) => a.localeCompare(b)))
await writeFile(OUT, JSON.stringify({
  $comment: 'Generado por scripts/fetch-funding.mjs a partir del FUNDING.yml de cada repositorio. No editar a mano.',
  repos: sorted,
}, null, 1) + '\n')

const withLinks = Object.values(sorted).filter((r) => r.links.length && !r.copyOf).length
const copies = Object.values(sorted).filter((r) => r.copyOf).length
console.log(`catalog/sources/funding.json · ${Object.keys(sorted).length} repositorios · ${withLinks} con enlace de donación · ${copies} copiados de otro autor (no se muestran) · ${failed} errores`)
