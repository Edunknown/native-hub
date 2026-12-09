import { convertFileSrc } from '@tauri-apps/api/core'
import { isTauri } from './api'

/**
 * URL de una imagen de IGDB (portada o captura) en un tamaño de los que admite el protocolo
 * cover:// (crates/core/src/cover.rs, SIZES). En la app se sirve desde la caché local; en el
 * navegador (npm run dev) se carga directamente de images.igdb.com.
 */
export function igdbSrc(imageId: string, size: string) {
  if (isTauri) return convertFileSrc(`${size}/${imageId}`, 'cover')
  // Portada del catálogo público de Recompendium (`rcp-<juego>`): un solo tamaño, en WebP.
  if (imageId.startsWith('rcp-')) return `https://recompendium.com/portadas/${imageId.slice(4)}.webp`
  return `https://images.igdb.com/igdb/image/upload/${size}/${imageId}.jpg`
}
