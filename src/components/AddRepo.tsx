// Añadir a mano un repositorio de GitHub que no está en Explorar. Primero se comprueba (sin
// tocar nada) y se enseña qué se ha podido verificar y qué no; solo al confirmar se crea el
// proyecto y su archivo entra en la cola de descargas. Nada se ejecuta.

import { useState } from 'react'
import { useCatalog } from '../app/catalog'
import { useNav } from '../app/nav'
import { api, isTauri, openExternal } from '../lib/api'
import type { RepoAsset, RepoPreview } from '../lib/types'
import { fmtDate, fmtSize } from '../lib/format'
import { isLinux, isMac } from '../lib/platform'
import { tr } from '../lib/i18n'
import { ErrorNote } from './ErrorNote'

type Mark = 'ok' | 'warn' | 'fail' | 'later'
interface Check { mark: Mark; text: string }

const MARGIN = 512 * 1024 * 1024
const osLabel: Record<string, string> = { windows: 'Windows', linux: 'Linux', macos: 'macOS', android: 'Android', unknown: tr('sin indicar', 'not stated') }

/** Lo comprobado sobre el repositorio y el archivo elegido. */
function repoChecks(p: RepoPreview, asset: RepoAsset | null): Check[] {
  const out: Check[] = []
  const r = p.repo
  out.push({ mark: 'ok', text: `${tr('Existe en GitHub', 'Exists on GitHub')}: ${r.fullName}` })
  if (r.archived) out.push({ mark: 'warn', text: tr('Está archivado: su autor ya no lo actualiza.', 'It is archived: its author no longer updates it.') })
  if (r.fork) out.push({ mark: 'warn', text: r.parent ? `${tr('Es una copia (fork) de', 'It is a fork of')} ${r.parent}.` : tr('Es una copia (fork) de otro repositorio.', 'It is a fork of another repository.') })
  if (!p.release) {
    out.push({ mark: 'fail', text: tr('No ha publicado ninguna release: no hay nada oficial que descargar.', 'It has not published any release: there is nothing official to download.') })
    return out
  }
  const date = fmtDate(p.release.publishedAt)
  out.push(p.release.prerelease
    ? { mark: 'warn', text: `${tr('Su última release', 'Its latest release')}, ${p.release.tag}${date ? ` (${date})` : ''}, ${tr('es una versión preliminar.', 'is a pre-release.')}` }
    : { mark: 'ok', text: `${tr('Release oficial', 'Official release')} ${p.release.tag}${date ? ` ${tr('del', 'from')} ${date}` : ''}` })
  if (!asset) {
    out.push(p.assets.length
      ? { mark: 'warn', text: tr('No queda claro qué archivo es para este ordenador: elige uno.', 'It is not clear which file is for this computer: choose one.') }
      : { mark: 'fail', text: tr('La release no trae ningún archivo para descargar.', 'The release has no files to download.') })
    return out
  }
  const fit = isMac() ? asset.os === 'macos' : asset.os === 'windows' || (isLinux() && asset.os === 'linux')
  const here = isMac() ? 'macOS' : isLinux() ? 'Linux' : 'Windows'
  out.push(fit
    ? { mark: 'ok', text: `${tr('Archivo para', 'File for')} ${osLabel[asset.os]}: ${asset.name}` }
    : { mark: isMac() && asset.os === 'windows' ? 'fail' : 'warn', text: `${asset.name}: ${tr('su nombre no dice que sea para', 'its name does not say it is for')} ${here} (${osLabel[asset.os] ?? asset.os}).` })
  out.push({ mark: 'ok', text: tr('Se descarga de la release del propio repositorio, en github.com.', 'It downloads from the repository’s own release, on github.com.') })
  out.push(asset.sha256
    ? { mark: 'ok', text: tr('GitHub publica su SHA-256: se comprueba al terminar y, si no coincide, el archivo se descarta.', 'GitHub publishes its SHA-256: it is checked when the download ends and, if it does not match, the file is discarded.') }
    : { mark: 'warn', text: tr('GitHub no publica su SHA-256: se calcula y se guarda, pero no hay con qué compararlo.', 'GitHub does not publish its SHA-256: it is computed and kept, but there is nothing to compare it with.') })
  if (p.freeBytes == null || asset.size == null) {
    out.push({ mark: 'later', text: tr('No se ha podido saber el espacio libre: se verá al descargar.', 'The free space could not be read: it shows when downloading.') })
  } else if (p.freeBytes < asset.size + MARGIN) {
    out.push({ mark: 'fail', text: `${tr('No cabe: ocupa', 'It does not fit: it takes')} ${fmtSize(asset.size)} ${tr('y quedan', 'and there are')} ${fmtSize(p.freeBytes)} ${tr('libres.', 'free.')}` })
  } else if (asset.spaceNeeded != null && p.freeBytes < asset.spaceNeeded) {
    out.push({ mark: 'warn', text: `${tr('Ocupa', 'It takes')} ${fmtSize(asset.size)} ${tr('y quedan', 'and there are')} ${fmtSize(p.freeBytes)} ${tr('libres: puede no caber una vez descomprimido.', 'free: it may not fit once unpacked.')}` })
  } else {
    out.push({ mark: 'ok', text: `${tr('Espacio en disco', 'Disk space')}: ${tr('ocupa', 'it takes')} ${fmtSize(asset.size)}, ${tr('quedan', 'there are')} ${fmtSize(p.freeBytes)} ${tr('libres', 'free')}` })
  }
  if (!isLinux() && !isMac()) out.push({ mark: 'later', text: tr('El antivirus de Windows lo revisa al guardarlo; si lo bloquea, NATIVE HUB lo dice y no lo instala.', 'Windows antivirus scans it when it is saved; if it blocks it, NATIVE HUB says so and does not install it.') })
  return out
}

