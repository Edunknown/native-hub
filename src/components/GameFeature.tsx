import { useDownloads } from '../app/downloads'
import { useLibrary } from '../app/library'
import { CoverImage } from './CoverImage'
import { api as liveApi } from '../lib/api'
import { useCatalog } from '../app/catalog'
import { useNav } from '../app/nav'
import { IconDownload } from '../app/icons'
import { fmtDate, fmtSize, originalFilesLabel, statusLabel } from '../lib/format'
import type { AdapterTest, Game, Project } from '../lib/types'
import { lang, tr } from '../lib/i18n'
import { ErrorNote } from './ErrorNote'
import { installableHere, isLinux, isMac, macArchLabel, macAsset, preferredAsset, windowsOnlyOnMac } from '../lib/platform'

function initials(title: string) {
  const words = title.replace(/^The Legend of Zelda:\s*/i, '').split(/[\s:]+/).filter((w) => /^[\p{Lu}0-9]/u.test(w))
  return words.slice(0, 2).map((w) => w[0]).join('').toUpperCase() || title.slice(0, 2).toUpperCase()
}

/** Portada de IGDB sobre la portada tipográfica, que queda debajo si la imagen no carga. */
export function Cover({ game }: { game: Game }) {
  const { platformOf } = useCatalog()
  return (
    <div className="cover" aria-hidden="true">
      <span className="plat">{platformOf(game.platform)?.name}{game.year ? ` · ${game.year}` : ''}</span>
      <span className="glyph">{initials(game.title)}</span>
      <span className="cap">{game.cover ? tr('Cargando portada…', 'Loading cover…') : tr('Sin portada', 'No cover')}</span>
      <CoverImage id={game.cover} size="big" className="cover-img" />
    </div>
  )
}

const SYSTEM_NAMES: Record<string, string> = { windows: 'Windows', linux: 'Linux', macos: 'macOS' }

const tbd = <dd className="tbd">{tr('por verificar', 'to be verified')}</dd>
function Bool({ v }: { v: boolean | null | undefined }) {
  if (v == null) return tbd
  return <dd className={v ? 'yes' : undefined}>{v ? tr('Sí', 'Yes') : 'No'}</dd>
}

/** Most relevant test: the newest if it found problems, otherwise the newest played, otherwise the newest install. */
function bestTest(project: Project): AdapterTest | null {
  const tests = [...(project.adapter?.tested ?? [])].sort((a, b) => b.date.localeCompare(a.date))
  if (tests[0]?.status === 'issues') return tests[0]
  return tests.find((t) => t.status === 'played')
    ?? tests.find((t) => t.status === 'install')
    ?? null
}

function TestStatus({ project }: { project: Project }) {
  const t = bestTest(project)
  if (!project.adapter) return <dd className="tbd">{tr('Sin adaptador revisado', 'No reviewed adapter')}</dd>
  if (!t) return <dd className="tbd">{tr('Sin probar todavía', 'Not tested yet')}</dd>
  const notes = lang === 'en' ? (t.notesEn ?? t.notes) : t.notes
  const label = t.status === 'played'
    ? tr('Jugado', 'Played')
    : t.status === 'install' ? tr('Se instala y arranca su ejecutable', 'Installs, executable found') : tr('Con problemas', 'Has problems')
  return (
    <dd className={t.status === 'issues' ? 'err' : t.status === 'played' ? 'yes' : undefined} title={notes ?? undefined}>
      {label} <span className="mono">{t.version}</span> <span className="muted num">· {fmtDate(t.date)}</span>
    </dd>
  )
}

function WindowsTested({ project }: { project: Project }) {
  const played = (project.adapter?.tested ?? []).filter((t) => t.status === 'played' && (t.os === 'win10' || t.os === 'win11'))
  if (!played.length) return tbd
  const oses = [...new Set(played.map((t) => (t.os === 'win10' ? 'Windows 10' : 'Windows 11')))].sort().join(', ')
  return <dd className="yes">{tr('Probado en', 'Tested on')} {oses}</dd>
}

