import { useEffect, useState } from 'react'
import { useLive } from '../app/live'
import { useTask } from '../app/task'
import { useNav } from '../app/nav'
import { useLibrary } from '../app/library'
import { useCatalog } from '../app/catalog'
import { IconBack, IconCalendar, IconDisk, IconLicense, IconOut, IconStar, IconTag } from '../app/icons'
import { CompatSheet, DownloadButton, Notes, Playable, ProjectPicker, StatusBadge } from '../components/GameFeature'
import { CoverArt } from '../components/GameCard'
import { InstallPanel } from '../components/Install'
import { ReleasePicker } from '../components/ReleasePicker'
import { InstalledFacts, InstalledOptions, Pending, PlayActions } from '../components/Installed'
import { UpdatePanel } from '../components/UpdatePanel'
import { UpdateAsk } from '../components/UpdateAsk'
import { useDownloads } from '../app/downloads'
import { ErrorNote } from '../components/ErrorNote'
import { Screenshots } from '../components/Screenshots'
import { RichText } from '../components/RichText'
import { ModRow } from '../components/ModRow'
import { SupportAuthor } from '../components/SupportAuthor'
import { api, isTauri, openExternal, pickPath } from '../lib/api'
import { fmtDate, fmtDateTime, fmtNum, fmtSize, kindLabel, requirementsOf, summaryOf } from '../lib/format'
import type { GameDetail, Installation } from '../lib/types'
import { useAsync } from '../lib/useAsync'
import { lang, tr } from '../lib/i18n'
import { preferredAsset } from '../lib/platform'

