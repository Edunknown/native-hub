// Capa de acceso a datos de la interfaz.
// En la app de escritorio llama a los comandos Rust (SQLite). En el navegador (npm run dev)
// usa web-backend.ts, que hace las mismas consultas de catálogo sobre catalog/catalog.json;
// las funciones en vivo (releases, escáner, token) solo existen en la app.

import type { DiscordPresence,
  Approval, Automation, CandidateList, DownloadItem, DownloadProgress, ImportCandidate, ImportMode, ImportPreview, InstallPlan, RescanResult, Installation, UserFileCheck, ProjectReleases, UpdatePlan, DiscoverFilter, DiscoverResult, GameDetail, Home, JobFinished, JobProgress,
  Mod, ModReleases, Platform, Project, RefreshResult, RepoPreview, ReleasesStatus, Summary, UpdateEvent,
} from './types'

import { errorText } from './errors'

export const isTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window

// TAURI_ENV_PLATFORM solo existe al compilar con la CLI de Tauri: así el backend web
// (que incluye el catálogo entero en JavaScript) no entra en el ejecutable.
const loadWebBackend = import.meta.env.TAURI_ENV_PLATFORM ? null : () => import('./web-backend')

// Commands whose failures are expected or already logged by the backend.
const QUIET = new Set(['log_client_error', 'log_report', 'set_language'])

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (isTauri || !loadWebBackend) {
    const { invoke } = await import('@tauri-apps/api/core')
    try {
      return await invoke<T>(cmd, args)
    } catch (e) {
      // Every failure the user may see also goes to the log file.
      if (!QUIET.has(cmd)) invoke('log_client_error', { command: cmd, error: errorText(e) }).catch(() => {})
      throw e
    }
  }
  const web = await loadWebBackend()
  return web.handle(cmd, args ?? {}) as Promise<T>
}