/** Steam Deck row: the most relevant test made on a Steam Deck (os "steam-deck"). */
function SteamDeckTested({ project }: { project: Project }) {
  const tests = (project.adapter?.tested ?? []).filter((t) => t.os === 'steam-deck').sort((a, b) => b.date.localeCompare(a.date))
  const t = tests[0]?.status === 'issues' ? tests[0] : (tests.find((x) => x.status === 'played') ?? tests[0])
  if (!t) return <dd className="tbd">{tr('Sin probar', 'Not tested')}</dd>
  const how = t.runner === 'proton' ? `${tr('con Proton', 'with Proton')}${t.proton ? ` (${t.proton})` : ''}` : tr('versión Linux nativa', 'native Linux build')
  const notes = lang === 'en' ? (t.notesEn ?? t.notes) : t.notes
  const label = t.status === 'issues' ? tr('Probado, con problemas', 'Tested, with problems') : t.status === 'played' ? tr('Probado y jugado', 'Tested and played') : tr('Se instala y arranca', 'Installs and starts')
  return (
    <dd className={t.status === 'issues' ? 'err' : t.status === 'played' ? 'yes' : undefined} title={notes ?? undefined}>
      {label} · {how} <span className="mono">{t.version}</span> <span className="muted num">· {fmtDate(t.date)}</span>
    </dd>
  )
}

export function CompatSheet({ project }: { project: Project }) {
  const r = project.release
  const req = project.requirements
  const a = project.windowsAsset
  return (
    <dl className="compat" aria-label={tr('Ficha de compatibilidad', 'Compatibility sheet')}>
      <div><dt>{tr('Ejecutable Windows', 'Windows executable')}</dt><Bool v={project.hasWindowsExecutable} /></div>
      <div><dt>{tr('Versión para Linux', 'Linux build')}</dt>{project.release ? <Bool v={Boolean(project.linuxAsset)} /> : tbd}</div>
      <div><dt>{tr('Versión para macOS', 'macOS build')}</dt>{project.release ? <Bool v={Boolean(project.macosAsset || project.macosIntelAsset)} /> : tbd}</div>
      <div><dt>{tr('Release oficial', 'Official release')}</dt>{project.checkedAt == null ? tbd : r ? <dd className="yes">GitHub Releases</dd> : <dd>{tr('No publicada', 'Not published')}</dd>}</div>
      <div><dt>{tr('Última versión', 'Latest version')}</dt>{r ? <dd className="mono">{r.tag}</dd> : <dd className="tbd">—</dd>}</div>
      <div><dt>{tr('Publicada', 'Published')}</dt>{r?.publishedAt ? <dd className="num">{fmtDate(r.publishedAt)}</dd> : <dd className="tbd">—</dd>}</div>
      <div><dt>{tr('Archivos originales', 'Original files')}</dt>{req?.originalFiles ? <dd>{originalFilesLabel(req.originalFiles)}</dd> : project.requirementsText ? <dd>{tr('Sí, ver requisitos', 'Yes, see requirements')}</dd> : tbd}</div>
      <div><dt>{tr('Archivos extraídos', 'Extracted files')}</dt><Bool v={req?.extractedFiles} /></div>
      <div><dt>{tr('Claves', 'Keys')}</dt><Bool v={req?.keys} /></div>
      <div><dt>{tr('Compilación manual', 'Manual build')}</dt><Bool v={req?.manualBuild} /></div>
      <div><dt>Windows 10 / 11</dt><WindowsTested project={project} /></div>
      <div className="wide"><dt>Steam Deck</dt><SteamDeckTested project={project} /></div>
      <div className="wide"><dt>{tr('Prueba de NATIVE HUB', 'NATIVE HUB test')}</dt><TestStatus project={project} /></div>
      <div><dt>{tr('Estado', 'Status')}</dt><dd>{statusLabel[project.devStatus] ?? '—'}{project.abandoned ? tr(' · abandonado', ' · abandoned') : ''}</dd></div>
      <div><dt>{tr('Archivo Windows', 'Windows file')}</dt>{a ? <dd className="mono" title={a.name}>{a.name}</dd> : <dd className="tbd">{tr('ninguno', 'none')}</dd>}</div>
      {isMac() && <MacFile project={project} />}
      {isLinux() && <div><dt>{tr('Archivo Linux', 'Linux file')}</dt>{project.linuxAsset ? <dd className="mono" title={project.linuxAsset.name}>{project.linuxAsset.name}</dd> : <dd className="tbd">{tr('ninguno: se usará la de Windows con Proton', 'none: the Windows build opens with Proton')}</dd>}</div>}
      <div><dt>{tr('Tamaño', 'Size')}</dt>{a?.size ? <dd className="num">{fmtSize(a.size, a.sizeApprox)}</dd> : <dd className="tbd">—</dd>}</div>
      <div><dt>{tr('SHA-256 publicado', 'SHA-256 published')}</dt>{a ? <Bool v={Boolean(a.sha256)} /> : <dd className="tbd">—</dd>}</div>
      <div><dt>{tr('Licencia', 'License')}</dt>{project.license ? <dd className="mono">{project.license}</dd> : tbd}</div>
      {project.recompendium?.systems?.length ? <div className="wide"><dt>{tr('Sistemas según Recompendium', 'Systems according to Recompendium')}</dt><dd>{project.recompendium.systems.map((s) => SYSTEM_NAMES[s] ?? s).join(' · ')}</dd></div> : null}
    </dl>
  )
}

