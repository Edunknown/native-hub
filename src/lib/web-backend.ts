// Backend de desarrollo para el navegador: mismas consultas que crates/core/src/query.rs,
// sobre catalog/catalog.json. Solo se carga fuera de Tauri (npm run dev).

import catalogJson from '../../catalog/catalog.json'
import type { DiscoverFilter, Game, Mod, Platform, Project } from './types'
import { discoverProjects, fold } from './discover'
import { tr } from './i18n'

interface CatalogFile {
  generatedAt: string
  sources: unknown
  families: string[]
  platforms: Omit<Platform, 'projectCount' | 'installableCount'>[]
  games: Game[]
  projects: Project[]
  mods?: Mod[]
}

const cat = catalogJson as unknown as CatalogFile
const FEATURED = 'the-legend-of-zelda-majoras-mask'

const gameMap = new Map(cat.games.map((g) => [g.slug, g]))
const platMap = new Map(cat.platforms.map((p) => [p.slug, p]))
const byLibThenStars = (a: Project, b: Project) =>
  Number(b.listing === 'library') - Number(a.listing === 'library') ||
  Number(a.takedown) - Number(b.takedown) ||
  (b.stars ?? 0) - (a.stars ?? 0) ||
  a.name.localeCompare(b.name)

function game(slug: string) {
  const g = gameMap.get(slug)
  if (!g) throw new Error(`no encontrado: juego ${slug}`)
  return { game: g, projects: cat.projects.filter((p) => p.games.includes(slug)).sort(byLibThenStars) }
}

const handlers: Record<string, (a: Record<string, unknown>) => unknown> = {
  catalog_summary: () => ({
    generatedAt: cat.generatedAt,
    sources: cat.sources,
    projectCount: cat.projects.length,
    installableCount: cat.projects.filter((p) => p.listing === 'library').length,
    gameCount: cat.games.length,
    families: cat.families,
    schemaVersion: null,
  }),
  catalog_platforms: () =>
    cat.platforms.map((p) => {
      const ps = cat.projects.filter((x) => x.platform === p.slug)
      return { ...p, projectCount: ps.length, installableCount: ps.filter((x) => x.listing === 'library').length }
    }),
  catalog_platform_projects: ({ platform }) => cat.projects.filter((p) => p.platform === platform).sort(byLibThenStars),
  catalog_game: ({ slug }) => game(slug as string),
  catalog_search: ({ q, limit }) => {
    const terms = fold(String(q)).split(' ').filter(Boolean)
    if (!terms.length) return []
    return cat.projects
      .filter((p) => {
        const pl = platMap.get(p.platform)
        const hay = fold(`${p.gameTitle} ${p.name} ${p.developers ?? ''} ${p.repo.name ?? ''} ${pl?.name ?? ''} ${pl?.short ?? ''}`)
        return terms.every((t) => hay.includes(t))
      })
      .sort((a, b) => Number(b.listing === 'library') - Number(a.listing === 'library') || (b.stars ?? 0) - (a.stars ?? 0))
      .slice(0, Number(limit ?? 100))
  },
  catalog_discover: ({ filter }) => discoverProjects(cat.projects, platMap, (filter ?? {}) as DiscoverFilter),
  catalog_home: () => {
    const updated = cat.projects
      .filter((p) => p.listing === 'library' && p.release?.publishedAt)
      .sort((a, b) => b.release!.publishedAt!.localeCompare(a.release!.publishedAt!))
      .slice(0, 6)
    const newest = cat.projects
      .filter((p) => p.createdAt && !p.takedown)
      .sort((a, b) => b.createdAt!.localeCompare(a.createdAt!))
      .slice(0, 6)
    return { featured: gameMap.has(FEATURED) ? game(FEATURED) : null, updated, newest }
  },
}

