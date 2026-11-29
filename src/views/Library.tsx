import { useState } from 'react'
import { useLibrary } from '../app/library'
import { useTask } from '../app/task'
import { useNav } from '../app/nav'
import { useCatalog } from '../app/catalog'
import { UserFileChecker } from '../components/Install'
import { api, isTauri, pickPath } from '../lib/api'
import { fmtDateTime } from '../lib/format'
import type { Installation } from '../lib/types'
import { ConsoleIcon } from '../components/ConsoleIcon'
import { CoverImage } from '../components/CoverImage'
import { UpdatePanel } from '../components/UpdatePanel'
import { tr } from '../lib/i18n'
import { ErrorNote } from '../components/ErrorNote'
import { ImportPanel } from '../components/ImportPanel'
import type { ImportPreview } from '../lib/types'
import { isLinux, platform } from '../lib/platform'
import { ProtonSelect, useProtonStatus } from '../components/ProtonPicker'
import { AddToSteam } from '../components/AddToSteam'
import { SendToDeck } from '../components/SendToDeck'
import { SavesRow } from '../components/Saves'

/** File filter of the executable picker: .exe on Windows; anything on Linux (AppImage, binary, script or .exe). */
const exeExtensions = () => (isLinux() ? undefined : ['exe'])

/** On Linux, a Windows game opens with Proton: its build and its prefix. */
function ProtonRow({ inst, onChange }: { inst: Installation; onChange: () => void }) {
  const [status] = useProtonStatus()
  const [err, setErr] = useState<string | null>(null)
  if (!status) return null
  return (
    <div className="note-line">
      {tr('Se abre con', 'Opens with')}{' '}
      {status.protons.length || status.wine
        ? <ProtonSelect status={status} value={inst.config.proton ?? null} inheritLabel={`${tr('lo elegido en Ajustes', 'the Settings choice')}${status.runner ? ` (${status.runner.label})` : ''}`}
            onChange={(v) => { setErr(null); api.setInstallationProton(inst.id, v).then(onChange, (e) => setErr(String(e))) }} />
        : <span className="err">{tr('Proton no está instalado', 'Proton is not installed')}</span>}
      {' · '}<button type="button" className="link" onClick={() => api.openPrefix(inst.id).catch((e) => setErr(String(e)))}>{tr('Abrir el prefijo (unidad C:)', 'Open the prefix (C: drive)')}</button>
      {err && <ErrorNote error={err} />}
    </div>
  )
}

function Pending({ inst, onChange }: { inst: Installation; onChange: () => void }) {
  const task = useTask()
  const [confirmInstaller, setConfirmInstaller] = useState(false)
  const [err, setErr] = useState<string | null>(null)
  const choose = async (path?: string) => {
    setErr(null)
    const p = path ?? await pickPath({ title: tr('Elige el ejecutable del juego', 'Choose the game executable'), extensions: exeExtensions(), defaultPath: inst.installDir })
    if (!p) return
    try {
      await task({ title: tr('Guardando el ejecutable', 'Saving the executable'), steps: [tr('Comprobando el ejecutable', 'Checking the executable'), tr('Guardándolo en la instalación', 'Saving it to the install')], minMs: 1000 }, () => api.setExecutable(inst.id, p))
      onChange()
    } catch (e) { setErr(String(e)) }
  }
  const pending = inst.config.pending
  return (
    <div className="pending">
      {pending === 'choose_exe' && (
        <>
          <p>{tr('Hay varios ejecutables. Elige cuál abre el juego:', 'There are several executables. Choose the one that opens the game:')}</p>
          <ul className="exe-list">
            {(inst.config.candidates ?? []).map((c) => (
              <li key={c}><button type="button" className="link mono" onClick={() => choose(c)}>{c.slice(inst.installDir.length + 1)}</button></li>
            ))}
          </ul>
        </>
      )}
      {pending === 'no_exe' && <p>{isLinux() ? tr('No he encontrado ningún ejecutable dentro del archivo. Ábrelo en la carpeta y elige el ejecutable a mano.', 'No executable was found inside the file. Open it in the folder and choose the executable by hand.') : tr('No he encontrado ningún .exe dentro del archivo. Ábrelo en la carpeta y elige el ejecutable a mano.', 'No .exe was found inside the file. Open it in the folder and choose the executable by hand.')}</p>}
      {pending === 'manual_extract' && <p>{tr('Este formato no se extrae automáticamente. Descomprímelo en la carpeta del juego y después elige el ejecutable.', 'This format is not extracted automatically. Unpack it into the game folder and then choose the executable.')}</p>}
      {pending === 'run_installer' && (
        <>
          <p>{tr('Es un instalador. Cuando lo abras, se ejecutará el programa de instalación del propio proyecto. Al terminar, elige el ejecutable que haya instalado.', 'It is an installer. Opening it runs the project\'s own setup program. When it finishes, choose the executable it installed.')}{isLinux() && ` ${tr('En Linux se abre con Proton, en el prefijo del juego: el programa quedará dentro de su unidad C: (pfx/drive_c).', 'On Linux it opens with Proton, in the game prefix: the program ends up inside its C: drive (pfx/drive_c).')}`}</p>
          {!confirmInstaller ? (
            <button type="button" className="btn-line" onClick={() => setConfirmInstaller(true)}>{tr('Abrir el instalador…', 'Run the installer…')}</button>
          ) : (
            <span className="cand-actions">
              <span>{tr('¿Abrir el instalador descargado de la release oficial?', 'Run the installer downloaded from the official release?')}</span>
              <button type="button" className="btn-primary" onClick={() => api.runInstaller(inst.id).then(() => setConfirmInstaller(false), (e) => setErr(String(e)))}>{tr('Sí, abrirlo', 'Yes, run it')}</button>
              <button type="button" className="link" onClick={() => setConfirmInstaller(false)}>No</button>
            </span>
          )}
        </>
      )}
      <div className="actions">
        <button type="button" className="btn-line" onClick={() => choose()}>{tr('Elegir ejecutable…', 'Choose executable…')}</button>
        <button type="button" className="link" onClick={() => api.openInstallFolder(inst.id)}>{tr('Abrir carpeta', 'Open folder')}</button>
      </div>
      {err && <ErrorNote error={err} />}
    </div>
  )
}