export const api = {
  setLanguage: (lang: string) => call<void>('set_language', { lang }),
  summary: () => call<Summary>('catalog_summary'),
  platforms: () => call<Platform[]>('catalog_platforms'),
  platformProjects: (platform: string) => call<Project[]>('catalog_platform_projects', { platform }),
  game: (slug: string) => call<GameDetail>('catalog_game', { slug }),
  search: (q: string, limit = 100) => call<Project[]>('catalog_search', { q, limit }),
  discover: (filter: DiscoverFilter) => call<DiscoverResult>('catalog_discover', { filter }),
  home: () => call<Home>('catalog_home'),
  mods: (q?: string) => call<Mod[]>('mods_list', { q: q ?? null }),
  mod: (slug: string) => call<Mod>('mod_get', { slug }),
  modsForGame: (game: string) => call<Mod[]>('mods_for_game', { game }),
  modsCountByGame: () => call<Record<string, number>>('mods_count_by_game'),
  modReleases: (slug: string) => call<ModReleases>('mod_releases', { slug }),
  modDownload: (slug: string, url: string) => call<number>('mod_download', { slug, url }),
  gamesLookup: (q: string) => call<{ slug: string; title: string; platform: string }[]>('catalog_games_lookup', { q }),

  coversCacheSize: () => call<number>('covers_cache_size'),
  coversClearCache: () => call<void>('covers_clear_cache'),
  setGameCover: (slug: string, path: string) => call<GameDetail>('game_cover_set', { slug, path }),
  resetGameCover: (slug: string) => call<GameDetail>('game_cover_reset', { slug }),

  releasesStatus: () => call<ReleasesStatus>('releases_status'),
  refreshProject: (slug: string) => call<RefreshResult>('refresh_project', { slug }),
  refreshStale: (maxAgeHours = 24, limit = 200) => call<boolean>('refresh_stale', { maxAgeHours, limit }),
  cancelJob: () => call<void>('cancel_job'),
  updateEvents: (limit = 100) => call<UpdateEvent[]>('update_events', { limit }),
  markEventsSeen: () => call<number>('mark_events_seen'),

  scan: () => call<boolean>('scan_repositories'),
  candidates: (status: 'new' | 'approved' | 'rejected' = 'new', source?: string) => call<CandidateList>('candidates', { status, source }),
  syncRecompendium: () => call<boolean>('sync_recompendium'),
  approveSuggested: (id: number) => call<string>('approve_suggested', { id }),
  approveAllSuggested: (source: string) => call<number>('approve_all_suggested', { source }),
  automation: () => call<Automation>('automation_get'),
  setAutomation: (releases: string, discover: string, catalog: string) => call<Automation>('automation_set', { releases, discover, catalog }),
  catalogRemoteCheck: () => call<boolean>('catalog_remote_check'),
  approve: (approval: Approval) => call<string>('approve_candidate', { approval }),
  reject: (id: number) => call<void>('reject_candidate', { id }),
  repoPreview: (input: string) => call<RepoPreview>('repo_preview', { input }),
  repoAdd: (request: { input: string; assetUrl: string; gameTitle: string; platform: string }) => call<{ slug: string; game: string; downloadId: number }>('repo_add', { request }),
  repoRemove: (slug: string) => call<void>('repo_remove', { slug }),

  downloadStart: (slug: string) => call<number>('download_start', { slug }),
  projectReleases: (slug: string) => call<ProjectReleases>('project_releases', { slug }),
  downloadAsset: (slug: string, url: string) => call<number>('download_asset', { slug, url }),
  downloads: () => call<DownloadItem[]>('downloads_list'),
  downloadPause: (id: number) => call<void>('download_pause', { id }),
  downloadResume: (id: number) => call<void>('download_resume', { id }),
  downloadCancel: (id: number) => call<void>('download_cancel', { id }),
  downloadRemove: (id: number, deleteFile: boolean) => call<void>('download_remove', { id, deleteFile }),
  downloadReveal: (id: number) => call<void>('download_reveal', { id }),

  installRoot: () => call<{ path: string; default: boolean }>('install_root_get'),
  setInstallRoot: (path: string | null) => call<{ path: string; default: boolean }>('install_root_set', { path }),
  installPlan: (slug: string) => call<InstallPlan>('install_plan', { slug }),
  install: (slug: string) => call<Installation>('install_project', { slug }),
  installations: () => call<Installation[]>('installations_list'),
  setExecutable: (id: number, path: string) => call<Installation>('installation_set_exe', { id, path }),
  launch: (id: number) => call<void>('installation_launch', { id }),
  gamesRunning: () => call<number[]>('games_running'),
  discord: () => call<DiscordPresence>('discord_get'),
  setDiscord: (enabled: boolean, appId: string | null) => call<DiscordPresence>('discord_set', { enabled, appId }),
  openInstallFolder: (id: number) => call<void>('installation_open_folder', { id }),
  runInstaller: (id: number) => call<void>('installation_run_installer', { id }),
  installerIsGame: (id: number) => call<Installation>('installation_installer_is_game', { id }),
  uninstall: (id: number, deleteFiles: boolean) => call<void>('installation_uninstall', { id, deleteFiles }),
  importPreview: (path: string) => call<ImportPreview>('installation_import_preview', { path }),
  importTarget: (slug: string) => call<ImportCandidate>('installation_import_target', { slug }),
  rescan: () => call<RescanResult>('installation_rescan'),
  importFolder: (request: { source: string; project: string; mode: ImportMode; executable: string | null }) => call<Installation & { leftover: string | null }>('installation_import', { request }),
  checkUserFile: (slug: string, key: string, path: string, installation?: number) => call<UserFileCheck>('user_file_check', { slug, key, path, installation }),

  updatePlan: (id: number) => call<UpdatePlan>('update_plan', { id }),
  updateApply: (id: number) => call<{ fromTag: string; toTag: string; replaced: number; added: number; preserved: number }>('update_apply', { id }),
  updateRollback: (id: number) => call<Installation>('update_rollback', { id }),
  updateDiscard: (id: number) => call<void>('update_discard', { id }),

  onboardingDone: () => call<boolean>('onboarding_done'),
  setOnboarding: (done: boolean) => call<void>('onboarding_set', { done }),
  whatsNewState: () => call<{ current: string; lastSeen: string | null; fresh: boolean }>('whats_new_state'),
  whatsNewSeen: (version: string) => call<void>('whats_new_seen', { version }),
  isPortable: () => call<boolean>('is_portable'),
  protonStatus: () => call<import('./types').ProtonStatus>('proton_status'),
  protonSet: (choice: string | null) => call<import('./types').ProtonStatus>('proton_set', { choice }),
  setInstallationProton: (id: number, choice: string | null) => call<Installation>('installation_set_proton', { id, choice }),
  openPrefix: (id: number) => call<void>('installation_open_prefix', { id }),
  steamStatus: () => call<{ supported: boolean; steamFound: boolean; users: number; running: boolean; gameMode: boolean; appImage: boolean }>('steam_status'),
  steamAdd: (installation: number | null, restart: boolean) => call<{ id: number; name: string; users: number; restarted: boolean; appImage: boolean }>('steam_add', { installation, restart }),
  deckDiscover: () => call<import('./types').DeckFound[]>('deck_discover'),
  deckPair: (host: string, code: string) => call<{ id: string; name: string; host: string }>('deck_pair', { host, code }),
  decksList: () => call<import('./types').LinkedDevice[]>('decks_list'),
  deckForget: (id: string) => call<import('./types').LinkedDevice[]>('deck_forget', { id }),
  deckSendPlan: (installation: number) => call<{ files: number; bytes: number; assetOs: string; executable: string }>('deck_send_plan', { installation }),
  deckSend: (installation: number, deck: string) => call<{ deck: string; result: { installation: number; steam: string } | null }>('deck_send', { installation, deck }),
  receiverStatus: () => call<import('./types').ReceiverStatus>('receiver_status'),
  receiverSet: (enabled: boolean) => call<import('./types').ReceiverStatus>('receiver_set', { enabled }),
  receiverPairStart: () => call<import('./types').ReceiverStatus>('receiver_pair_start'),
  receiverPairStop: () => call<import('./types').ReceiverStatus>('receiver_pair_stop'),
  receiverForget: (id: string) => call<import('./types').ReceiverStatus>('receiver_forget', { id }),
  savesInfo: (installation: number) => call<import('./types').SavesInfo>('saves_info', { installation }),
  savesSettings: () => call<import('./types').SavesSettings>('saves_settings'),
  savesSetEnabled: (enabled: boolean) => call<import('./types').SavesSettings>('saves_set_enabled', { enabled }),
  savesSyncNow: (project: string | null, keep: 'pc' | 'deck' | null) => call<import('./types').SavesReport>('saves_sync_now', { project, keep }),
  setSavesPath: (id: number, path: string | null) => call<import('./types').SavesInfo>('installation_set_saves_path', { id, path }),
  openSavesFolder: (installation: number, backups: boolean) => call<void>('saves_open_folder', { installation, backups }),
  platformInfo: () => call<import('./platform').PlatformInfo>('platform_info'),

  logReport: (error?: string) => call<string>('log_report', { error }),
  openLogFolder: () => call<void>('log_open_folder'),

  setGithubToken: (value: string) => call<{ ok: boolean }>('set_github_token', { value }),
  clearGithubToken: () => call<void>('clear_github_token'),
}

