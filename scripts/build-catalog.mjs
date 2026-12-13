// Construye catalog/catalog.json: une las fuentes (manual + Recompendium) y comprueba
// en GitHub la última release de cada proyecto y si publica un ejecutable para Windows.
//
// Nada se inventa: lo que no se puede comprobar queda en null y la interfaz lo muestra
// como «por verificar». Un proyecto solo es instalable si su última release tiene un
// archivo Windows reconocible.
//
// Uso:
//   node scripts/build-catalog.mjs            comprueba lo no comprobado en las últimas 12 h
//   node scripts/build-catalog.mjs --force    vuelve a comprobarlo todo
//   node scripts/build-catalog.mjs --offline  solo une las fuentes, sin red
//
// La comprobación usa las páginas públicas de releases de github.com (no la API REST,
// cuyo límite sin token es de 60 consultas por hora). En la fase 3 la app hará esto
// con la API oficial, ETag y token opcional.

import { existsSync } from 'node:fs'
import { mkdir, readFile, writeFile } from 'node:fs/promises'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { pickLinuxAsset } from './linux-asset.mjs'
import { macosAssets } from './macos-asset.mjs'

const ROOT = fileURLToPath(new URL('..', import.meta.url))
const args = new Set(process.argv.slice(2))
const FORCE = args.has('--force')
const OFFLINE = args.has('--offline')
const MAX_AGE_MS = 12 * 3600 * 1000
const CONCURRENCY = 6

const readJson = async (p, fallback) => (existsSync(p) ? JSON.parse(await readFile(p, 'utf8')) : fallback)

const manual = await readJson(join(ROOT, 'catalog/sources/manual.json'))
const recomp = await readJson(join(ROOT, 'catalog/sources/recompendium.json'), { source: null, games: [], projects: [] })
const cachePath = join(ROOT, '.cache/releases.json')
const cache = await readJson(cachePath, {})

// ---------- 1. Unir fuentes ----------
const platforms = manual.platforms
const platformSlugs = new Set(platforms.map((p) => p.slug))
const games = new Map()
for (const g of recomp.games) games.set(g.slug, { ...g, source: 'recompendium' })
for (const g of manual.games) games.set(g.slug, { platforms: [g.platform], igdb: null, ...games.get(g.slug), ...g, source: 'manual' })

// Correcciones puntuales de juegos importados (ID de IGDB o portada fijada a mano).
for (const [slug, fix] of Object.entries(manual.gameOverrides ?? {})) {
  if (slug.startsWith('$')) continue
  const g = games.get(slug)
  if (!g) { console.warn(`manual.gameOverrides: juego desconocido ${slug}`); continue }
  Object.assign(g, fix)
}

// Portadas de IGDB (scripts/fetch-covers.mjs). Se guarda solo el image_id; la imagen la
// descarga la app. Un `cover` fijado a mano manda; `cover: null` la quita a propósito.
const igdbCovers = (await readJson(join(ROOT, 'catalog/sources/igdb-covers.json'), { covers: {} })).covers
// Si IGDB no da portada, la del catálogo público de Recompendium (`rcp-<juego>`, la app la
// descarga de recompendium.com/portadas/; las versiones anteriores de la app la ignoran).
const rcpCover = (url) => {
  const m = /^https:\/\/recompendium\.com\/portadas\/([a-z0-9][a-z0-9-]{0,95})\.webp$/.exec(url ?? '')
  return m ? `rcp-${m[1]}` : null
}
for (const g of games.values()) {
  if (!('cover' in g)) g.cover = (g.igdb && igdbCovers[g.igdb]?.imageId) || rcpCover(g.coverUrl) || null
  if (g.cover != null && !/^([a-z0-9]{1,40}|rcp-[a-z0-9][a-z0-9-]{0,95})$/.test(g.cover)) throw new Error(`Juego ${g.slug}: portada no válida ${g.cover}`)
  delete g.coverUrl
}

