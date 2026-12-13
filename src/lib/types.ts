// Tipos del dominio. Reflejan catalog/catalog.json y lo que devuelven los comandos Rust
// (crates/core/src/query.rs).

export interface Platform {
  slug: string
  name: string
  short: string | null
  family: string
  projectCount: number
  installableCount: number
}

export interface Game {
  slug: string
  title: string
  platform: string
  year: number | null
  /** image_id de la portada en IGDB, si se conoce, o el de la portada propia del usuario. */
  cover?: string | null
  /** El usuario ha puesto su propia portada a este juego. */
  customCover?: boolean
  /** image_id de las capturas del juego en IGDB, en orden. Vacío si no hay. */
  screenshots?: string[]
}

export type ProjectKind =
  | 'static_recomp' | 'decomp_port' | 'engine_reimpl' | 'source_port'
  | 'native_layer' | 'fan_remake' | 'decompilation' | 'other'
export type Listing = 'library' | 'in_development' | 'hidden'
export type DevStatus = 'complete' | 'stable' | 'playable' | 'beta' | 'experimental' | 'unknown'

export interface Asset {
  name: string
  url: string
  size: number | null
  sizeApprox?: boolean
  sha256: string | null
  /** macOS builds only: processor the build is made for, by its name. */
  arch?: 'universal' | 'arm64' | 'x86_64' | 'unknown'
}

export interface Release {
  tag: string
  url: string
  publishedAt: string | null
  prerelease: boolean | null
  assets: Asset[]
}

export interface Requirements {
  originalFiles: string | null
  extractedFiles: boolean | null
  keys: boolean | null
  manualBuild: boolean | null
}

/** A donation link from the FUNDING.yml of the repository (scripts/fetch-funding.mjs). */
export interface FundingLink {
  /** github, patreon, ko_fi… or custom. */
  kind: string
  url: string
}

/** Data of the Recompendium entry (https://recompendium.com/es/datos/). Older catalogs lack it. */
export interface RecompendiumInfo {
  /** Stable id: collection and file of the entry («recomps/zelda-majoras-mask»). */
  id?: string
  /** Last change to the entry (YYYY-MM-DD). */
  updatedAt?: string
  /** Systems Recompendium's launcher installs it on. Only when it does. */
  systems?: ('windows' | 'linux' | 'macos')[]
  /** The entry on recompendium.com, in both languages. */
  url?: { es: string; en: string }
}

export interface Project {
  slug: string
  game: string
  gameTitle: string
  /** Portada del juego principal (image_id de IGDB). */
  cover?: string | null
  games: string[]
  platform: string
  name: string
  developers: string | null
  kind: ProjectKind
  devStatus: DevStatus
  abandoned: boolean
  takedown: boolean
  forkOf: string | null
  toolchain: string | null
  repo: { host: string; owner: string | null; name: string | null }
  repoUrl: string
  repoMovedFrom: string | null
  homepage: string | null
  /** Where to support the author, if they publish it. Older catalogs do not have it. */
  funding?: FundingLink[] | null
  repoExists: boolean | null
  release: Release | null
  windowsAsset: Asset | null
  /** Native Linux x86_64 build of the latest release (Steam Deck included), if any. */
  linuxAsset?: Asset | null
  /** Native macOS build for Apple Silicon (universal, arm64, or Intel through Rosetta 2). */
  macosAsset?: Asset | null
  /** Native macOS build for Intel Macs (never an Apple Silicon-only one). */
  macosIntelAsset?: Asset | null
  hasWindowsExecutable: boolean | null
  listing: Listing
  summary: string | null
  /** English text from Recompendium (falls back to `summary`). */
  summaryEn?: string | null
  requirementsText: string | null
  requirementsTextEn?: string | null
  requirements: Requirements | null
  tags: string[]
  adapter?: { id: string; version: number; reviewedAt: string | null; firstRun?: string | null; userFiles: UserFileRule[]; tested?: AdapterTest[] } | null
  stars: number | null
  createdAt: string | null
  pushedAt: string | null
  license: string | null
  /** Recompendium marks: «retirado» (legal notice, also in `takedown`) and «sin_enlace». */
  withdrawn?: boolean
  noLink?: boolean
  recompendium?: RecompendiumInfo | null
  source: string
  checkedAt: string | null
}

export interface Source {
  name: string
  url: string | null
  data?: string
  license: string | null
  commit?: string
}

export interface Summary {
  generatedAt: string | null
  sources: Source[] | null
  projectCount: number
  installableCount: number
  gameCount: number
  families: string[]
  schemaVersion: number | null
}

export interface GameDetail {
  game: Game
  projects: Project[]
}