let demoDecks: { id: string; name: string; host: string | null; linkedAt: string | null }[] = []
let demoReceiver = { enabled: false, running: false, error: null as string | null, name: 'Steam Deck (steamdeck)', addresses: ['192.168.1.40'], pairing: null as { code: string; secondsLeft: number } | null, linked: [] as { id: string; name: string; host: string | null; linkedAt: string | null }[] }
/** `npm run dev` with ?demo in the URL: a few installed games, to preview the library. */
function demoInstallations() {
  if (typeof location === 'undefined' || !new URLSearchParams(location.search).has('demo')) return []
  const pick = ['zelda64recomp', 'recompia', 'smo', 'starfox', 'astro', 'tomodachi', 'diablo', 'digimon']
  const want = ['the-legend-of-zelda-majoras-mask', 'pokemon-pokopia', 'super-mario-odyssey', 'star-fox-2026', 'astro-bot', 'tomodachi-life-living-the-dream', 'diablo', 'digimon-world']
  const day = 86400000
  return want.flatMap((g, i) => {
    const p = cat.projects.filter((x) => x.game === g).sort(byLibThenStars)[0]
    if (!p) return []
    return [{
      id: i + 1, project: p.slug, releaseTag: i < 2 ? 'v1.0.0' : (p.release?.tag ?? null), latestTag: p.release?.tag ?? null,
      updateAvailable: i < 2, versionUnknown: false, installDir: `C:\\Games\\${p.slug}`, executablePath: `C:\\Games\\${p.slug}\\${pick[i]}.exe`,
      state: i === 7 ? 'downloaded' : 'ready', installedAt: new Date(Date.now() - 20 * day).toISOString(),
      lastPlayedAt: i === 5 ? null : new Date(Date.now() - [0, 1, 0, 1, 3, 0, 14, 2][i] * day).toISOString(),
      config: i === 7 ? { pending: 'choose_exe', candidates: ['C:\\Games\\x\\game.exe', 'C:\\Games\\x\\setup.exe'] } : {},
      projectData: p,
    }]
  })
}

// Mods with the same live fields as crates/core/src/mods.rs (the base counts as installed
// when the ?demo library has it).
function modView(m: Mod): Mod {
  const base = m.baseProject ? cat.projects.find((p) => p.slug === m.baseProject) : undefined
  const g = m.game ? gameMap.get(m.game) : undefined
  return {
    ...m,
    cover: g?.cover ?? m.cover ?? null,
    baseProject: base ? base.slug : null,
    baseName: base?.name ?? m.baseName,
    baseGame: base?.game ?? null,
    baseInstalled: Boolean(base && demoInstallations().some((i) => i.project === base.slug)),
  }
}
const allMods = () => (cat.mods ?? []).map(modView)