/** The macOS file used on this Mac, and how it runs (Apple Silicon, Intel, Rosetta 2). */
function MacFile({ project }: { project: Project }) {
  const m = macAsset(project)
  const other = project.macosAsset ?? project.macosIntelAsset
  const arch = macArchLabel(m)
  if (m) return <div><dt>{tr('Archivo macOS', 'macOS file')}</dt><dd className="mono" title={m.name}>{m.name}{arch ? <span className="muted"> · {arch}</span> : null}</dd></div>
  return (
    <div><dt>{tr('Archivo macOS', 'macOS file')}</dt><dd className="tbd">{other
      ? tr('ninguno para este Mac: solo hay versión para Apple Silicon', 'none for this Mac: there is only an Apple Silicon build')
      : tr('ninguno: un Mac no puede abrir la versión de Windows', 'none: a Mac cannot open the Windows build')}</dd></div>
  )
}

/** Descargar el ejecutable Windows de la release oficial (fase 4). */
export function DownloadButton({ project, onInstall, onChoose }: { project: Project; onInstall: () => void; onChoose: () => void }) {
  const { items, progress, start, error, available, autoInstall, fallback } = useDownloads()
  const { go } = useNav()
  const lib = useLibrary()
  const inst = lib.byProject(project.slug)
  if (inst) {
    return (
      <>
        {inst.state === 'ready' && lib.isRunning(inst.id)
          ? <span className="yes">{tr('En marcha', 'Running')}</span>
          : inst.state === 'ready'
          ? <button type="button" className="btn-primary" onClick={() => liveApi.launch(inst.id)}>{tr('Ejecutar', 'Launch')}</button>
          : <button type="button" className="btn-line" onClick={() => go({ name: 'library' })}>{tr('Terminar la instalación', 'Finish installing')}</button>}
        <button type="button" className="link" onClick={() => go({ name: 'library' })}>{tr('En la biblioteca', 'In your library')}{inst.updateAvailable ? tr(' · actualización disponible', ' · update available') : ''}</button>
      </>
    )
  }
  const auto = autoInstall[project.slug]
  const fellBack = fallback[project.slug]
  if (auto?.phase === 'started') {
    return (
      <>
        <button type="button" className="btn-line" disabled>{auto.archive === false ? tr('Instalando…', 'Installing…') : tr('Descomprimiendo e instalando…', 'Unpacking and installing…')}</button>
        <span className="note-line">{auto.archive === false ? tr('Se añade a tu carpeta de juegos y a la biblioteca. Nada se ejecuta sin que lo pidas.', 'It is added to your games folder and your library. Nothing runs unless you ask.') : tr('El archivo se descomprime en tu carpeta de juegos y después se borra.', 'The archive is unpacked into your games folder and then deleted.')}</span>
      </>
    )
  }
  const mine = items.filter((d) => d.project === project.slug && d.state !== 'cancelled')
  const preferred = preferredAsset(project)
  const dl = mine.find((d) => d.state === 'running' || d.state === 'queued') ?? mine.find((d) => d.state === 'done') ?? mine.find((d) => d.url === preferred?.asset.url)
  const choose = available && project.repoUrl && !project.takedown
    ? <button type="button" className="link" onClick={onChoose}>{tr('Elegir versión y archivo…', 'Choose version and file…')}</button>
    : null
  if (!installableHere(project) && !(dl && dl.state === 'done')) {
    return (
      <>
        <button type="button" className="btn-primary" disabled><IconDownload width={16} height={16} strokeWidth={2.2} />{windowsOnlyOnMac(project) ? tr('No hay versión para Mac', 'No Mac build') : tr('Todavía no se puede descargar', 'Not downloadable yet')}</button>
        {choose}
      </>
    )
  }
  if (!available) {
    return <button type="button" className="btn-primary" disabled title={tr('Solo en la app de escritorio', 'Desktop app only')}><IconDownload width={16} height={16} strokeWidth={2.2} />{tr('Descargar', 'Download')}</button>
  }
  if (dl && (dl.state === 'running' || dl.state === 'queued')) {
    const p = progress[dl.id]
    const total = p?.total ?? dl.total
    const pct = total ? Math.round(((p?.done ?? dl.done) / total) * 100) : null
    const button = (
      <button type="button" className="btn-line" onClick={() => go({ name: 'downloads' })}>
        {dl.state === 'queued' ? tr('En cola…', 'Queued…') : `${tr('Descargando', 'Downloading')}${pct != null ? ` ${pct} %` : '…'}`}
      </button>
    )
    return fellBack
      ? <>{button}<span className="note-line">{tr('El .exe no se pudo descargar. Probando con el ZIP de la misma versión', 'The .exe could not be downloaded. Trying the ZIP of the same version')}: <span className="mono">{fellBack}</span></span></>
      : button
  }
  if (dl && dl.state === 'done') {
    return (
      <>
        <button type="button" className="btn-primary" onClick={onInstall}>{tr('Instalar…', 'Install…')}</button>
        {auto?.phase === 'failed' && <span className="note-line err">{tr('No se pudo instalar solo', 'Could not install on its own')}: {auto.error}</span>}
        <span className="note-line"><span className="yes">{tr('Descargado', 'Downloaded')} {dl.assetName ?? ''} {dl.releaseTag ?? ''}</span>{dl.verified ? tr(' · SHA-256 comprobado', ' · SHA-256 verified') : ''}</span>
        {choose}
      </>
    )
  }
  return (
    <>
      <button type="button" className="btn-primary" onClick={() => start(project.slug)}>
        <IconDownload width={16} height={16} strokeWidth={2.2} />
        {dl?.state === 'paused' ? tr('Reanudar descarga', 'Resume download') : tr('Descargar', 'Download')}
        {preferred?.asset.size ? <span className="btn-sub">{fmtSize(preferred.asset.size, preferred.asset.sizeApprox)}</span> : null}
      </button>
      {choose}
      {dl?.state === 'failed' && <span className="note-line err">{dl.error?.startsWith('ANTIVIRUS: ') ? tr('La última descarga la bloqueó el antivirus. Mira Descargas para más detalles.', 'Your antivirus blocked the last download. See Downloads for details.') : `${tr('La última descarga falló', 'The last download failed')}: ${dl.error ?? ''}`}</span>}
      {error && <ErrorNote error={error} />}
    </>
  )
}