const isWindowsGame = (inst: Installation) => inst.config.assetOs === 'windows' || (!inst.config.assetOs && (inst.executablePath ?? '').toLowerCase().endsWith('.exe'))

function InstallationRow({ inst }: { inst: Installation }) {
  const lib = useLibrary()
  const task = useTask()
  const { go } = useNav()
  const { platformOf } = useCatalog()
  const [open, setOpen] = useState(false)
  const [updating, setUpdating] = useState(false)
  const [confirm, setConfirm] = useState(false)
  const [err, setErr] = useState<string | null>(null)
  const p = inst.projectData
  const act = (fn: () => Promise<unknown>) => () => { setErr(null); fn().then(lib.reload, (e) => setErr(String(e))) }
  const rules = p?.adapter?.userFiles ?? []

  return (
    <li className="inst">
      <div className="inst-icon"><ConsoleIcon slug={p?.platform ?? 'other'} size={42} /><CoverImage id={p?.cover} size="small" className="inst-cover" /></div>
      <div className="inst-main">
        <div>
          <span className="game">{p?.gameTitle ?? inst.project}</span>
          <span className="muted"> · {p?.name}</span>
          <span className="mono muted"> · {inst.versionUnknown ? tr('versión desconocida', 'unknown version') : inst.releaseTag}</span>
          {inst.updateAvailable && <span className="flag"> {inst.latestTag} {tr('disponible', 'available')}</span>}
        </div>
        <div className="mono muted ellipsis-wide" title={inst.installDir}>{inst.installDir}</div>
        <div className="note-line">
          {platformOf(p?.platform ?? '')?.name} · {tr('instalado el', 'installed')} {fmtDateTime(inst.installedAt)}
          {inst.lastPlayedAt && <> · {tr('última vez', 'last played')} {fmtDateTime(inst.lastPlayedAt)}</>}
        </div>
        {inst.state !== 'ready' && <Pending inst={inst} onChange={lib.reload} />}
        {open && (
          <div className="inst-more">
            {inst.config.imported && <p className="note-line">{inst.config.imported.mode === 'in_place' ? tr('Añadido desde su carpeta, sin moverlo', 'Added from its own folder, without moving it') : `${tr('Importado desde', 'Imported from')} ${inst.config.imported.from}`} · {fmtDateTime(inst.config.imported.at)}</p>}
            {inst.config.imported?.leftover && <p className="note-line">{inst.config.imported.leftover}</p>}
            {inst.executablePath && <p className="note-line">{tr('Ejecutable', 'Executable')}: <span className="mono">{inst.executablePath}</span></p>}
            {isLinux() && isWindowsGame(inst) && <ProtonRow inst={inst} onChange={lib.reload} />}
            {isLinux() && isTauri && inst.state === 'ready' && (
              <p className="note-line">
                <AddToSteam installation={inst.id} />{' '}
                {tr('Lo añade como juego que no es de Steam, con portada, cabecera, fondo e icono, para abrirlo desde el modo Juego.', 'Adds it as a non-Steam game, with cover, header, background and icon, to open it from game mode.')}
              </p>
            )}
            {inst.state === 'ready' && !platform.steamDeck && <SendToDeck installation={inst.id} />}
            {inst.state === 'ready' && <SavesRow installation={inst.id} />}
            {rules.map((r) => <UserFileChecker key={r.key} slug={inst.project} rule={r} installation={inst.id} />)}
            {inst.config.updateBackup && (
              <p className="note-line">
                {tr('Actualizado de', 'Updated from')} {inst.config.updateBackup.fromTag} {tr('a', 'to')} {inst.config.updateBackup.toTag}.{' '}
                <button type="button" className="link" onClick={act(() => task({ title: `${tr('Deshaciendo la actualización de', 'Undoing the update of')} ${p?.name ?? ''}`, steps: [tr('Restaurando los archivos anteriores', 'Restoring the previous files'), tr('Quitando los archivos nuevos', 'Removing the new files'), tr('Actualizando la biblioteca', 'Updating the library')], minMs: 2200, done: `${tr('Vuelve a estar en', 'Back on')} ${inst.config.updateBackup?.fromTag}` }, () => api.updateRollback(inst.id)))}>{tr('Deshacer la actualización', 'Undo the update')}</button>
              </p>
            )}
          </div>
        )}
        {updating && <UpdatePanel inst={inst} onClose={() => { setUpdating(false); lib.reload() }} />}
        {confirm && (
          <div className="pending">
            <p>{tr('¿Desinstalar', 'Uninstall')} {p?.name}? {tr('Se borrará la carpeta', 'This deletes the folder')} <span className="mono">{inst.installDir}</span>, <strong>{tr('incluidas las partidas guardadas y la configuración que el juego tenga dentro', 'including any saves and settings the game keeps inside it')}</strong>.{isLinux() && isWindowsGame(inst) ? ` ${tr('Su prefijo de Proton se conserva.', 'Its Proton prefix is kept.')}` : ''} {tr('No se puede deshacer.', 'This cannot be undone.')}</p>
            <span className="cand-actions">
              <button type="button" className="btn-line err" onClick={act(() => task({ title: `${tr('Desinstalando', 'Uninstalling')} ${p?.name ?? ''}`, steps: [tr('Cerrando la instalación', 'Closing the install'), tr('Borrando los archivos del juego', 'Deleting the game files'), tr('Actualizando la biblioteca', 'Updating the library')], minMs: 2400, done: tr('Desinstalado', 'Uninstalled') }, () => api.uninstall(inst.id, true)))}>{tr('Sí, borrar la carpeta', 'Yes, delete the folder')}</button>
              <button type="button" className="link" onClick={act(() => task({ title: `${tr('Quitando', 'Removing')} ${p?.name ?? ''} ${tr('de la biblioteca', 'from the library')}`, steps: [tr('Quitando la instalación de la biblioteca', 'Removing the install from the library')], minMs: 1000 }, () => api.uninstall(inst.id, false)))}>{tr('Quitar de la biblioteca sin borrar archivos', 'Remove from library without deleting files')}</button>
              <button type="button" className="link" onClick={() => setConfirm(false)}>{tr('Cancelar', 'Cancel')}</button>
            </span>
          </div>
        )}
        {err && <ErrorNote error={err} />}
      </div>
      <div className="inst-end">
        {inst.state === 'ready' && lib.isRunning(inst.id)
          ? <span className="yes">{tr('En marcha', 'Running')}</span>
          : inst.state === 'ready'
          ? <button type="button" className="btn-primary" onClick={() => { setErr(null); api.launch(inst.id).then(lib.reload, (e) => { if (String(e).includes('SAVES_CONFLICT')) { setOpen(true); setErr(tr('Las partidas de este juego han cambiado en el PC y en la Steam Deck. Elige abajo con cuál te quedas y vuelve a ejecutarlo.', 'The saves of this game changed on the PC and on the Steam Deck. Choose below which to keep and launch it again.')) } else setErr(String(e)) }) }}>{tr('Ejecutar', 'Launch')}</button>
          : <span className="muted">{tr('Falta un paso', 'One step left')}</span>}
        {inst.updateAvailable && !updating && (
          <button type="button" className="btn-line" onClick={() => setUpdating(true)}>{tr('Actualizar a', 'Update to')} {inst.latestTag}</button>
        )}
        {inst.versionUnknown && inst.latestTag && !updating && (
          <button type="button" className="link" title={tr('No se sabe qué versión tienes: se descarga la última y se conservan tus partidas y tu configuración.', 'The installed version is unknown: the latest is downloaded and your saves and settings are kept.')} onClick={() => setUpdating(true)}>{tr('Pasar a', 'Move to')} {inst.latestTag}</button>
        )}
        <span className="dl-actions">
          <button type="button" className="link" onClick={() => api.openInstallFolder(inst.id)}>{tr('Carpeta', 'Folder')}</button>
          {inst.state === 'ready' && (
            <button type="button" className="link" onClick={act(async () => {
              const path = await pickPath({ title: tr('Cambiar ejecutable', 'Change executable'), extensions: exeExtensions(), defaultPath: inst.installDir })
              if (path) await task({ title: tr('Cambiando el ejecutable', 'Changing the executable'), steps: [tr('Comprobando el ejecutable', 'Checking the executable'), tr('Guardándolo en la instalación', 'Saving it to the install')], minMs: 1000 }, () => api.setExecutable(inst.id, path))
            })}>{tr('Cambiar ejecutable', 'Change executable')}</button>
          )}
          <button type="button" className="link" onClick={() => setOpen(!open)}>{open ? tr('Menos', 'Less') : tr('Más', 'More')}</button>
          {p && <button type="button" className="link" onClick={() => go({ name: 'game', slug: p.game, project: p.slug })}>{tr('Ficha', 'Page')}</button>}
          <button type="button" className="link" onClick={() => setConfirm(true)}>{tr('Desinstalar', 'Uninstall')}</button>
        </span>
      </div>
    </li>
  )
}