/** Escucha el progreso y el final de los trabajos en segundo plano. Devuelve la función para dejar de escuchar. */
export async function onJobs(progress: (p: JobProgress) => void, finished: (f: JobFinished) => void): Promise<() => void> {
  if (!isTauri) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  const a = await listen<JobProgress>('job-progress', (e) => progress(e.payload))
  const b = await listen<JobFinished>('job-finished', (e) => finished(e.payload))
  return () => { a(); b() }
}

/** Fires with the installations whose game is running, each time that list changes. */
export async function onGamesRunning(fn: (ids: number[]) => void): Promise<() => void> {
  if (!isTauri) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  return listen<number[]>('games-running', (e) => fn(e.payload))
}

/** Fires when a newer catalog downloaded from GitHub has been imported. */
export async function onCatalogUpdated(fn: () => void): Promise<() => void> {
  if (!isTauri) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  return listen('catalog-updated', () => fn())
}

/** Escucha el progreso de las descargas. */
export async function onDownloads(progress: (p: DownloadProgress) => void, finished: (f: { id: number; state: string }) => void): Promise<() => void> {
  if (!isTauri) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  const a = await listen<DownloadProgress>('download-progress', (e) => progress(e.payload))
  const b = await listen<{ id: number; state: string }>('download-finished', (e) => finished(e.payload))
  return () => { a(); b() }
}