export interface Home {
  featured: GameDetail | null
  updated: Project[]
  newest: Project[]
}

/**
 * A test of a reviewed adapter. `install`: downloaded and installed from the official release
 * and the executable was found (automatic test). `played`: a person opened it with their own
 * game files and played. `issues`: tested, with problems described in the notes.
 */
export interface AdapterTest {
  status: 'install' | 'played' | 'issues'
  version: string
  date: string
  by: string
  /** win10 | win11 | windows-server (CI) | steam-deck */
  os?: string
  /** On the Steam Deck: the native Linux build, or the Windows build with Proton. */
  runner?: 'native' | 'proton'
  /** Proton build used, e.g. "GE-Proton10-4" (runner "proton"). */
  proton?: string
  notes?: string
  notesEn?: string
}

export type SortOrder = 'relevance' | 'title' | 'updated' | 'newest' | 'stars'

/** Filters of the catalog browser (Discover and Search). Same fields as query::DiscoverFilter. */
export interface DiscoverFilter {
  q?: string
  listing?: Listing
  kind?: ProjectKind
  /** Several kinds; any of them. */
  kinds?: ProjectKind[]
  platform?: string
  family?: string
  status?: DevStatus[]
  hideInactive?: boolean
  sort?: SortOrder
  offset?: number
  limit?: number
}

export interface DiscoverResult {
  total: number
  items: Project[]
}

export type View =
  | { name: 'home' }
  | { name: 'library' }
  | { name: 'discover'; platform?: string }
  | { name: 'review' }
  | { name: 'consoles'; platform?: string }
  | { name: 'updates' }
  | { name: 'downloads' }
  | { name: 'settings' }
  | { name: 'game'; slug: string; project?: string; /** Open with the update panel. */ update?: boolean }
  | { name: 'search'; query: string }
  | { name: 'mods'; game?: string }
  | { name: 'mod'; slug: string }

// ---------- Fase 3 ----------

export interface RateLimit {
  limit: number
  remaining: number
  reset: number
}

export interface ReleasesStatus {
  projectsWithRepo: number
  checkedLast24h: number
  neverChecked: number
  lastLiveCheck: string | null
  rateLimit: RateLimit | null
  unseenEvents: number
  busy: boolean
  tokenConfigured: boolean
  /** Solo en el navegador: las funciones en vivo necesitan la app de escritorio. */
  unsupported?: boolean
}

export type UpdateKind = 'new_version' | 'withdrawn' | 'repo_missing' | 'abandoned' | 'windows_build'

export interface UpdateEvent {
  id: number
  kind: UpdateKind
  fromTag: string | null
  toTag: string | null
  detectedAt: string
  seen: boolean
  project: Project
}

export interface Candidate {
  id: number
  repoUrl: string
  fullName: string
  description: string | null
  stars: number | null
  language: string | null
  topics: string[]
  createdAt: string | null
  pushedAt: string | null
  abandoned: boolean
  isFork: boolean
  archived: boolean
  reason: string
  releaseTag: string | null
  windowsAsset: string | null
  releaseChecked: boolean
  status: 'new' | 'approved' | 'rejected'
  detectedAt: string
  projectSlug: string | null
  projectGame: string | null
  source: 'github-search' | 'gitlab-search' | 'recompendium' | string
  suggestion: {
    game: string; gameTitle: string; platform: string; kind: ProjectKind; name: string
    developers: string | null; devStatus: DevStatus; summary: string | null; summaryEn?: string | null; takedown: boolean
    /** Catálogo JSON de Recompendium: marcado como retirado / sin enlace al repositorio. */
    withdrawn?: boolean; noLink?: boolean; coverUrl?: string | null; stars?: number | null
  } | null
}

export interface CandidateList {
  items: Candidate[]
  counts: { new: number; approved: number; rejected: number }
  bySource?: Record<string, Partial<Record<'new' | 'approved' | 'rejected', number>>>
}

export interface Approval {
  candidateId: number
  game?: string
  newGameTitle?: string
  platform: string
  kind: ProjectKind
  name?: string
}

export type JobName = 'refresh' | 'scan' | 'sync' | 'catalog'

export interface CatalogStatus {
  version: string | null
  checkedAt: string | null
  error: string | null
  url: string
}

export interface Automation {
  releases: string
  discover: string
  catalog: string
  catalogStatus: CatalogStatus | null
  lastScan: string | null
  lastSync: string | null
  lastAutoRefresh: string | null
}

export interface DiscordPresence {
  enabled: boolean
  /** An Application ID ships with the app. */
  builtIn: boolean
  /** Application ID pasted in Settings, if any. */
  appId: string | null
  /** There is an Application ID to use (built in or pasted). */
  ready: boolean
  status: { connected: boolean; playing: string | null; problem: string | null; running: number[] }
}

