// System the app runs on (Windows, Linux / Steam Deck, or macOS) and which build of a project
// suits it. Same rules as crates/core/src/platform.rs.

import type { Asset, Project } from './types'

export interface PlatformInfo {
  os: 'windows' | 'linux' | 'macos'
  steamDeck: boolean
  /** Steam Deck game mode: no mouse, the controller drives the app. */
  gameMode: boolean
  /** macOS only: "arm64" (Apple Silicon) or "x86_64" (Intel). */
  arch?: 'arm64' | 'x86_64' | null
}

const guessOs = (): PlatformInfo['os'] => {
  if (typeof navigator === 'undefined') return 'windows'
  const ua = navigator.userAgent
  if (/Macintosh|Mac OS X/i.test(ua)) return 'macos'
  if (/linux/i.test(ua) && !/android/i.test(ua)) return 'linux'
  return 'windows'
}

export const platform: PlatformInfo = {
  os: guessOs(),
  steamDeck: false,
  gameMode: false,
  arch: null,
}

/** Asks the backend once, before the first render (the browser version keeps the guess). */
export async function loadPlatform(): Promise<void> {
  try {
    const { api } = await import('./api')
    Object.assign(platform, await api.platformInfo())
  } catch {
    // Browser preview or an older backend: keep the guess.
  }
  document.documentElement.dataset.os = platform.os
  if (platform.steamDeck) document.documentElement.dataset.deck = ''
  if (platform.gameMode) document.documentElement.dataset.gameMode = ''
}

export const isLinux = () => platform.os === 'linux'
export const isMac = () => platform.os === 'macos'

/** The macOS build of a project for this Mac's processor (Apple Silicon unless it is Intel). */
export function macAsset(p: Project): Asset | null {
  return (platform.arch === 'x86_64' ? p.macosIntelAsset : p.macosAsset) ?? null
}

/** The file NATIVE HUB downloads by default here, and the system it is built for. A Mac only
 *  takes its own build: it cannot open Windows games. */
export function preferredAsset(p: Project): { asset: Asset; os: 'linux' | 'macos' | 'windows' } | null {
  if (isMac()) {
    const m = macAsset(p)
    return m ? { asset: m, os: 'macos' } : null
  }
  if (isLinux() && p.linuxAsset) return { asset: p.linuxAsset, os: 'linux' }
  return p.windowsAsset ? { asset: p.windowsAsset, os: 'windows' } : null
}

/** Whether there is a recommended build to install on this computer. */
export function installableHere(p: Project): boolean {
  if (p.takedown) return false
  if (isMac()) return Boolean(macAsset(p))
  return p.listing === 'library' || (isLinux() && Boolean(p.linuxAsset))
}

/** On a Mac: the project is playable on Windows (or Linux) but publishes no build for this Mac. */
export function windowsOnlyOnMac(p: Project): boolean {
  return isMac() && !p.takedown && !macAsset(p) && (p.listing === 'library' || Boolean(p.linuxAsset))
}

/** How a Mac build runs here, in a few words: Intel-only builds use Rosetta 2 on Apple Silicon. */
export function macArchLabel(a: Asset | null | undefined): string | null {
  if (!a?.arch) return null
  if (a.arch === 'universal') return 'Universal'
  if (a.arch === 'arm64') return 'Apple Silicon'
  if (a.arch === 'x86_64') return platform.arch === 'x86_64' ? 'Intel' : 'Intel · Rosetta 2'
  return null
}
