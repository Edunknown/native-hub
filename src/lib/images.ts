import { convertFileSrc } from '@tauri-apps/api/core'
import { isTauri } from './api'

/**
 * URL de una imagen de IGDB (portada o captura) en un tamaño de los que admite el protocolo
 * cover:// (crates/core/src/cover.rs, SIZES). En la app se sirve desde la caché local; en el
 * navegador (npm run dev) se carga directamente de images.igdb.com.
 */
export function igdbSrc(imageId: string, size: string) {
  return isTauri ? convertFileSrc(`${size}/${imageId}`, 'cover') : `https://images.igdb.com/igdb/image/upload/${size}/${imageId}.jpg`
}