export interface JobProgress {
  job: JobName
  done: number
  total: number
  current: string
}

export interface JobFinished {
  job: JobName
  result: Record<string, unknown>
}

export interface RefreshResult {
  outcome: { slug: string; status: string; tag: string | null; events: UpdateKind[] }
  detail: GameDetail
}

// ---------- Fase 4 ----------

export type DownloadState = 'queued' | 'running' | 'paused' | 'done' | 'failed' | 'cancelled'

export interface DownloadItem {
  id: number
  project: string
  projectName: string | null
  gameTitle: string | null
  gameSlug: string | null
  url: string
  path: string
  done: number
  total: number | null
  state: DownloadState
  sha256Expected: string | null
  sha256Local: string | null
  /** true = coincide con el publicado; false = no coincide; null = no hay hash publicado o no ha terminado. */
  verified: boolean | null
  error: string | null
  assetName: string | null
  releaseTag: string | null
  queuedAt: string
  finishedAt: string | null
  /** Download of a mod (project is `mod:<slug>`): it is not installed, it stays in the folder. */
  modSlug?: string | null
}

export interface DownloadProgress {
  id: number
  done: number
  total: number | null
  bytesPerSec: number
}

// ---------- Fase 5 ----------

export interface UserFileRule {
  key: string
  label: string
  extensions: string[]
  magic: string[]
  when: string
  help?: string | null
  labelEn?: string | null
  helpEn?: string | null
}

export interface ProtonBuild {
  path: string
  name: string
  kind: 'valve' | 'custom'
}

/** Tools found to open Windows games on Linux (Settings › Proton). */
export interface ProtonStatus {
  supported: boolean
  protons: ProtonBuild[]
  recommended: string | null
  /** Build path, "wine", or null (recommended). */
  selected: string | null
  umu: string | null
  wine: string | null
  steamFound: boolean
  runner: { kind: 'umu' | 'proton' | 'wine'; label: string } | null
  prefixes: string | null
}

export interface InstallPlan {
  project: string
  name: string
  gameTitle: string
  assetName: string
  method: 'extract_zip' | 'extract_tar' | 'copy_exe' | 'copy_app_image' | 'installer' | 'manual' | 'received'
  /** Build being installed: native Linux, or Windows (opened with Proton on Linux). */
  assetOs?: 'linux' | 'macos' | 'windows'
  installDir: string
  dirExists: boolean
  downloaded: boolean
  releaseTag: string | null
  adapter: { id: string; version: number; reviewedAt: string | null; userFiles: UserFileRule[] } | null
  reviewed: boolean
  alreadyInstalled: number | null
  steps: { kind: string; text: string; done?: boolean }[]
}

export interface Installation {
  id: number
  project: string
  releaseTag: string | null
  latestTag: string | null
  updateAvailable: boolean
  /** Imported from another folder: the installed version is not known. */
  versionUnknown?: boolean
  installDir: string
  executablePath: string | null
  state: 'downloaded' | 'needs_files' | 'ready' | 'broken'
  installedAt: string
  lastPlayedAt: string | null
  config: {
    method?: InstallPlan['method'] | 'imported'
    assetOs?: 'linux' | 'macos' | 'windows'
    /** Proton build for this game (null: the one chosen in Settings). */
    proton?: string | null
    imported?: { from: string; mode: ImportMode; at: string; leftover?: string | null } | null
    pending?: 'choose_exe' | 'no_exe' | 'run_installer' | 'manual_extract' | null
    candidates?: string[]
    updateBackup?: { fromTag: string; toTag: string; at: string } | null
  }
  projectData: Project
}

export type ImportMode = 'move' | 'copy' | 'in_place'

/** A catalog project the imported folder may belong to. */
export interface ImportCandidate {
  slug: string
  name: string
  gameTitle: string
  platform: string
  cover?: string | null
  latestTag: string | null
  listing: string
  installed: boolean
  targetDir: string
  reasons: string[]
  score: number
}

/** What importing a folder would do (nothing is touched yet). */
export interface ImportPreview {
  source: string
  folderName: string | null
  files: number
  bytes: number
  tooMany: boolean
  links: number
  executables: string[]
  sameVolume: boolean
  programFiles: boolean
  installRoot: string
  candidates: ImportCandidate[]
  warnings: string[]
}

export interface RescanResult {
  added: { project: string; title: string; path: string; state: string }[]
  unknown: { path: string; name: string }[]
  failed: { path: string; error: string }[]
}

export interface UserFileCheck {
  ok: boolean
  size: number
  checks: { check: string; ok: boolean; text: string }[]
}

// ---------- Selector de releases ----------