const desktopOnly = () => { throw new Error(tr('Disponible solo en la app de escritorio (npm run tauri dev).', 'Only available in the desktop app (npm run tauri dev).')) }
Object.assign(handlers, {
  catalog_games_lookup: ({ q }: Record<string, unknown>) => {
    const t = fold(String(q))
    return cat.games.filter((g) => fold(g.title).includes(t)).slice(0, 20).map(({ slug, title, platform }) => ({ slug, title, platform }))
  },
  mods_list: ({ q }: Record<string, unknown>) => {
    const terms = fold(String(q ?? '')).split(' ').filter(Boolean)
    return allMods().filter((m) => terms.every((t) => fold(`${m.name} ${m.gameTitle ?? ''} ${m.gameLabel ?? ''} ${m.developers ?? ''} ${m.baseName ?? ''}`).includes(t)))
  },
  mod_get: ({ slug }: Record<string, unknown>) => {
    const m = allMods().find((x) => x.slug === slug)
    if (!m) throw new Error(`no encontrado: mod ${String(slug)}`)
    return m
  },
  mods_for_game: ({ game }: Record<string, unknown>) => allMods().filter((m) => m.games.includes(String(game))),
  mods_count_by_game: () => {
    const out: Record<string, number> = {}
    for (const m of cat.mods ?? []) for (const g of m.games) out[g] = (out[g] ?? 0) + 1
    return out
  },
  mod_releases: desktopOnly, mod_download: desktopOnly,
  releases_status: () => ({ projectsWithRepo: 0, checkedLast24h: 0, neverChecked: 0, lastLiveCheck: null, rateLimit: null, unseenEvents: 0, busy: false, tokenConfigured: false, unsupported: true }),
  update_events: () => [],
  mark_events_seen: () => 0,
  candidates: () => ({ items: [], counts: { new: 0, approved: 0, rejected: 0 } }),
  refresh_project: desktopOnly, refresh_stale: desktopOnly, cancel_job: desktopOnly, scan_repositories: desktopOnly,
  downloads_list: () => [],
  installations_list: () => demoInstallations(),
  installation_import_preview: desktopOnly, installation_import_target: desktopOnly, installation_import: desktopOnly, installation_rescan: desktopOnly,
  update_plan: desktopOnly, update_apply: desktopOnly, update_rollback: desktopOnly, update_discard: desktopOnly,
  install_root_get: () => ({ path: tr('Documentos', 'Documents') + '\\NATIVE HUB', default: true }),
  set_language: () => null,
  // The browser keeps the welcome guide state in localStorage (the desktop app uses SQLite).
  onboarding_done: () => { try { return localStorage.getItem('nh-onboarding') === '1' } catch { return true } },
  onboarding_set: ({ done }: Record<string, unknown>) => { try { if (done) localStorage.setItem('nh-onboarding', '1'); else localStorage.removeItem('nh-onboarding') } catch { /* no storage */ } return null },
  is_portable: () => false,
  proton_status: () => ({ supported: false, protons: [], recommended: null, selected: null, umu: null, wine: null, steamFound: false, runner: null, prefixes: null }),
  proton_set: desktopOnly, installation_set_proton: desktopOnly, installation_open_prefix: desktopOnly,
  steam_status: () => ({ supported: false, steamFound: false, users: 0, running: false, gameMode: false, appImage: false }),
  steam_add: desktopOnly,
  // «Send to Steam Deck» in the browser preview: a simulated Deck, nothing is sent.
  deck_discover: async () => { await new Promise((r) => setTimeout(r, 600)); return [{ id: 'demo', name: 'Steam Deck (steamdeck)', host: '192.168.1.40', port: 47631 }] },
  deck_pair: async ({ host, code }: Record<string, unknown>) => {
    await new Promise((r) => setTimeout(r, 500))
    if (String(code).replace(/\D/g, '') !== '482913') throw new Error(tr('el código no es correcto o ha caducado', 'the code is wrong or has expired'))
    demoDecks = [{ id: 'demo', name: 'Steam Deck (steamdeck)', host: String(host), linkedAt: new Date().toISOString() }]
    return demoDecks[0]
  },
  decks_list: () => demoDecks,
  deck_forget: () => { demoDecks = []; return demoDecks },
  deck_send_plan: desktopOnly, deck_send: desktopOnly,
  saves_info: () => ({ project: '', path: null, source: null, hasSaves: false, modified: null, error: null, lastSync: null, conflict: null, backups: '' }),
  saves_settings: () => ({ enabled: true, last: null, conflicts: {} }),
  saves_set_enabled: ({ enabled }: Record<string, unknown>) => ({ enabled: !!enabled, last: null, conflicts: {} }),
  saves_sync_now: desktopOnly, installation_set_saves_path: desktopOnly, saves_open_folder: desktopOnly,
  receiver_status: () => demoReceiver,
  receiver_set: ({ enabled }: Record<string, unknown>) => { demoReceiver = { ...demoReceiver, enabled: !!enabled, running: !!enabled }; return demoReceiver },
  receiver_pair_start: () => { demoReceiver = { ...demoReceiver, enabled: true, running: true, pairing: { code: '482913', secondsLeft: 600 } }; return demoReceiver },
  receiver_pair_stop: () => { demoReceiver = { ...demoReceiver, pairing: null }; return demoReceiver },
  receiver_forget: () => { demoReceiver = { ...demoReceiver, linked: [] }; return demoReceiver },
  // ?deck previews the Steam Deck screens.
  platform_info: () => { const deck = new URLSearchParams(location.search).has('deck'); return { os: deck || /linux/i.test(navigator.userAgent) ? 'linux' : 'windows', steamDeck: deck, gameMode: false } },
  install_plan: desktopOnly, install_project: desktopOnly, install_root_set: desktopOnly, installation_set_exe: desktopOnly, installation_launch: desktopOnly, games_running: () => [], discord_get: desktopOnly, discord_set: desktopOnly,
  installation_open_folder: desktopOnly, installation_run_installer: desktopOnly, installation_installer_is_game: desktopOnly, installation_uninstall: desktopOnly, user_file_check: desktopOnly, user_files_list: () => [],
  download_start: desktopOnly, project_releases: desktopOnly, download_asset: desktopOnly, download_pause: desktopOnly, download_resume: desktopOnly, download_cancel: desktopOnly, download_remove: desktopOnly, download_reveal: desktopOnly,
  approve_candidate: desktopOnly, sync_recompendium: desktopOnly, approve_suggested: desktopOnly, approve_all_suggested: desktopOnly, automation_get: desktopOnly, automation_set: desktopOnly, log_report: desktopOnly, log_open_folder: desktopOnly, log_client_error: desktopOnly, catalog_remote_check: desktopOnly, reject_candidate: desktopOnly, repo_preview: desktopOnly, repo_add: desktopOnly, repo_remove: desktopOnly, set_github_token: desktopOnly, clear_github_token: desktopOnly,
})

export async function handle(cmd: string, args: Record<string, unknown>) {
  const h = handlers[cmd]
  if (!h) throw new Error(`comando desconocido: ${cmd}`)
  return h(args)
}
