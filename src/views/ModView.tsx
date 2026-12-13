// Ficha de un mod: para qué juego es, sobre qué recompilación funciona y descarga de los
// archivos de su release oficial. Si la recompilación no está instalada, se avisa antes y no
// se descarga nada (el backend también lo comprueba).

import { useEffect, useState } from 'react'
import { useCatalog } from '../app/catalog'
import { useDownloads } from '../app/downloads'
import { useLive } from '../app/live'
import { useNav } from '../app/nav'
import { IconBack, IconCalendar, IconLicense, IconOut, IconStar, IconTag } from '../app/icons'
import { ErrorNote } from '../components/ErrorNote'
import { CoverArt } from '../components/GameCard'
import { modGame, modKindLabel, useBaseState } from '../components/ModRow'
import { RichText } from '../components/RichText'
import { api, isTauri, openExternal } from '../lib/api'
import { fmtDate, fmtNum, fmtSize, requirementsOf, statusLabel, summaryOf } from '../lib/format'
import { lang, tr } from '../lib/i18n'
import type { Mod, ModReleases } from '../lib/types'
import { useAsync } from '../lib/useAsync'
import { SupportAuthor } from '../components/SupportAuthor'

const NEEDS_BASE = 'NEEDS_BASE: '

export function ModView({ slug }: { slug: string }) {
  const { back, canGoBack } = useNav()
  const live = useLive()
  const r = useAsync(() => api.mod(slug), [slug, live.version])
  if (r.status === 'loading') return <main className="content"><p className="empty">{tr('Cargando…', 'Loading…')}</p></main>
  if (r.status === 'error') return <main className="content"><p className="empty">{tr('No se encontró el mod en el catálogo.', 'Mod not found in the catalog.')}</p></main>
  return (
    <main className="content page-game">
      {canGoBack && <button type="button" className="back" onClick={back} data-cancel-back><IconBack width={14} height={14} />{tr('Volver', 'Back')}</button>}
      <ModPage mod={r.data} />
    </main>
  )
}