export function AddRepoSetting() {
  const { platforms } = useCatalog()
  const { go } = useNav()
  const [input, setInput] = useState('')
  const [busy, setBusy] = useState(false)
  const [err, setErr] = useState<string | null>(null)
  const [p, setP] = useState<RepoPreview | null>(null)
  const [assetUrl, setAssetUrl] = useState<string | null>(null)
  const [title, setTitle] = useState('')
  const [platform, setPlatform] = useState('')
  const [added, setAdded] = useState<{ slug: string; game: string; name: string } | null>(null)

  if (!isTauri) return <span className="tbd">{tr('Solo en la app de escritorio', 'Desktop app only')}</span>

  const search = async () => {
    setBusy(true); setErr(null); setP(null); setAdded(null)
    try {
      const r = await api.repoPreview(input)
      setAssetUrl(r.assets.find((a) => a.recommended)?.url ?? null)
      setTitle(r.suggestedTitle)
      setP(r)
    } catch (e) { setErr(String(e)) } finally { setBusy(false) }
  }
  const asset = p?.assets.find((a) => a.url === assetUrl) ?? null
  const checks = p ? repoChecks(p, asset) : []
  const blocked = checks.some((c) => c.mark === 'fail') || !asset
  const add = async () => {
    if (!p || !asset) return
    if (!title.trim()) return setErr(tr('Escribe el nombre del juego.', 'Type the game name.'))
    if (!platform) return setErr(tr('Elige la consola original.', 'Choose the original console.'))
    setBusy(true); setErr(null)
    try {
      const r = await api.repoAdd({ input: p.repo.url, assetUrl: asset.url, gameTitle: title.trim(), platform })
      setAdded({ slug: r.slug, game: r.game, name: p.repo.fullName }); setP(null); setInput('')
    } catch (e) { setErr(String(e)) } finally { setBusy(false) }
  }

  return (
    <>
      <p className="note-line">{tr('Si un proyecto no está en Explorar, escribe su repositorio de GitHub. NATIVE HUB comprueba su última release oficial antes de descargar nada: que el archivo sea de ese repositorio, el SHA-256 que publica GitHub, el espacio en disco y el antivirus del equipo. Pero no lo ha revisado nadie: no sabe si funciona ni qué necesita, y no puede comprobar tu copia del juego.', 'If a project is not in Explore, type its GitHub repository. NATIVE HUB checks its latest official release before downloading anything: that the file belongs to that repository, the SHA-256 GitHub publishes, disk space and the computer’s antivirus. But nobody has reviewed it: it does not know whether it works or what it needs, and it cannot check your copy of the game.')}</p>
      <form className="token" onSubmit={(e) => { e.preventDefault(); if (input.trim()) search() }}>
        <input autoComplete="off" spellCheck={false} placeholder={tr('usuario/proyecto, o su dirección de GitHub', 'user/project, or its GitHub address')} value={input} onChange={(e) => setInput(e.target.value)} />
        <button type="submit" className="btn-line" disabled={busy || !input.trim()}>{busy && !p ? tr('Comprobando…', 'Checking…') : tr('Comprobar', 'Check')}</button>
      </form>
      {err && <ErrorNote error={err} />}

      {added && (
        <p className="flag-line">
          {tr('Añadido', 'Added')} {added.name}. {tr('Se está descargando; al terminar se instala en tu carpeta de juegos y lo abres tú desde la biblioteca.', 'It is downloading; when it finishes it is installed in your games folder and you open it from the library.')}{' '}
          <button type="button" className="link" onClick={() => go({ name: 'downloads' })}>{tr('Descargas', 'Downloads')} ›</button>{' '}
          <button type="button" className="link" onClick={() => go({ name: 'game', slug: added.game, project: added.slug })}>{tr('Ver ficha', 'View page')} ›</button>
        </p>
      )}

      {p && (
        <div className="repo-add">
          <p className="repo-head">
            <button type="button" className="link" onClick={() => openExternal(p.repo.url)}>{p.repo.fullName}</button>
            {p.repo.description && <span className="muted"> · {p.repo.description}</span>}
          </p>
          {p.existing ? (
            <p>
              {p.existing.manual ? tr('Ya lo añadiste a mano.', 'You already added it by hand.') : tr('Ya está en el catálogo de NATIVE HUB.', 'It is already in the NATIVE HUB catalog.')}{' '}
              <button type="button" className="link" onClick={() => go({ name: 'game', slug: p.existing!.game, project: p.existing!.slug })}>{tr('Ver ficha', 'View page')} ›</button>
            </p>
          ) : (
            <>
              <ul className="repo-checks">
                {checks.map((c, i) => <li key={i} className={`is-${c.mark}`}>{c.text}</li>)}
                <li className="is-warn">{tr('Sin revisar por NATIVE HUB: no sabe si funciona, qué archivos del juego necesita ni si tu copia sirve.', 'Not reviewed by NATIVE HUB: it does not know whether it works, which game files it needs or whether your copy will do.')}</li>
              </ul>
              {p.assets.length > 1 && (
                <label className="repo-field">
                  <span>{tr('Archivo', 'File')}</span>
                  <select value={assetUrl ?? ''} onChange={(e) => setAssetUrl(e.target.value || null)}>
                    <option value="">{tr('Elige…', 'Choose…')}</option>
                    {p.assets.map((a) => <option key={a.url} value={a.url}>{a.name}{a.size ? ` · ${fmtSize(a.size)}` : ''}{a.recommended ? tr(' · recomendado', ' · recommended') : ''}</option>)}
                  </select>
                </label>
              )}
              {p.release && p.assets.length > 0 && (
                <>
                  <label className="repo-field">
                    <span>{tr('Juego', 'Game')}</span>
                    <input value={title} onChange={(e) => setTitle(e.target.value)} />
                  </label>
                  <label className="repo-field">
                    <span>{tr('Consola original', 'Original console')}</span>
                    <select value={platform} onChange={(e) => setPlatform(e.target.value)}>
                      <option value="">{tr('Elige…', 'Choose…')}</option>
                      {platforms.map((x) => <option key={x.slug} value={x.slug}>{x.name}</option>)}
                    </select>
                  </label>
                  <div className="actions">
                    <button type="button" className="btn-primary" disabled={busy || blocked} onClick={add}>{busy ? tr('Añadiendo…', 'Adding…') : tr('Añadir y descargar', 'Add and download')}</button>
                    <button type="button" className="link" onClick={() => setP(null)}>{tr('Cancelar', 'Cancel')}</button>
                  </div>
                  <p className="note-line">{tr('Nada se ejecuta: al terminar se instala en tu carpeta de juegos (un instalador solo se registra) y lo abres tú desde la biblioteca. Desde su ficha se puede quitar de la lista.', 'Nothing runs: when it finishes it is installed in your games folder (an installer is only registered) and you open it from the library. It can be removed from the list on its page.')}</p>
                </>
              )}
            </>
          )}
        </div>
      )}
    </>
  )
}