export interface ReleaseAssetChoice {
  name: string
  url: string
  size: number | null
  sha256: string | null
  os: 'windows' | 'linux' | 'macos' | 'android' | 'debug' | 'metadata' | 'unknown'
  recommended: boolean
}

export interface ReleaseChoice {
  tag: string
  url: string
  publishedAt: string | null
  prerelease: boolean | null
  assets: ReleaseAssetChoice[]
}

export interface ProjectReleases {
  project: string
  repoUrl: string
  releases: ReleaseChoice[]
}

// ---------- Fase 6 ----------

export interface UpdatePlan {
  ready: boolean
  reason?: 'download' | 'method'
  method?: string
  currentTag: string | null
  newTag?: string
  assetName?: string
  installDir?: string
  added?: number
  replaced?: number
  preserved?: { path: string; why: 'adapter' | 'modified' }[]
  keptOnlyYours?: number
  sampleReplaced?: string[]
  sampleAdded?: string[]
  hasPreviousBackup?: boolean
}

/** A Steam Deck found on the local network («Send to Steam Deck»). */
export interface DeckFound { id: string; name: string; host: string; port: number }
/** A linked device (a Deck on the PC, a PC on the Deck). The key never reaches the interface. */
export interface LinkedDevice { id: string; name: string; host: string | null; linkedAt: string | null }
export interface ReceiverStatus {
  enabled: boolean
  running: boolean
  error: string | null
  name: string
  addresses: string[]
  pairing: { code: string; secondsLeft: number } | null
  linked: LinkedDevice[]
}

/** Save games of one installation (synced with the Steam Deck). */
export interface SavesInfo {
  project: string
  path: string | null
  source: 'adapter' | 'custom' | null
  hasSaves: boolean
  modified: number | null
  error: string | null
  lastSync: string | null
  conflict: { pcModified: number | null; deckModified: number | null; at: string } | null
  backups: string
}
export interface SavesReport { deck: string; at: string; games: { project: string; result: string; detail: string | null }[] }
export interface SavesSettings { enabled: boolean; last: SavesReport | null; conflicts: Record<string, unknown> }

/** Archivo de la última release de un repositorio añadido a mano. */
export interface RepoAsset {
  name: string
  url: string
  size: number | null
  sha256: string | null
  os: string
  recommended: boolean
  /** Espacio libre que conviene tener (un archivo comprimido cuenta el triple). */
  spaceNeeded: number | null
}

/** Comprobación de un repositorio de GitHub antes de añadirlo a mano. */
export interface RepoPreview {
  repo: {
    owner: string; name: string; fullName: string; url: string; description: string | null; stars: number | null
    archived: boolean; fork: boolean; parent: string | null; license: string | null; pushedAt: string | null; createdAt: string | null
  }
  existing: { slug: string; game: string; name: string; manual: boolean } | null
  release: { tag: string; url: string; publishedAt: string | null; prerelease: boolean | null } | null
  assets: RepoAsset[]
  ambiguous: boolean
  freeBytes: number | null
  suggestedTitle: string
}

// ---------- Mods (Recompendium) ----------

export type ModKind = 'mod' | 'editor' | 'manager'

/** A mod, editor or mod manager from Recompendium's database (src/data/mods). */
export interface Mod {
  slug: string
  sourceId: string
  name: string
  kind: ModKind
  platform: string
  /** Main game (slug), if Recompendium links one. */
  game: string | null
  gameTitle: string | null
  /** Recompendium's own description of the game, e.g. "Paper Mario (N64, 2000)". */
  gameLabel: string | null
  gameLabelEn?: string | null
  cover?: string | null
  games: string[]
  /** Recompendium entry of the port or recompilation it runs on (e.g. recomps/zelda-majoras-mask). */
  baseSource: string | null
  /** That port or recompilation in the NATIVE HUB catalog, if it is there. */
  baseProject: string | null
  baseName: string | null
  baseGame?: string | null
  baseInstalled?: boolean
  developers: string | null
  devStatus: DevStatus
  abandoned: boolean
  takedown: boolean
  forkOf: string | null
  repoUrl: string | null
  homepage: string | null
  funding?: FundingLink[] | null
  links: { label: string | null; labelEn?: string | null; url: string }[]
  release: Release | null
  windowsAsset: Asset | null
  summary: string | null
  summaryEn?: string | null
  requirementsText: string | null
  requirementsTextEn?: string | null
  tags: string[]
  stars: number | null
  pushedAt: string | null
  license: string | null
  noLink?: boolean
  recompendium?: RecompendiumInfo | null
}

export interface ModReleases {
  mod: string
  repoUrl: string
  releases: ReleaseChoice[]
}