function ModPage({ mod: m }: { mod: Mod }) {
  const { go } = useNav()
  const { platformOf } = useCatalog()
  const base = useBaseState(m)
  const [panel, setPanel] = useState<'files' | 'need' | null>(null)
  const plat = platformOf(m.platform)
  const game = modGame(m)
  const summary = summaryOf(m)
  const req = m.requirementsText ? requirementsOf(m) : null
  const host = m.repoUrl?.includes('gitlab.com') ? 'GitLab' : m.repoUrl?.includes('codeberg.org') ? 'Codeberg' : 'GitHub'
  const openBase = () => m.baseProject && go({ name: 'game', slug: m.baseGame ?? m.game ?? '', project: m.baseProject })

  // «Descargar»: primero se comprueba que la recompilación base está instalada.
  const download = () => setPanel(base === 'missing' ? 'need' : 'files')

  return (
    <div className="game">
      <div className="game-side">
        <CoverArt cover={m.cover} title={game ?? m.name} label={plat?.name ?? m.platform} className="game-cover" />
      </div>

      <div className="game-main">
        <p className="game-kicker">{modKindLabel[m.kind] ?? 'Mod'} · {plat?.name ?? m.platform}</p>
        <h1 className="game-title">{m.name}</h1>
        <p className="game-sub">
          {m.developers && <>{tr('Por', 'By')} {m.developers}</>}
          {m.developers && game && ' · '}
          {game && <>{tr('para', 'for')} {m.game ? <button type="button" className="link" onClick={() => go({ name: 'game', slug: m.game! })}>{game}</button> : game}</>}
          {m.funding?.length ? <>{(m.developers || game) && ' · '}<SupportAuthor links={m.funding} /></> : null}
        </p>

        {base === 'missing' && (
          <div className={`need-base${panel === 'need' ? ' is-asked' : ''}`} role={panel === 'need' ? 'alert' : undefined}>
            <p>
              <strong>{panel === 'need' ? tr('Antes tienes que instalar', 'You need to install') : tr('Funciona sobre', 'Runs on')} {m.baseName}</strong>
              {panel === 'need'
                ? tr(', la recompilación sobre la que funciona este mod. Instálala desde su ficha y vuelve aquí para descargarlo.', ' first: this mod runs on top of that recompilation. Install it from its page and come back here to download the mod.')
                : tr('. No la tienes instalada: hay que instalarla antes de descargar el mod.', '. It is not installed: you need to install it before downloading the mod.')}
            </p>
            <div className="actions"><button type="button" className={panel === 'need' ? 'btn-primary' : 'btn-line'} onClick={openBase}>{tr('Ir a', 'Go to')} {m.baseName}</button></div>
          </div>
        )}
        {base === 'installed' && (
          <div className="need-base ok"><p><span className="yes-plain">✓ {m.baseName}</span> {tr('está instalado. Este mod funciona sobre esa recompilación.', 'is installed. This mod runs on top of that recompilation.')}</p></div>
        )}
        {base === 'outside' && (
          <div className="need-base">
            <p>{tr('Recompendium indica que este mod funciona sobre un port de', 'Recompendium says this mod runs on a port of')} {game ?? tr('este juego', 'this game')} <span className="mono muted">({m.baseSource})</span>{tr(' que no está en el catálogo de NATIVE HUB, así que no se puede comprobar si lo tienes. Revisa «Necesitas».', ' that is not in the NATIVE HUB catalog, so it cannot be checked whether you have it. See "You need".')}</p>
          </div>
        )}

        <div className="actions main-actions">
          {m.takedown ? (
            <span className="badge is-off"><i />{tr('Retirado', 'Taken down')}</span>
          ) : m.repoUrl ? (
            <button type="button" className={`${base === 'missing' ? 'btn-line' : 'btn-primary'} btn-big`} onClick={download}>{tr('Descargar', 'Download')}</button>
          ) : m.homepage ? (
            <button type="button" className="btn-primary btn-big" onClick={() => openExternal(m.homepage!)}>{tr('Abrir la web oficial', 'Open the official website')}<IconOut /></button>
          ) : null}
        </div>
        {panel === 'files' && <ModFiles mod={m} onClose={() => setPanel(null)} />}

        {req && <div className="need"><p className="label">{tr('Necesitas', 'You need')}</p><RichText text={req} leadBold={false} /></div>}
        {summary && <div className="about"><p className="label">{tr('Sobre este mod', 'About this mod')}</p><RichText text={summary} /></div>}
      </div>

      <aside className="game-facts" aria-label={tr('Detalles', 'Details')}>
        <p className="label">{tr('Detalles', 'Details')}</p>
        <div className="fact-badges">
          {m.devStatus !== 'unknown' && <span className="badge is-dev"><i />{statusLabel[m.devStatus]}</span>}
          {m.stars != null && <span className="badge" title={tr('Estrellas en el repositorio', 'Stars on the repository')}><IconStar className="star" />{fmtNum(m.stars)}</span>}
          {m.abandoned && <span className="badge is-dev"><i />{tr('Abandonado', 'Abandoned')}</span>}
        </div>
        <dl className="facts">
          <div><dt><IconTag />{tr('Última versión', 'Latest version')}</dt><dd>{m.release?.tag ? <span className="chip mono">{m.release.tag}</span> : <span className="tbd">—</span>}</dd></div>
          {m.release?.publishedAt && <div><dt><IconCalendar />{tr('Publicada', 'Published')}</dt><dd className="num">{fmtDate(m.release.publishedAt)}</dd></div>}
          {m.license && <div><dt><IconLicense />{tr('Licencia', 'License')}</dt><dd><span className="chip mono">{m.license}</span></dd></div>}
          {m.forkOf && <div><dt>{tr('Basado en', 'Based on')}</dt><dd className="mono">{m.forkOf}</dd></div>}
        </dl>
        <div className="facts-links">
          {m.repoUrl && <button type="button" className="link" onClick={() => openExternal(m.repoUrl!)}>{tr('Ver el mod en', 'View the mod on')} {host}<IconOut /></button>}
          {m.homepage && <button type="button" className="link" onClick={() => openExternal(m.homepage!)}>{tr('Web oficial', 'Official website')}<IconOut /></button>}
          {m.links.map((l) => <button key={l.url} type="button" className="link" onClick={() => openExternal(l.url)}>{(lang === 'en' ? l.labelEn ?? l.label : l.label) ?? l.url}<IconOut /></button>)}
          <button type="button" className="link" onClick={() => openExternal(m.recompendium?.url?.[lang === 'en' ? 'en' : 'es'] ?? `https://recompendium.com/${lang === 'en' ? 'en' : 'es'}/mod/${m.sourceId.replace(/^mods\//, '')}`)}>{tr('Ficha en Recompendium', 'Recompendium page')}<IconOut /></button>
        </div>
      </aside>
    </div>
  )
}