// Capturas de IGDB (también de scripts/fetch-covers.mjs), solo image_id. `screenshots`
// fijado a mano en manual.json manda; `screenshots: []` las quita a propósito.
const igdbShots = (await readJson(join(ROOT, 'catalog/sources/igdb-screenshots.json'), { screenshots: {} })).screenshots
for (const g of games.values()) {
  if (!('screenshots' in g)) g.screenshots = (g.igdb && igdbShots[g.igdb]) || []
  for (const s of g.screenshots) if (!/^[a-z0-9]{1,40}$/.test(s)) throw new Error(`Juego ${g.slug}: captura no válida ${s}`)
}

// Enlaces de donación del FUNDING.yml de cada repositorio (scripts/fetch-funding.mjs).
const fundingRepos = (await readJson(join(ROOT, 'catalog/sources/funding.json'), { repos: {} })).repos
const fundingOf = (repo) => {
  const f = repo ? fundingRepos[repo] : null
  // copyOf: el FUNDING.yml es el del proyecto original, no de este autor.
  const links = (f && !f.copyOf && f.links) || []
  const ok = links.filter((l) => typeof l.kind === 'string' && /^https:\/\//.test(l.url ?? '')).map(({ kind, url }) => ({ kind, url }))
  return ok.length ? ok : null
}

const key = (repo) => repo?.toLowerCase() ?? null
const projects = new Map()
for (const p of recomp.projects) {
  const repo = manual.repoMoves[p.repo] ?? p.repo
  const k = key(repo) ?? key(p.repoUrl)
  if (projects.has(k)) continue // mismo repositorio en dos fichas: se queda la primera
  const moved = repo !== p.repo
  // Si el repositorio cambió de dueño, el autor pasa a ser el dueño nuevo.
  const developers = moved && p.developers === p.repo.split('/')[0] ? repo.split('/')[0] : p.developers
  projects.set(k, { ...p, repo, developers, repoMovedFrom: moved ? p.repo : null, source: 'recompendium' })
}
for (const m of manual.projects) {
  const k = key(m.repo)
  const prev = projects.get(k)
  if (!prev && !m.game) {
    console.warn(`manual: ${m.repo} no está en las fuentes y no define juego; se ignora`)
    continue
  }
  projects.set(k, {
    tags: [], abandoned: false, takedown: false, forkOf: null, toolchain: null, homepage: null, requirementsText: null,
    summary: null, repoUrl: null, devStatus: 'unknown', games: m.game ? [m.game] : [],
    ...prev,
    ...m,
    source: prev ? `${prev.source}+manual` : 'manual',
  })
}

// Adaptadores revisados (catalog/adapters/*.json), uno por proyecto, por repositorio.
const { readdir } = await import('node:fs/promises')
const adapterDir = join(ROOT, 'catalog/adapters')
for (const f of existsSync(adapterDir) ? (await readdir(adapterDir)).filter((n) => n.endsWith('.json')) : []) {
  const a = JSON.parse(await readFile(join(adapterDir, f), 'utf8'))
  const target = projects.get(key(a.repo))
  if (!target) { console.warn(`adaptador ${f}: el repositorio ${a.repo} no está en el catálogo`); continue }
  target.adapter = a.adapter
}

for (const p of projects.values()) {
  if (!games.has(p.game)) throw new Error(`Proyecto ${p.repo}: juego desconocido ${p.game}`)
  p.platform ??= games.get(p.game).platform
  if (!platformSlugs.has(p.platform)) throw new Error(`Proyecto ${p.repo}: plataforma desconocida ${p.platform}`)
}

// Slugs estables y únicos a partir del repositorio. Un proyecto que ya estaba en el catálogo
// conserva su slug: primero por repositorio y, si Recompendium le cambió el repositorio, por
// sourceId. La biblioteca, las descargas y las partidas guardadas se enlazan por slug.
const previous = await readJson(join(ROOT, 'catalog/catalog.json'), { projects: [] })
const prevByRepo = new Map((previous.projects ?? []).filter((p) => p.repoUrl).map((p) => [p.repoUrl.toLowerCase(), p.slug]))
const prevBySource = new Map((previous.projects ?? []).filter((p) => p.sourceId).map((p) => [p.sourceId, p.slug]))
const used = new Set()
const urlOf = (p) => (p.repo ? `https://github.com/${p.repo}` : p.repoUrl).toLowerCase()
for (const pass of [(p) => prevByRepo.get(urlOf(p)), (p) => (p.sourceId ? prevBySource.get(p.sourceId) : null)]) {
  for (const p of projects.values()) {
    if (p.slug) continue
    const keep = pass(p)
    if (keep && !used.has(keep)) { used.add(keep); p.slug = keep }
  }
}
for (const p of projects.values()) {
  if (p.slug) continue
  const base = (p.repo ?? p.repoUrl.replace(/^https?:\/\/[^/]+\//, '')).toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '')
  let slug = base, n = 2
  while (used.has(slug)) slug = `${base}-${n++}`
  used.add(slug)
  p.slug = slug
}

// ---------- 2. Comprobar releases en github.com ----------
const UA = { 'User-Agent': 'native-hub-catalog-builder' }
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))

async function get(url, opts = {}) {
  for (let attempt = 0; attempt < 5; attempt++) {
    const res = await fetch(url, { headers: UA, ...opts })
    if (res.status === 429 || res.status >= 500) { await sleep(2000 * 2 ** attempt); continue }
    return res
  }
  throw new Error(`demasiados reintentos: ${url}`)
}

const SIZE_UNITS = { Bytes: 1, KB: 1024, MB: 1024 ** 2, GB: 1024 ** 3 }

function parseAssets(html, repo, tag) {
  const assets = []
  const marker = `/${repo}/releases/download/`
  const parts = html.split(`href="${marker}`)
  for (const chunk of parts.slice(1)) {
    const path = chunk.slice(0, chunk.indexOf('"'))
    const name = decodeURIComponent(path.slice(path.lastIndexOf('/') + 1))
    const sha = chunk.match(/sha256:([0-9a-f]{64})/)?.[1] ?? null
    const size = chunk.match(/>(\d+(?:\.\d+)?) (Bytes|KB|MB|GB)</)
    const date = chunk.match(/datetime="([^"]+)"/)?.[1] ?? null
    assets.push({
      name,
      url: `https://github.com${marker}${path}`,
      sha256: sha,
      size: size ? Math.round(parseFloat(size[1]) * SIZE_UNITS[size[2]]) : null,
      sizeApprox: true,
      uploadedAt: date,
    })
  }
  // Los «Source code (zip/tar.gz)» usan /archive/, no /releases/download/, así que no entran.
  return assets.filter((a) => a.url.includes(`/download/${encodeURIComponent(tag)}/`) || a.url.includes(`/download/${tag}/`))
}

