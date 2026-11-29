// System the app runs on (Windows, or Linux / Steam Deck) and which build of a project
// suits it. Same rules as crates/core/src/platform.rs.

import type { Asset, Project } from './types'

export interface PlatformInfo {
  os: 'windows' | 'linux'
  steamDeck: boolean
  /** Steam Deck game mode: no mouse, the controller drives the app. */
  gameMode: boolean
}

export const platform: PlatformInfo = {
  os: typeof navigator !== 'undefined' && /linux/i.test(navigator.userAgent) && !/android/i.test(navigator.userAgent) ? 'linux' : 'windows',
  steamDeck: false,
  gameMode: false,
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

/** The file NATIVE HUB downloads by default here, and the system it is built for. */
export function preferredAsset(p: Project): { asset: Asset; os: 'linux' | 'windows' } | null {
  if (isLinux() && p.linuxAsset) return { asset: p.linuxAsset, os: 'linux' }
  return p.windowsAsset ? { asset: p.windowsAsset, os: 'windows' } : null
}

/** Whether there is a recommended build to install on this computer. */
export function installableHere(p: Project): boolean {
  if (p.takedown) return false
  return p.listing === 'library' || (isLinux() && Boolean(p.linuxAsset))
}