/** Archivos de las últimas releases oficiales del mod. */
function ModFiles({ mod: m, onClose }: { mod: Mod; onClose: () => void }) {
  const { go } = useNav()
  const { reload } = useDownloads()
  const [data, setData] = useState<ModReleases | null>(null)
  const [err, setErr] = useState<string | null>(null)
  const [started, setStarted] = useState<string | null>(null)
  const [needBase, setNeedBase] = useState<string | null>(null)

  useEffect(() => {
    if (!isTauri) { setErr(tr('Las descargas solo funcionan en la app de escritorio.', 'Downloads only work in the desktop app.')); return }
    api.modReleases(m.slug).then(setData, (e) => setErr(String(e)))
  }, [m.slug])

  const pick = async (url: string) => {
    setErr(null)
    try {
      await api.modDownload(m.slug, url)
      setStarted(url)
      reload()
    } catch (e) {
      const text = String(e)
      // El backend comprueba otra vez la recompilación base (por si se desinstaló).
      if (text.includes(NEEDS_BASE)) setNeedBase(text.slice(text.indexOf(NEEDS_BASE) + NEEDS_BASE.length))
      else setErr(text)
    }
  }

  return (
    <div className="panel">
      <div className="panel-head">
        <div>
          <div className="eyebrow">{tr('Descargar el mod', 'Download the mod')}</div>
          <p className="panel-title">{tr('Archivos de las releases oficiales', 'Files from the official releases')}</p>
        </div>
        <span className="cand-actions">
          {m.repoUrl && <button type="button" className="link" onClick={() => openExternal(m.repoUrl + '/releases')}>{tr('Ver releases', 'View releases')}</button>}
          <button type="button" className="link" onClick={onClose}>{tr('Cerrar', 'Close')}</button>
        </span>
      </div>
      <p className="note-line">
        {tr('El archivo se guarda en la carpeta de descargas de NATIVE HUB y se comprueba su SHA-256 si el repositorio lo publica. NATIVE HUB todavía no coloca los mods dentro del juego: sigue lo que dice «Necesitas» o las instrucciones del propio mod.', 'The file is saved in the NATIVE HUB downloads folder and its SHA-256 is checked when the repository publishes it. NATIVE HUB does not place mods inside the game yet: follow "You need" or the mod’s own instructions.')}
      </p>
      {needBase && <p className="flag-line">{needBase}</p>}
      {err && <ErrorNote error={err} />}
      {!data && !err && <p className="note-line">{tr('Consultando releases…', 'Fetching releases…')}</p>}
      {data && data.releases.length === 0 && <p className="empty">{tr('Este mod no tiene releases publicadas. Mira su repositorio para saber cómo se instala.', 'This mod has no published releases. Check its repository to see how to install it.')}</p>}
      {data?.releases.slice(0, 3).map((r, i) => {
        const shown = r.assets.filter((a) => a.os !== 'metadata' && a.os !== 'debug')
        return (
          <section key={r.tag} className="rel">
            <div className="rel-head">
              <span className="mono">{r.tag}</span>
              {i === 0 && <span className="yes-plain">{tr('más reciente', 'latest')}</span>}
              {r.prerelease && <span className="muted">prerelease</span>}
              <span className="muted num">{fmtDate(r.publishedAt)}</span>
            </div>
            {shown.length === 0 ? (
              <p className="note-line">{tr('Sin archivos descargables.', 'No downloadable files.')}</p>
            ) : (
              <ul className="rel-assets">
                {shown.map((a) => (
                  <li key={a.url}>
                    <span className="mono ellipsis-wide" title={a.name}>{a.name}</span>
                    <span className={a.os === 'windows' ? 'yes-plain' : 'muted'}>{a.os === 'windows' ? 'Windows' : a.os === 'linux' ? 'Linux' : a.os === 'macos' ? 'macOS' : ''}</span>
                    <span className="muted num">{fmtSize(a.size) ?? '—'}</span>
                    <span className="muted">{a.sha256 ? 'SHA-256' : ''}</span>
                    <span>{a.recommended && <span className="flag">{tr('Recomendado', 'Recommended')}</span>}</span>
                    {started === a.url
                      ? <button type="button" className="link" onClick={() => go({ name: 'downloads' })}>{tr('En descargas', 'In downloads')}</button>
                      : <button type="button" className={a.recommended ? 'btn-primary' : 'btn-line'} onClick={() => pick(a.url)}>{tr('Descargar', 'Download')}</button>}
                  </li>
                ))}
              </ul>
            )}
          </section>
        )
      })}
    </div>
  )
}