export function ProjectPicker({ projects, selected, onSelect, gamePlatform }: {
  projects: Project[]; selected: number; onSelect: (i: number) => void
  /** Consola del juego: un proyecto que parte de otra versión (p. ej. la de 3DS) la muestra. */
  gamePlatform?: string
}) {
  const { platformOf } = useCatalog()
  return (
    <div className="picker" role="radiogroup" aria-label={tr('Implementación', 'Implementation')}>
      {projects.map((p, i) => (
        <button key={p.slug} type="button" className="pick" role="radio" aria-checked={i === selected} onClick={() => onSelect(i)}>
          <span className="dot" />
          <span className="pick-main">
            <span className="name">{p.name}</span>
            {p.developers && <span className="by">{p.developers}</span>}
            {gamePlatform && p.platform !== gamePlatform && (() => {
              const short = platformOf(p.platform)?.short ?? p.platform
              return <span className="by">{tr(`· versión de ${short}`, `· ${short} version`)}</span>
            })()}
            {p.forkOf && <span className="by">· fork</span>}
          </span>
          <span className="kind">
            <Playable project={p} />
          </span>
        </button>
      ))}
    </div>
  )
}

export function Notes({ project, platform }: { project: Project; platform: string }) {
  const notes: string[] = []
  if (project.takedown) notes.push(tr('Retirado por una reclamación de derechos (DMCA). Se muestra como referencia, no se puede instalar.', 'Taken down after a copyright claim (DMCA). Shown for reference; it cannot be installed.'))
  if (project.noLink) notes.push(tr('Recompendium no enlaza este repositorio (por ejemplo, proyectos de Switch 2 que todavía no cumplen su regla). Se muestra como referencia y no aparece en la biblioteca instalable.', 'Recompendium does not link this repository (for example, Switch 2 projects that do not meet its rule yet). Shown for reference; it is not in the installable library.'))
  if (project.repoExists === false) notes.push(tr('El repositorio ya no está disponible en GitHub.', 'The repository is no longer available on GitHub.'))
  if (project.repoMovedFrom) notes.push(`${tr('El repositorio se ha movido desde', 'The repository moved from')} ${project.repoMovedFrom}.`)
  if (project.forkOf) notes.push(`${tr('Fork de', 'Fork of')} ${project.forkOf}.`)
  if (platform === 'switch2')
    notes.push(tr('Proyecto de Switch 2: juego comercial reciente, ecosistema con muchos forks y riesgo legal y de seguridad alto. Revisa el repositorio antes de descargar nada.', 'Switch 2 project: a recent commercial game, an ecosystem with many forks and high legal and security risk. Review the repository before downloading anything.'))
  if (project.tags.includes('ai-assisted')) notes.push(tr('Según su documentación, se desarrolla con ayuda de IA.', 'According to its documentation, it is developed with AI assistance.'))
  if (!notes.length) return null
  return <ul className="notes">{notes.map((n) => <li key={n}>{n}</li>)}</ul>
}

/** Whether a project can be played here, in plain words. */
/** Estado del proyecto como insignia (panel de detalles de la ficha). */
export function StatusBadge({ project: p }: { project: Project }) {
  if (p.takedown) return <span className="badge is-off"><i />{tr('Retirado', 'Taken down')}</span>
  if (installableHere(p)) return <span className="badge is-ok"><i />{tr('Se puede jugar', 'Playable')}</span>
  if (windowsOnlyOnMac(p)) return <span className="badge is-dev"><i />{tr('Sin versión para Mac', 'No Mac build')}</span>
  return <span className="badge is-dev"><i />{tr('En desarrollo', 'In development')}</span>
}

export function Playable({ project: p }: { project: Project }) {
  if (p.takedown) return <span className="muted">{tr('Retirado', 'Taken down')}</span>
  if (installableHere(p)) return <span className="yes-plain">{tr('Se puede jugar', 'Playable')}</span>
  if (windowsOnlyOnMac(p)) return <span className="muted">{tr('Sin versión para Mac', 'No Mac build')}</span>
  return <span className="muted">{tr('En desarrollo', 'In development')}</span>
}