function ImportButton({ onPreview }: { onPreview: (p: ImportPreview) => void }) {
  const task = useTask()
  const [err, setErr] = useState<string | null>(null)
  const start = async () => {
    setErr(null)
    const path = await pickPath({ directory: true, title: tr('Elige la carpeta del juego que ya tenías instalado', 'Choose the folder of the game you already had installed') })
    if (!path) return
    try {
      const p = await task({ title: tr('Mirando la carpeta', 'Looking at the folder'), steps: [tr('Contando los archivos', 'Counting the files'), tr('Buscando ejecutables', 'Finding executables'), tr('Buscando el proyecto en el catálogo', 'Finding the project in the catalog')], minMs: 1200 }, () => api.importPreview(path))
      onPreview(p)
    } catch (e) { setErr(String(e)) }
  }
  return (
    <div className="inst-end">
      <button type="button" className="btn-line" onClick={start}>{tr('Importar una carpeta…', 'Import a folder…')}</button>
      {err && <ErrorNote error={err} />}
    </div>
  )
}

export function Library() {
  const { items } = useLibrary()
  const { go } = useNav()
  const [preview, setPreview] = useState<ImportPreview | null>(null)
  return (
    <main className="content tight">
      <div className="library-head">
        <div>
          <div className="eyebrow">{tr('Biblioteca', 'Library')}</div>
          <h1 className="page-title">{tr('Tus proyectos instalados', 'Your installed projects')}</h1>
          <p className="page-lede">{tr('Solo lo que está en tu PC. Cada juego vive en su propia carpeta; ejecutarlo es siempre una acción tuya.', 'Only what is on your PC. Each game lives in its own folder; launching it is always your call.')}</p>
        </div>
        {isTauri && !preview && <ImportButton onPreview={setPreview} />}
      </div>
      {preview && <ImportPanel key={preview.source} preview={preview} onClose={() => setPreview(null)} />}
      {!isTauri ? (
        <p className="empty">{tr('La biblioteca solo funciona en la app de escritorio.', 'The library only works in the desktop app.')}</p>
      ) : items.length === 0 ? (
        <p className="empty">{tr('Todavía no hay nada instalado. Busca un juego y descárgalo desde su ficha (si es un ZIP, se instala solo), o importa uno que ya tuvieras en otra carpeta.', 'Nothing installed yet. Find a game and download it from its page (a ZIP installs on its own), or import one you already had in another folder.')} <button type="button" className="link" onClick={() => go({ name: 'discover' })}>{tr('Ir al catálogo', 'Go to the catalog')}</button></p>
      ) : (
        <ul className="list">{items.map((i) => <InstallationRow key={i.id} inst={i} />)}</ul>
      )}
    </main>
  )
}