// Repositorios que publican varios juegos: `releaseTagPattern` (manual.json) elige la release
// más reciente cuya etiqueta encaja, en vez de la última del repositorio.
const tagPatternByRepo = new Map(manual.projects.filter((m) => m.releaseTagPattern).map((m) => [m.repo, m.releaseTagPattern]))

async function checkRepo(repo) {
  let tag
  const pattern = tagPatternByRepo.get(repo)
  if (pattern) {
    const res = await get(`https://github.com/${repo}/releases`)
    if (res.status === 404) return { repoExists: false, release: null }
    const html = res.ok ? await res.text() : ''
    const re = new RegExp(pattern)
    const tags = [...html.matchAll(/\/releases\/tag\/([^"/?#]+)"/g)].map((x) => decodeURIComponent(x[1]))
    tag = tags.find((t) => re.test(t))
    if (!tag) return { repoExists: true, release: null }
  } else {
    const res = await get(`https://github.com/${repo}/releases/latest`, { redirect: 'manual' })
    if (res.status === 404) return { repoExists: false, release: null }
    const loc = res.headers.get('location') ?? ''
    const m = loc.match(/\/releases\/tag\/([^/?#]+)$/)
    if (!m) return { repoExists: true, release: null } // sin releases publicadas
    tag = decodeURIComponent(m[1])
  }
  const page = await get(`https://github.com/${repo}/releases/expanded_assets/${encodeURIComponent(tag)}`)
  const html = page.ok ? await page.text() : ''
  // Un repositorio renombrado redirige: los enlaces de descarga llevan el nombre nuevo.
  const actual = page.url?.match(/^https:\/\/github\.com\/([^/]+\/[^/]+)\/releases\//)?.[1] ?? repo
  const assets = parseAssets(html, actual, tag)
  const publishedAt = assets.map((a) => a.uploadedAt).filter(Boolean).sort().at(-1) ?? null
  return { repoExists: true, release: { tag, url: `https://github.com/${repo}/releases/tag/${encodeURIComponent(tag)}`, publishedAt, prerelease: null, assets } }
}

// Mods de Recompendium: mismo repositorio no se repite y el `base` (ficha de Recompendium)
// se traduce al slug del proyecto de NATIVE HUB, si está en el catálogo.
// (Una ficha descartada por repetir repositorio apunta al proyecto que se quedó.)
const projectBySource = new Map(recomp.projects.map((p) => [p.sourceId, projects.get(key(manual.repoMoves[p.repo] ?? p.repo) ?? key(p.repoUrl))]).filter(([, v]) => v))
const mods = []
const usedModSlugs = new Set()
for (const m of recomp.mods ?? []) {
  const base = m.base ? projectBySource.get(m.base) ?? null : null
  if (m.base && !base) console.warn(`mod ${m.sourceId}: la ficha base ${m.base} no está en el catálogo`)
  const raw = (m.repo ?? m.repoUrl?.replace(/^https?:\/\/[^/]+\//, '') ?? m.sourceId.split('/')[1]).toLowerCase()
  const baseSlug = raw.replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '')
  let slug = baseSlug, n = 2
  while (usedModSlugs.has(slug)) slug = `${baseSlug}-${n++}`
  usedModSlugs.add(slug)
  const modGames = m.games.filter((g) => games.has(g))
  mods.push({ ...m, slug, games: modGames, baseProject: base?.slug ?? null, baseName: base?.name ?? null })
}

const ghRepos = [...[...projects.values()].filter((p) => p.repo).map((p) => p.repo), ...mods.filter((m) => m.repo).map((m) => m.repo)]
// Una release que ya no encaja con su `releaseTagPattern` se vuelve a comprobar.
// También si el patrón es nuevo o cambió (la comprobación guardada se hizo con otro).
const offPattern = (r) =>
  (tagPatternByRepo.get(r) ?? null) !== (cache[r]?.tagPattern ?? null) ||
  (tagPatternByRepo.has(r) && cache[r]?.release && !new RegExp(tagPatternByRepo.get(r)).test(cache[r].release.tag))
const todo = OFFLINE ? [] : ghRepos.filter((r) => FORCE || !cache[r] || offPattern(r) || Date.now() - Date.parse(cache[r].checkedAt) > MAX_AGE_MS)
console.log(`${projects.size} proyectos · ${ghRepos.length} en GitHub · ${todo.length} por comprobar`)

let done = 0, failed = 0
async function worker() {
  while (todo.length) {
    const repo = todo.shift()
    try {
      cache[repo] = { ...(await checkRepo(repo)), tagPattern: tagPatternByRepo.get(repo) ?? null, checkedAt: new Date().toISOString() }
    } catch (err) {
      failed++
      console.warn(`  ${repo}: ${err.message} (se mantiene la comprobación anterior)`)
    }
    if (++done % 50 === 0) {
      console.log(`  ${done} comprobados…`)
      await writeFile(cachePath, JSON.stringify(cache))
    }
  }
}
await mkdir(join(ROOT, '.cache'), { recursive: true })
await Promise.all(Array.from({ length: CONCURRENCY }, worker))
await writeFile(cachePath, JSON.stringify(cache))

// ---------- 3. Ejecutable Windows ----------
const NOT_WINDOWS = /(linux|mac|osx|darwin|apple|android|ios|switch|nro|appimage|flatpak|steamdeck|decky|symbols|pdb|debug|source|src|\.txt$|\.md$|\.sha256$|\.sig$|\.asc$|\.json$|\.deb$|\.rpm$|\.dmg$|\.apk$|\.tar\.|\.ipa$)/i
const WINDOWS = /(win|windows|msvc|mingw|\.exe$|\.msi$)/i

function pickWindowsAsset(p, assets) {
  if (!assets?.length) return null
  if (p.windowsAssetPattern) {
    const re = new RegExp(p.windowsAssetPattern)
    return assets.find((a) => re.test(a.name)) ?? null
  }
  const candidates = assets.filter((a) => WINDOWS.test(a.name) && !NOT_WINDOWS.test(a.name.replace(/windows/i, '')))
  // Preferir x64 y luego .zip/.exe/.msi/.7z
  const score = (a) => (/(x64|x86_64|win64|amd64)/i.test(a.name) ? 2 : 0) + (/\.(zip|exe|msi|7z)$/i.test(a.name) ? 1 : 0)
  return candidates.sort((a, b) => score(b) - score(a))[0] ?? null
}

// ---------- 4. Escribir ----------
const out = []
for (const p of projects.values()) {
  const c = p.repo ? cache[p.repo] : null
  const release = c?.release ?? null
  const windowsAsset = pickWindowsAsset(p, release?.assets)
  const linuxAsset = pickLinuxAsset(p, release?.assets)
  // «sin_enlace»: Recompendium no enlaza el repositorio (Switch 2 que aún no cumple su regla):
  // se muestra en «En desarrollo», no en la biblioteca instalable.
  const installable = Boolean(windowsAsset) && !p.takedown && !p.noLink
  // Si la release tiene archivos genéricos (.zip/.7z sin sistema en el nombre) no se puede
  // saber si son para Windows: queda «por verificar» hasta revisarlo a mano en manual.json.
  const ambiguous = !windowsAsset && (release?.assets ?? []).some((a) => /\.(zip|7z|rar|exe)$/i.test(a.name) && !NOT_WINDOWS.test(a.name))
  out.push({
    slug: p.slug,
    sourceId: p.sourceId ?? null,
    game: p.game,
    gameTitle: games.get(p.game).title,
    cover: games.get(p.game).cover ?? null,
    games: p.games,
    platform: p.platform,
    name: p.name,
    developers: p.developers ?? null,
    kind: p.kind,
    devStatus: p.devStatus,
    abandoned: p.abandoned,
    takedown: p.takedown,
    // Marcas del catálogo de Recompendium: «retirado» (aviso legal, ya va en `takedown`) y
    // «sin_enlace» (Recompendium no enlaza el repositorio).
    withdrawn: p.withdrawn ?? false,
    noLink: p.noLink ?? false,
    // Id estable, fecha de la última edición, sistemas que instala Unricopie y ficha en la web.
    recompendium: p.recompendium ?? null,
    // Patrones de manual.json: la app los usa al buscar versiones nuevas en vivo.
    ...(p.windowsAssetPattern ? { windowsAssetPattern: p.windowsAssetPattern } : {}),
    ...(p.releaseTagPattern ? { releaseTagPattern: p.releaseTagPattern } : {}),
    forkOf: p.forkOf ?? null,
    toolchain: p.toolchain ?? null,
    repo: p.repo ? { host: 'github', owner: p.repo.split('/')[0], name: p.repo.split('/')[1] } : repoFromUrl(p.repoUrl),
    repoUrl: p.repo ? `https://github.com/${p.repo}` : p.repoUrl,
    repoMovedFrom: p.repoMovedFrom ?? null,
    homepage: p.homepage ?? null,
    funding: fundingOf(p.repo),
    repoExists: c ? c.repoExists : null,
    release,
    windowsAsset,
    linuxAsset: linuxAsset ? { name: linuxAsset.name, url: linuxAsset.url, size: linuxAsset.size ?? null, sizeApprox: linuxAsset.sizeApprox ?? false, sha256: linuxAsset.sha256 ?? null } : null,
    // macOS builds for Apple Silicon and for Intel Macs (a Mac cannot open the Windows one).
    ...macosAssets(p, release?.assets),
    hasWindowsExecutable: !c || ambiguous ? null : Boolean(windowsAsset),
    listing: installable ? 'library' : 'in_development',
    summary: p.summary ?? null,
    summaryEn: p.summaryEn ?? null,
    requirementsText: p.requirementsText ?? null,
    requirementsTextEn: p.requirementsTextEn ?? null,
    requirements: p.requirements ?? null,
    tags: p.tags ?? [],
    adapter: p.adapter ?? null,
    stars: p.stars ?? null,
    createdAt: p.createdAt ?? null,
    pushedAt: p.pushedAt ?? null,
    license: p.license ?? null,
    source: p.source,
    checkedAt: c?.checkedAt ?? null,
  })
}
out.sort((a, b) => a.slug.localeCompare(b.slug))

const modsOut = mods.map((m) => {
  const c = m.repo ? cache[m.repo] : null
  const release = c?.release ?? null
  const windowsAsset = pickWindowsAsset({}, release?.assets)
  const g = games.get(m.games[0])
  return {
    slug: m.slug,
    sourceId: m.sourceId,
    name: m.name,
    kind: m.kind,
    platform: platformSlugs.has(m.platform) ? m.platform : 'other',
    game: m.games[0] ?? null,
    gameTitle: g?.title ?? null,
    gameLabel: m.gameLabel ?? null,
    gameLabelEn: m.gameLabelEn ?? null,
    cover: g?.cover ?? null,
    games: m.games,
    baseSource: m.base ?? null,
    baseProject: m.baseProject,
    baseName: m.baseName,
    developers: m.developers ?? null,
    devStatus: m.devStatus,
    abandoned: m.abandoned,
    takedown: m.takedown,
    noLink: m.noLink ?? false,
    forkOf: m.forkOf ?? null,
    repoUrl: m.repo ? `https://github.com/${m.repo}` : m.repoUrl ?? null,
    homepage: m.homepage ?? null,
    funding: fundingOf(m.repo),
    links: m.links ?? [],
    repoExists: c ? c.repoExists : null,
    release,
    windowsAsset,
    summary: m.summary ?? null,
    summaryEn: m.summaryEn ?? null,
    requirementsText: m.requirementsText ?? null,
    requirementsTextEn: m.requirementsTextEn ?? null,
    tags: m.tags ?? [],
    stars: m.stars ?? null,
    pushedAt: m.pushedAt ?? null,
    license: m.license ?? null,
    recompendium: m.recompendium ?? null,
    source: 'recompendium',
    checkedAt: c?.checkedAt ?? null,
  }
}).sort((a, b) => a.name.localeCompare(b.name))

const usedGames = new Set([...out.flatMap((p) => p.games), ...modsOut.flatMap((m) => m.games)])
const catalog = {
  $comment: 'Generado por scripts/build-catalog.mjs. No editar a mano. Datos de Recompendium (recompendium.com/datos/catalogo.json y github.com/Nio03/unricopie) bajo CC BY-SA 4.0.',
  // Catalog format. Bump it only for changes older apps cannot read (they then ignore the
  // catalog published on GitHub until they are updated). Keep in sync with remote::SCHEMA.
  schema: 1,
  generatedAt: new Date().toISOString(),
  sources: [
    { name: 'NATIVE HUB (curado a mano)', url: null, license: null },
    recomp.source && { name: recomp.source.name, url: recomp.source.url, catalog: recomp.source.catalog ?? null, catalogGenerated: recomp.source.catalogGenerated ?? null, data: recomp.source.data, license: recomp.source.license, commit: recomp.source.commit },
    Object.keys(igdbCovers).length && { name: 'IGDB (portadas)', url: 'https://www.igdb.com', license: null },
  ].filter(Boolean),
  families: manual.families,
  platforms,
  games: [...games.values()].filter((g) => usedGames.has(g.slug)).sort((a, b) => a.title.localeCompare(b.title)),
  projects: out,
  // Mods, editores y gestores de mods de Recompendium. Las apps anteriores lo ignoran.
  mods: modsOut,
}
await writeFile(join(ROOT, 'catalog/catalog.json'), JSON.stringify(catalog) + '\n')

const lib = out.filter((p) => p.listing === 'library').length
const unchecked = out.filter((p) => p.checkedAt == null).length
console.log(`catalog/catalog.json · ${catalog.games.length} juegos · ${out.length} proyectos · ${lib} con ejecutable Windows · ${unchecked} sin comprobar · ${modsOut.length} mods · ${failed} errores`)

/** owner/name of a GitLab or Codeberg repository (GitLab owners can include subgroups). */
function repoFromUrl(url) {
  const u = new URL(url)
  const parts = u.pathname.replace(/^\/+|\/+$/g, '').replace(/\.git$/, '').split('/')
  const host = { 'gitlab.com': 'gitlab', 'codeberg.org': 'codeberg' }[u.hostname] ?? u.hostname
  return { host, owner: parts.slice(0, -1).join('/') || null, name: parts.at(-1) || null }
}
