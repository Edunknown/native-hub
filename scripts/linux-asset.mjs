// Native Linux x86_64 build of a release (same logic as crates/core/src/releases.rs,
// pick_linux_asset). Used by build-catalog.mjs; run directly to fill `linuxAsset` in
// catalog/catalog.json from the release files already stored there (no network).
import { readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

const LINUX = /(linux|appimage|steam[-_ ]?deck)/i
const NOT_LINUX = /(windows|win32|win64|msvc|mingw|macos|osx|darwin|apple|android|flatpak|aarch64|arm64|armhf|armv7|rpi|raspberry|i686|i386|32bit|symbols|pdb|debug|source|src|(^|[-_. ])(mac|ios|arm|switch|win)([-_. ]|$)|\.txt$|\.md$|\.sha256$|\.sig$|\.asc$|\.json$|\.deb$|\.rpm$|\.dmg$|\.apk$|\.exe$|\.msi$|\.ipa$|\.nro$|\.snap$|\.7z$|\.rar$|\.tar\.bz2$)/i
const FORMAT = /\.(appimage|zip|tar\.gz|tgz|tar\.xz|txz|tar\.zst|tzst|tar)$/i
const ARCH = /(x86_64|x86-64|x64|amd64)/gi
const is32 = (n) => /(x86|x32)/i.test(n.replace(ARCH, ''))

export function pickLinuxAsset(p, assets) {
  if (!assets?.length) return null
  if (p.linuxAssetPattern) {
    const re = new RegExp(p.linuxAssetPattern)
    return assets.find((a) => re.test(a.name)) ?? null
  }
  const score = (a) => (/steam[-_ ]?deck/i.test(a.name) ? 8 : 0) + (/(x86_64|x86-64|x64|amd64)/i.test(a.name) ? 2 : 0) + (/\.appimage$/i.test(a.name) ? 1 : 0)
  const candidates = assets.filter((a) => LINUX.test(a.name) && FORMAT.test(a.name) && !NOT_LINUX.test(a.name) && !is32(a.name))
  // Highest score; on a tie the last one, like Rust's max_by_key.
  let best = null
  for (const a of candidates) if (!best || score(a) >= score(best)) best = a
  return best ?? null
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const root = fileURLToPath(new URL('..', import.meta.url))
  const file = join(root, 'catalog/catalog.json')
  const catalog = JSON.parse(readFileSync(file, 'utf8'))
  let n = 0
  for (const p of catalog.projects) {
    const a = pickLinuxAsset(p, p.release?.assets)
    p.linuxAsset = a ? { name: a.name, url: a.url, size: a.size ?? null, sizeApprox: a.sizeApprox ?? false, sha256: a.sha256 ?? null } : null
    if (a) n++
  }
  writeFileSync(file, JSON.stringify(catalog) + '\n')
  console.log(`linuxAsset set on ${n} of ${catalog.projects.length} projects`)
}
