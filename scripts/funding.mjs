// Lee el archivo FUNDING.yml de GitHub («Sponsor this project») y lo convierte en enlaces.
//
// Solo se aceptan los servicios que documenta GitHub y las URL de `custom`. Un valor vacío,
// un comentario de la plantilla o un nombre de usuario raro se descartan: nunca se inventa
// un enlace. https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/customizing-your-repository/displaying-a-sponsor-button-in-your-repository

/** Servicio → URL a partir del nombre de usuario o del proyecto. */
export const FUNDING_PLATFORMS = {
  github: (u) => `https://github.com/sponsors/${u}`,
  patreon: (u) => `https://www.patreon.com/${u}`,
  ko_fi: (u) => `https://ko-fi.com/${u}`,
  buy_me_a_coffee: (u) => `https://buymeacoffee.com/${u}`,
  liberapay: (u) => `https://liberapay.com/${u}`,
  open_collective: (u) => `https://opencollective.com/${u}`,
  polar: (u) => `https://polar.sh/${u}`,
  thanks_dev: (u) => `https://thanks.dev/${u}`,
  issuehunt: (u) => `https://issuehunt.io/r/${u}`,
  community_bridge: (u) => `https://funding.communitybridge.org/projects/${u}`,
  lfx_crowdfunding: (u) => `https://crowdfunding.lfx.linuxfoundation.org/projects/${u}`,
  tidelift: (u) => `https://tidelift.com/funding/github/${u}`,
}

// Nombres de usuario y de proyecto: letras, números, guion, punto y guion bajo
// (tidelift y thanks_dev llevan una barra: «npm/paquete», «u/gh/usuario»).
const NAME = /^[A-Za-z0-9][A-Za-z0-9._-]{0,99}$/
const PATH_NAME = /^[A-Za-z0-9][A-Za-z0-9._-]*(\/[A-Za-z0-9._@-]+){1,3}$/
const MAX_LINKS = 8

const unquote = (s) => s.trim().replace(/^(['"])(.*)\1$/, '$2').trim()

/** Quita un comentario « # …» de una línea YAML (sin tocar # dentro de comillas). */
function stripComment(line) {
  let q = null
  for (let i = 0; i < line.length; i++) {
    const c = line[i]
    if (q) { if (c === q) q = null; continue }
    if (c === '"' || c === "'") q = c
    else if (c === '#' && (i === 0 || /\s/.test(line[i - 1]))) return line.slice(0, i)
  }
  return line
}

/** Valores de una clave: escalar, lista en línea [a, b] o lista con guiones. */
function parseYaml(text) {
  const out = {}
  let current = null
  for (const raw of text.replace(/^﻿/, '').split(/\r?\n/)) {
    const line = stripComment(raw).replace(/\s+$/, '')
    if (!line.trim() || line.trim() === '---') continue
    const item = line.match(/^\s+-\s*(.*)$/) ?? (current && line.match(/^-\s*(.*)$/))
    if (item && current) { out[current].push(unquote(item[1])); continue }
    const kv = line.match(/^([A-Za-z_][A-Za-z0-9_-]*)\s*:\s*(.*)$/)
    if (!kv) { current = null; continue }
    current = kv[1].toLowerCase()
    const v = kv[2].trim()
    if (v.startsWith('[')) {
      out[current] = v.replace(/^\[|\]$/g, '').split(',').map(unquote)
      current = null
    } else {
      out[current] = v ? [unquote(v)] : []
    }
  }
  return out
}

/** Una URL de `custom`: https o un dominio sin esquema, al que se le pone https://. Las
 * http:// se descartan: la app solo abre enlaces cifrados. */
function customUrl(v) {
  if (!v || /\s/.test(v)) return null
  const withScheme = /^https:\/\//i.test(v) ? v : /^[a-z0-9-]+(\.[a-z0-9-]+)+(\/|$)/i.test(v) ? `https://${v}` : null
  if (!withScheme) return null
  try {
    const u = new URL(withScheme)
    if (u.protocol !== 'https:') return null
    if (u.username || u.password || !u.hostname.includes('.')) return null
    return u.href
  } catch {
    return null
  }
}

/**
 * FUNDING.yml → [{ kind, url }] en el orden en que GitHub los muestra (el del archivo).
 * `kind` es la clave del servicio (github, ko_fi…) o «custom».
 */
export function parseFunding(text) {
  if (typeof text !== 'string' || text.length > 20_000) return []
  const data = parseYaml(text)
  const links = []
  const seen = new Set()
  const add = (kind, url) => {
    if (!url || seen.has(url.toLowerCase()) || links.length >= MAX_LINKS) return
    seen.add(url.toLowerCase())
    links.push({ kind, url })
  }
  for (const [key, values] of Object.entries(data)) {
    for (const v of values) {
      if (!v) continue
      if (key === 'custom') add('custom', customUrl(v))
      else if (FUNDING_PLATFORMS[key]) {
        const ok = key === 'tidelift' || key === 'thanks_dev' ? PATH_NAME.test(v) : NAME.test(v)
        if (ok) add(key, FUNDING_PLATFORMS[key](v))
      }
    }
  }
  return links
}

/** Dónde busca GitHub el archivo, por orden. */
export const FUNDING_PATHS = ['.github/FUNDING.yml', 'FUNDING.yml', 'docs/FUNDING.yml']