export function GameView({ slug, project: initialProject, openUpdate }: { slug: string; project?: string; openUpdate?: boolean }) {
  const { back, canGoBack, go } = useNav()
  const live = useLive()
  const task = useTask()
  const lib = useLibrary()
  const dls = useDownloads()
  const { platformOf } = useCatalog()
  const loaded = useAsync(() => api.game(slug), [slug, live.version])
  const mods = useAsync(() => api.modsForGame(slug), [slug, live.version])
  const [fresh, setFresh] = useState<{ slug: string; detail: GameDetail } | null>(null)
  const detail = fresh?.slug === slug ? { status: 'ok' as const, data: fresh.detail } : loaded
  // The slug is kept, not the position: the order can change after a release check.
  const [selSlug, setSelSlug] = useState(initialProject)
  const [panel, setPanel] = useState<'update' | 'install' | 'pick' | null>(openUpdate ? 'update' : null) // From the Library's «Actualizar»
  // A check found a new version of the installed game: ask before doing anything.
  const [ask, setAsk] = useState<Installation | null>(null)
  const [more, setMore] = useState<'tech' | 'all' | null>(null)
  const [checking, setChecking] = useState(false)
  const [msg, setMsg] = useState<string | null>(null)
  const [err, setErr] = useState<string | null>(null)
  const [coverBusy, setCoverBusy] = useState(false)
  const [coverErr, setCoverErr] = useState<string | null>(null)
  const ready = detail.status === 'ok'

  // With the controller, the page opens with the main action (Play / Download) focused.
  useEffect(() => {
    if (!ready || document.documentElement.dataset.input !== 'pad') return
    const t = setTimeout(() => document.querySelector<HTMLElement>('.main-actions button:not([disabled])')?.focus({ preventScroll: true }), 60)
    return () => clearTimeout(t)
  }, [ready, slug])

  if (detail.status === 'loading') return <main className="content"><p className="empty">{tr('Cargando…', 'Loading…')}</p></main>
  if (detail.status === 'error') return <main className="content"><p className="empty">{tr('No se encontró el juego en el catálogo.', 'Game not found in the catalog.')}</p></main>
  const { game, projects } = detail.data
  const installedHere = projects.find((p) => lib.byProject(p.slug))
  const selected = projects.find((p) => p.slug === selSlug) ?? installedHere ?? projects[0]
  const inst = selected ? lib.byProject(selected.slug) : undefined
  const plat = platformOf(game.platform)

  const refresh = async () => {
    if (!selected) return
    setChecking(true); setMsg(null)
    try {
      const r = await task({ title: tr('Buscando versiones nuevas', 'Looking for new versions'), steps: [tr('Consultando el repositorio oficial', 'Querying the official repository'), tr('Leyendo la última versión', 'Reading the latest version')], minMs: 1600 }, () => api.refreshProject(selected.slug))
      setFresh({ slug, detail: r.detail })
      live.reload()
      lib.reload()
      const o = r.outcome
      // Installed and behind the latest release: ask whether to update now.
      const now = await api.installations().then((xs) => xs.find((x) => x.project === selected.slug), () => undefined)
      if (now?.updateAvailable && now.latestTag && now.state === 'ready') setAsk(now)
      setMsg(o.status === 'repo_missing' ? tr('El repositorio ya no existe.', 'The repository no longer exists.')
        : o.status === 'no_release' ? tr('El proyecto todavía no ha publicado ninguna versión.', 'The project has not published any version yet.')
        : o.events.includes('new_version') ? `${tr('Hay una versión nueva', 'A new version is available')}: ${o.tag}.`
        : `${tr('Está al día', 'Up to date')}: ${o.tag}.`)
    } catch (e) { setMsg(String(e)) } finally { setChecking(false) }
  }

  // «Actualizar» in the dialog: start downloading the new version and open the update panel,
  // where the changes are reviewed and applied (nothing is replaced before «Aplicar»).
  const acceptUpdate = () => {
    const a = ask
    setAsk(null)
    if (!a) return
    const dl = dls.items.find((d) => d.project === a.project && d.releaseTag === a.latestTag && d.state !== 'cancelled')
    if (!dl) dls.start(a.project)
    setPanel('update')
  }

  // A project added by hand from Settings can be taken off the list (while it is not installed).
  const removeManual = async () => {
    if (!selected) return
    try {
      await task({ title: `${tr('Quitando', 'Removing')} ${selected.name}`, steps: [tr('Quitando el proyecto de la lista', 'Taking the project off the list')], minMs: 1000, done: tr('Quitado', 'Removed') }, () => api.repoRemove(selected.slug))
      live.reload()
      if (projects.length > 1) setSelSlug(projects.find((p) => p.slug !== selected.slug)?.slug)
      else go({ name: 'settings' })
    } catch (e) { setMsg(String(e)) }
  }

  // Own cover: an image from the computer, for games without one (or to replace it).
  const editCover = async (reset: boolean) => {
    const path = reset ? null : await pickPath({ title: tr('Elige una imagen para la portada', 'Choose an image for the cover'), extensions: ['jpg', 'jpeg', 'png', 'webp'] })
    if (!reset && !path) return
    setCoverBusy(true); setCoverErr(null)
    try {
      const d = reset ? await api.resetGameCover(game.slug) : await api.setGameCover(game.slug, path!)
      setFresh({ slug, detail: d })
      lib.reload()
    } catch (e) { setCoverErr(String(e)) } finally { setCoverBusy(false) }
  }

  const a = selected ? preferredAsset(selected)?.asset ?? selected.windowsAsset : null
  const summary = selected ? summaryOf(selected) : null
  const req = selected?.requirementsText ? requirementsOf(selected) : null

  return (
    <main className="content page-game">
      {ask && <UpdateAsk inst={ask} onYes={acceptUpdate} onNo={() => setAsk(null)} />}
      {canGoBack && <button type="button" className="back" onClick={back} data-cancel-back><IconBack width={14} height={14} />{tr('Volver', 'Back')}</button>}

      <div className="game">
        <div className="game-side">
          <CoverArt cover={game.cover} title={game.title} platform={plat?.name} className="game-cover" />
          {isTauri && (
            <div className="cover-links">
              <button type="button" className="link" disabled={coverBusy} onClick={() => editCover(false)}>
                {coverBusy ? tr('Guardando…', 'Saving…') : game.cover ? tr('Cambiar portada', 'Change cover') : tr('Añadir portada', 'Add a cover')}
              </button>
              {game.customCover && !coverBusy && <button type="button" className="link" onClick={() => editCover(true)}>{tr('Quitar', 'Remove')}</button>}
            </div>
          )}
          {coverErr && <p className="note-line">{coverErr}</p>}
        </div>

        <div className="game-main">
          <p className="game-kicker">{plat?.name}{game.year ? ` · ${game.year}` : ''}</p>
          <h1 className="game-title">{game.title}</h1>
          {selected && (
            <p className="game-sub">
              {projects.length > 1 ? (selected.developers ? `${tr('Por', 'By')} ${selected.developers}` : selected.name) : `${selected.name}${selected.developers && selected.developers !== selected.name ? ` · ${selected.developers}` : ''}`}
              {inst && (inst.versionUnknown || inst.releaseTag) && <> · {inst.versionUnknown ? tr('versión desconocida', 'unknown version') : `${tr('versión', 'version')} ${inst.releaseTag}`}</>}
              {inst?.lastPlayedAt && <> · {tr('última partida', 'last played')} {fmtDateTime(inst.lastPlayedAt)}</>}
              {selected.funding?.length ? <> · <SupportAuthor links={selected.funding} /></> : null}
            </p>
          )}

          {projects.length > 1 && (
            <div className="versions">
              <p className="label">{tr('Hay varias versiones de este juego. Elige una:', 'There are several versions of this game. Pick one:')}</p>
              <ProjectPicker projects={projects} selected={Math.max(0, projects.indexOf(selected!))} gamePlatform={game.platform}
                onSelect={(i) => { setSelSlug(projects[i].slug); setPanel(null); setMsg(null); setErr(null) }} />
            </div>
          )}

          {selected && (
            <div className="actions main-actions">
              {inst
                ? <PlayActions inst={inst} onUpdate={() => setPanel('update')} onError={setErr} />
                : <DownloadButton project={selected} onInstall={() => setPanel('install')} onChoose={() => setPanel('pick')} />}
            </div>
          )}
          {selected?.source === 'manual' && <p className="warn">{tr('Añadido a mano desde GitHub. NATIVE HUB no lo ha revisado: no sabe si funciona, qué archivos del juego necesita ni si tu copia sirve.', 'Added by hand from GitHub. NATIVE HUB has not reviewed it: it does not know whether it works, which game files it needs or whether your copy will do.')}</p>}
          {err === 'SAVES_CONFLICT'
            ? <p className="flag-line">{tr('Las partidas de este juego han cambiado en el PC y en la Steam Deck. Elige abajo con cuál te quedas y vuelve a jugar.', 'The saves of this game changed on the PC and on the Steam Deck. Choose below which to keep and play again.')}</p>
            : err && <ErrorNote error={err} />}
          {inst && panel === 'update' && <UpdatePanel inst={inst} onClose={() => { setPanel(null); lib.reload() }} />}
          {selected && !inst && panel === 'install' && <InstallPanel slug={selected.slug} onClose={() => setPanel(null)} />}
          {selected && panel === 'pick' && <ReleasePicker slug={selected.slug} onClose={() => setPanel(null)} />}
          {inst && inst.state !== 'ready' && <Pending inst={inst} onChange={lib.reload} />}

          <Screenshots key={game.slug} ids={game.screenshots} title={game.title} />

          {inst
            ? <InstalledOptions key={inst.id} inst={inst} openSaves={err === 'SAVES_CONFLICT'} />
            : selected && (
              <>
                {selected && <Notes project={selected} platform={selected.platform} />}
                {req && <div className="need"><p className="label">{tr('Necesitas', 'You need')}</p><RichText text={req} leadBold={false} /></div>}
                {!selected.release && selected.listing !== 'library' && <p className="muted">{tr('Este proyecto todavía no ha publicado una versión que se pueda descargar.', 'This project has not published a downloadable version yet.')}</p>}
              </>
            )}

          {summary && <div className="about"><p className="label">{tr('Sobre este proyecto', 'About this project')}</p><RichText text={summary} /></div>}

          {mods.status === 'ok' && mods.data.length > 0 && (
            <section className="game-mods">
              <div className="sec-head"><h2>Mods</h2><span className="aside">{tr('de Recompendium', 'from Recompendium')} · {mods.data.length}</span></div>
              <ul className="list">{mods.data.map((m) => <ModRow key={m.slug} mod={m} />)}</ul>
            </section>
          )}
        </div>

        {selected && (
          <aside className="game-facts" aria-label={tr('Detalles', 'Details')}>
            <p className="label">{tr('Detalles', 'Details')}</p>
            <div className="fact-badges">
              <StatusBadge project={selected} />
              {selected.stars != null && <span className="badge" title={tr('Estrellas en el repositorio', 'Stars on the repository')}><IconStar className="star" />{fmtNum(selected.stars)}</span>}
              {selected.abandoned && <span className="badge is-dev"><i />{tr('Abandonado', 'Abandoned')}</span>}
            </div>
            <dl className="facts">
              {inst && <InstalledFacts inst={inst} />}
              <div><dt><IconTag />{tr('Última versión', 'Latest version')}</dt><dd>{selected.release?.tag ? <span className="chip mono">{selected.release.tag}</span> : '—'}</dd></div>
              {selected.release?.publishedAt && <div><dt><IconCalendar />{tr('Publicada', 'Published')}</dt><dd className="num">{fmtDate(selected.release.publishedAt)}</dd></div>}
              {a?.size ? <div><dt><IconDisk />{tr('Tamaño', 'Size')}</dt><dd className="num">{fmtSize(a.size, a.sizeApprox)}</dd></div> : null}
              {selected.license && <div><dt><IconLicense />{tr('Licencia', 'License')}</dt><dd><span className="chip mono">{selected.license}</span></dd></div>}
              {selected.recompendium?.updatedAt && <div><dt><IconCalendar />{tr('Ficha revisada', 'Entry updated')}</dt><dd className="num">{fmtDate(selected.recompendium.updatedAt)}</dd></div>}
            </dl>
            <div className="facts-links">
              <button type="button" className="link" onClick={() => openExternal(selected.repoUrl)}>{tr('Ver el proyecto en', 'View the project on')} {selected.repo.host === 'gitlab' ? 'GitLab' : selected.repo.host === 'codeberg' ? 'Codeberg' : 'GitHub'}<IconOut /></button>
              {selected.release && <button type="button" className="link" onClick={() => openExternal(selected.release!.url)}>{tr('Notas de la versión', 'Release notes')} {selected.release.tag}<IconOut /></button>}
              {selected.recompendium?.url && <button type="button" className="link" onClick={() => openExternal(lang === 'en' ? selected.recompendium!.url!.en : selected.recompendium!.url!.es)}>{tr('Ficha en Recompendium', 'Recompendium page')}<IconOut /></button>}
              {!live.status?.unsupported && selected.repoUrl && <button type="button" className="link" disabled={checking} onClick={refresh}>{checking ? tr('Buscando…', 'Checking…') : tr('Buscar versión nueva', 'Check for a new version')}</button>}
              {selected.source === 'manual' && !inst && <button type="button" className="link" onClick={removeManual}>{tr('Quitar de la lista', 'Remove from the list')}</button>}
              {msg && <span className="note-line">{msg}</span>}
            </div>
          </aside>
        )}
      </div>

      {selected && (
        <div className="more">
          <div className="filters" role="group" aria-label={tr('Más información', 'More information')}>
            <button type="button" aria-pressed={more === 'tech'} onClick={() => setMore(more === 'tech' ? null : 'tech')}>{tr('Detalles técnicos', 'Technical details')}</button>
            <button type="button" aria-pressed={more === 'all'} onClick={() => setMore(more === 'all' ? null : 'all')}>{tr('Todos los proyectos', 'All projects')} · {projects.length}</button>
          </div>
          {more === 'tech' && (
            <>
              <p className="muted">{kindLabel[selected.kind]}{selected.toolchain ? ` · ${selected.toolchain}` : ''}{selected.checkedAt ? ` · ${tr('comprobado el', 'checked on')} ${fmtDateTime(selected.checkedAt)}` : ''}</p>
              <CompatSheet project={selected} />
            </>
          )}
          {more === 'all' && (
            <table className="table">
              <thead>
                <tr><th>{tr('Proyecto', 'Project')}</th><th>{tr('Estado', 'Status')}</th><th>{tr('Última versión', 'Latest version')}</th><th>{tr('Último cambio', 'Last change')}</th><th className="r">{tr('Estrellas', 'Stars')}</th></tr>
              </thead>
              <tbody>
                {projects.map((p) => (
                  <tr key={p.slug}>
                    <td><button type="button" className="link" onClick={() => setSelSlug(p.slug)}>{p.name}</button>{p.developers && <span className="muted"> · {p.developers}</span>}</td>
                    <td><Playable project={p} />{p.abandoned && <span className="muted">{tr(' · abandonado', ' · abandoned')}</span>}</td>
                    <td>{p.release ? <><span className="mono">{p.release.tag}</span> <span className="muted num">· {fmtDate(p.release.publishedAt)}</span></> : <span className="tbd">—</span>}</td>
                    <td className="num">{fmtDate(p.pushedAt) ?? <span className="tbd">—</span>}</td>
                    <td className="r num">{p.stars != null ? fmtNum(p.stars) : <span className="tbd">—</span>}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </div>
      )}
    </main>
  )
}
