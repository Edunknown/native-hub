// Native macOS build of a release (same logic as crates/core/src/releases.rs,
// pick_macos_asset). Used by build-catalog.mjs; run directly to fill `macosAsset` (Apple
// Silicon) and `macosIntelAsset` (Intel) in catalog/catalog.json from the release files
// already stored there (no network).
import { readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

const MACOS = /(mac|osx|darwin|apple|\.dmg$)/i
const NOT_MACOS = /(windows|win32|win64|msvc|mingw|linux|ubuntu|debian|fedora|appimage|steam[-_ ]?deck|android|iphone|ipad|appletv|tvos|ppc|powerpc|tiger|leopard|symbols|debug|source|editor|translat|dedicated|server|host[-_]objects|(^|[-_. ])(ios|src|lsp|term|sdk|kit)([-_. ]|$)|\.txt$|\.md$|\.sha256$|\.sig$|\.asc$|\.json$|\.manifest$|\.pkg$|\.deb$|\.rpm$|\.exe$|\.msi$|\.apk$|\.ipa$|\.bin$|\.run$|\.7z$|\.rar$)/i
const FORMAT = /\.(dmg|zip|tar\.gz|tgz|tar\.xz|txz|tar\.zst|tzst|tar)$/i
const ARM = /(arm64|aarch64|apple[-_ ]?silicon|(^|[-_. ])(arm|m1)([-_. ]|$))/i
const X86 = /(x86_64|x86-64|x64|amd64|intel|(^|[-_. ])x86([-_. ]|$))/i
const UNIVERSAL = /(universal|multiarch|(^|[-_. ])(uni|ub)([-_. ]|$))/i

/** "universal", "arm64" (Apple Silicon), "x86_64" (Intel) or "unknown". */
export function macArch(name) {
  const a = ARM.test(name)
  const x = X86.test(name)
  if (UNIVERSAL.test(name) || (a && x)) return 'universal'
  if (a) return 'arm64'
  if (x) return 'x86_64'
  return 'unknown'
}

/** Best macOS file for a Mac with `host` processor ("arm64" or "x86_64"). */
export function pickMacosAsset(p, assets, host = 'arm64') {
  if (!assets?.length) return null
  const fits = (a) => host !== 'x86_64' || macArch(a.name) !== 'arm64'
  if (p.macosAssetPattern) {
    const re = new RegExp(p.macosAssetPattern)
    return assets.find((a) => re.test(a.name) && fits(a)) ?? null
  }
  const score = (a) => {
    const arch = macArch(a.name)
    const s = arch === 'universal' || arch === host ? 4 : arch === 'unknown' ? 2 : 1
    return s * 10 + (/\.dmg$/i.test(a.name) ? 0 : 1)
  }
  const candidates = assets.filter((a) => MACOS.test(a.name) && FORMAT.test(a.name) && !NOT_MACOS.test(a.name) && fits(a))
  // Highest score; on a tie the last one, like Rust's max_by_key.
  let best = null
  for (const a of candidates) if (!best || score(a) >= score(best)) best = a
  return best ?? null
}

const json = (a) => (a ? { name: a.name, url: a.url, size: a.size ?? null, sizeApprox: a.sizeApprox ?? false, sha256: a.sha256 ?? null, arch: macArch(a.name) } : null)

/** `macosAsset` and `macosIntelAsset` of a project. */
export function macosAssets(p, assets) {
  return { macosAsset: json(pickMacosAsset(p, assets, 'arm64')), macosIntelAsset: json(pickMacosAsset(p, assets, 'x86_64')) }
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const root = fileURLToPath(new URL('..', import.meta.url))
  const file = join(root, 'catalog/catalog.json')
  const catalog = JSON.parse(readFileSync(file, 'utf8'))
  let arm = 0
  let intel = 0
  for (const p of catalog.projects) {
    Object.assign(p, macosAssets(p, p.release?.assets))
    if (p.macosAsset) arm++
    if (p.macosIntelAsset) intel++
  }
  writeFileSync(file, JSON.stringify(catalog) + '\n')
  console.log(`macOS builds: ${arm} for Apple Silicon, ${intel} for Intel, of ${catalog.projects.length} projects`)
}