/** A downloaded ZIP is being installed on its own, or has finished installing. */
export interface AutoInstall { slug: string; phase: 'started' | 'done' | 'failed'; archive?: boolean; state?: string; zipRemoved?: boolean; error?: string }
/** The .exe failed to download and the ZIP of the same release was queued instead. */
export interface DownloadFallback { slug: string; from: number; to: number; name: string }

export async function onAutoInstall(fn: (e: AutoInstall) => void): Promise<() => void> {
  if (!isTauri) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  return listen<AutoInstall>('auto-install', (e) => fn(e.payload))
}

export async function onDownloadFallback(fn: (e: DownloadFallback) => void): Promise<() => void> {
  if (!isTauri) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  return listen<DownloadFallback>('download-fallback', (e) => fn(e.payload))
}

/** What the Steam Deck is receiving (Deck side), or a PC that was just linked. */
export interface DeckReceive { phase: 'started' | 'progress' | 'done' | 'error' | 'linked'; title?: string; from?: string; name?: string; done: number; total: number; installation?: number; steam?: string; error?: string }

export async function onDeckEvents(fn: (e: DeckReceive) => void): Promise<() => void> {
  if (!isTauri) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  const a = await listen<DeckReceive>('deck-receive', (e) => fn(e.payload))
  const b = await listen<{ name: string }>('deck-linked', (e) => fn({ phase: 'linked', name: e.payload.name, done: 0, total: 0 }))
  return () => { a(); b() }
}

/** Progress of a game being sent to the Steam Deck (PC side). */
export async function onDeckSend(installation: number, fn: (done: number, total: number) => void): Promise<() => void> {
  if (!isTauri) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  return listen<{ installation: number; done: number; total: number }>('deck-send-progress', (e) => { if (e.payload.installation === installation) fn(e.payload.done, e.payload.total) })
}

/** Saves were synced with the Steam Deck (PC) or received from the PC (Deck). */
export async function onSavesSynced(fn: () => void): Promise<() => void> {
  if (!isTauri) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  const a = await listen('saves-synced', () => fn())
  const b = await listen('saves-received', () => fn())
  return () => { a(); b() }
}

/** Selector de archivos o carpetas del sistema (solo en la app de escritorio). */
export async function pickPath(opts: { directory?: boolean; title?: string; extensions?: string[]; defaultPath?: string }): Promise<string | null> {
  if (!isTauri) return null
  const { open } = await import('@tauri-apps/plugin-dialog')
  const r = await open({
    directory: opts.directory ?? false,
    multiple: false,
    title: opts.title,
    defaultPath: opts.defaultPath,
    filters: opts.extensions ? [{ name: opts.extensions.join(', '), extensions: opts.extensions }] : undefined,
  })
  return typeof r === 'string' ? r : null
}

/** Abre un enlace en el navegador del sistema (Tauri) o en una pestaña nueva (web). */
export async function openExternal(url: string) {
  if (isTauri) {
    const { openUrl } = await import('@tauri-apps/plugin-opener')
    await openUrl(url)
  } else {
    window.open(url, '_blank', 'noopener')
  }
}

/** Copies a report (versions, the error and the end of the log) to the clipboard. */
export async function copyReport(error?: string): Promise<boolean> {
  let text = error ?? ''
  if (isTauri) {
    try { text = await api.logReport(error) } catch { /* keep the bare error */ }
  }
  try {
    await navigator.clipboard.writeText(text)
    return true
  } catch {
    return false
  }
}
