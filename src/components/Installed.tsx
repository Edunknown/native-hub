// Lo que puedes hacer con un juego instalado: jugar, actualizar y la lista de opciones de su ficha.

import { useState, type ReactNode } from 'react'
import { useLibrary } from '../app/library'
import { useTask } from '../app/task'
import { api, isTauri, pickPath } from '../lib/api'
import { fmtDateTime } from '../lib/format'
import type { Installation } from '../lib/types'
import { tr } from '../lib/i18n'
import { isLinux, isMac, platform } from '../lib/platform'
import { ErrorNote } from './ErrorNote'
import { UserFileChecker } from './Install'
import { UpdatePanel } from './UpdatePanel'
import { ProtonSelect, useProtonStatus } from './ProtonPicker'
import { AddToSteam } from './AddToSteam'
import { SendToDeck } from './SendToDeck'
import { SavesRow } from './Saves'
import {
  IconChevron, IconClock, IconDownload, IconTag, IconDeck, IconExe, IconFileCheck, IconFolder, IconPlay, IconSave, IconSteam, IconTrash, IconUndo, IconWine,
} from '../app/icons'

/** File filter of the executable picker: .exe on Windows; anything on Linux (AppImage, binary,
 *  script or .exe) and on a Mac (an app, a binary or a script). */
const exeExtensions = () => (isLinux() || isMac() ? undefined : ['exe'])

export const isWindowsGame = (inst: Installation) => inst.config.assetOs === 'windows' || (!inst.config.assetOs && (inst.executablePath ?? '').toLowerCase().endsWith('.exe'))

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

/** The install still needs a step from the user (choose the executable, run an installer…). */
export function Pending({ inst, onChange }: { inst: Installation; onChange: () => void }) {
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
      <p className="pending-title">{tr('Falta un paso para poder jugar', 'One step left before you can play')}</p>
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
      {pending === 'no_exe' && <p>{isLinux() || isMac() ? tr('No he encontrado ningún ejecutable dentro del archivo. Ábrelo en la carpeta y elige el ejecutable a mano.', 'No executable was found inside the file. Open it in the folder and choose the executable by hand.') : tr('No he encontrado ningún .exe dentro del archivo. Ábrelo en la carpeta y elige el ejecutable a mano.', 'No .exe was found inside the file. Open it in the folder and choose the executable by hand.')}</p>}
      {pending === 'manual_extract' && <p>{tr('Este formato no se extrae automáticamente. Descomprímelo en la carpeta del juego y después elige el ejecutable.', 'This format is not extracted automatically. Unpack it into the game folder and then choose the executable.')}</p>}
      {pending === 'run_installer' && (
        <>
          <p>{tr('Es un instalador. Ábrelo y, al terminar, elige el ejecutable que haya instalado.', 'It is an installer. Run it and, when it finishes, choose the executable it installed.')}{isLinux() && ` ${tr('En Linux se abre con Proton, en el prefijo del juego: el programa quedará dentro de su unidad C: (pfx/drive_c).', 'On Linux it opens with Proton, in the game prefix: the program ends up inside its C: drive (pfx/drive_c).')}`}</p>
          {!confirmInstaller ? (
            <button type="button" className="btn-line" onClick={() => setConfirmInstaller(true)}>{tr('Abrir el instalador…', 'Run the installer…')}</button>
          ) : (
            <span className="cand-actions">
              <span>{tr('¿Abrir el instalador descargado de la release oficial?', 'Run the installer downloaded from the official release?')}</span>
              <button type="button" className="btn-primary" onClick={() => api.runInstaller(inst.id).then(() => setConfirmInstaller(false), (e) => setErr(String(e)))}>{tr('Sí, abrirlo', 'Yes, run it')}</button>
              <button type="button" className="link" onClick={() => setConfirmInstaller(false)}>No</button>
            </span>
          )}
          <p className="note-line">
            {tr('¿No es un instalador sino el juego directamente?', 'Not an installer but the game itself?')}{' '}
            <button type="button" className="link" onClick={() => task({ title: tr('Usando el archivo como juego', 'Using the file as the game'), steps: [tr('Copiándolo a la carpeta del juego', 'Copying it to the game folder'), tr('Guardándolo en la instalación', 'Saving it to the install')], minMs: 1000 }, () => api.installerIsGame(inst.id)).then(onChange, (e) => setErr(String(e)))}>{tr('Usarlo como ejecutable del juego', 'Use it as the game executable')}</button>
          </p>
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

/** Jugar / Actualizar: the main buttons of an installed game. */
export function PlayActions({ inst, onUpdate, onError }: { inst: Installation; onUpdate: () => void; onError: (e: string) => void }) {
  const lib = useLibrary()
  const running = inst.state === 'ready' && lib.isRunning(inst.id)
  const launch = () => api.launch(inst.id).then(lib.reload, (e) => {
    if (String(e).includes('SAVES_CONFLICT')) onError('SAVES_CONFLICT')
    else onError(String(e))
  })
  return (
    <>
      {running
        ? <span className="btn-primary is-on" aria-live="polite"><span className="pulse" />{tr('Jugando', 'Playing')}</span>
        : inst.state === 'ready'
        ? <button type="button" className="btn-primary btn-big" onClick={launch}><IconPlay width={15} height={15} />{tr('Jugar', 'Play')}</button>
        : null}
      {inst.updateAvailable && (
        <button type="button" className="btn-line btn-big" onClick={onUpdate} title={`${inst.releaseTag ?? '?'} → ${inst.latestTag}`}>{tr('Actualizar', 'Update')} <span className="mono muted">{inst.latestTag}</span></button>
      )}
      {inst.versionUnknown && inst.latestTag && !inst.updateAvailable && (
        <button type="button" className="btn-line btn-big" title={tr('No se sabe qué versión tienes: se descarga la última y se conservan tus partidas y tu configuración.', 'The installed version is unknown: the latest is downloaded and your saves and settings are kept.')} onClick={onUpdate}>{tr('Pasar a', 'Move to')} {inst.latestTag}</button>
      )}
    </>
  )
}

/** One row of the options list. With children it opens in place; without, it is a direct action. */
function Option({ icon, label, hint, end, children, onClick, open, onToggle, danger }: {
  icon: ReactNode; label: string; hint?: ReactNode; end?: ReactNode; children?: ReactNode
  onClick?: () => void; open?: boolean; onToggle?: () => void; danger?: boolean
}) {
  const expandable = children != null
  return (
    <li className={`opt${open ? ' open' : ''}${danger ? ' danger' : ''}`}>
      <button type="button" className="opt-row" aria-expanded={expandable ? Boolean(open) : undefined} onClick={expandable ? onToggle : onClick}>
        <span className="opt-ico">{icon}</span>
        <span className="opt-txt">
          <span className="opt-l">{label}</span>
          {hint && <span className="opt-h">{hint}</span>}
        </span>
        <span className="opt-end">{end}{(expandable || !danger) && <IconChevron className="chev" width={14} height={14} />}</span>
      </button>
      {expandable && open && <div className="opt-body">{children}</div>}
    </li>
  )
}

/** Everything the user can do with an installed game, as one list. */
export function InstalledOptions({ inst, openSaves }: { inst: Installation; openSaves?: boolean }) {
  const lib = useLibrary()
  const task = useTask()
  const [open, setOpen] = useState<string | null>(openSaves ? 'saves' : null)
  const [err, setErr] = useState<string | null>(null)
  const p = inst.projectData
  const rules = p?.adapter?.userFiles ?? []
  const ready = inst.state === 'ready'
  const toggle = (k: string) => () => setOpen((o) => (o === k ? null : k))
  const act = (fn: () => Promise<unknown>) => () => { setErr(null); fn().then(lib.reload, (e) => setErr(String(e))) }

  const changeExe = act(async () => {
    const path = await pickPath({ title: tr('Cambiar ejecutable', 'Change executable'), extensions: exeExtensions(), defaultPath: inst.installDir })
    if (path) await task({ title: tr('Cambiando el ejecutable', 'Changing the executable'), steps: [tr('Comprobando el ejecutable', 'Checking the executable'), tr('Guardándolo en la instalación', 'Saving it to the install')], minMs: 1000 }, () => api.setExecutable(inst.id, path))
  })

  return (
    <>
      <ul className="opts">
        {ready && (
          <Option icon={<IconSave />} label={tr('Partidas guardadas', 'Saved games')} hint={tr('Copias de seguridad y sincronización con la Steam Deck', 'Backups and Steam Deck sync')}
            open={open === 'saves'} onToggle={toggle('saves')}>
            <SavesRow installation={inst.id} highlight={openSaves} />
          </Option>
        )}
        {ready && !platform.steamDeck && !isMac() && isTauri && (
          <Option icon={<IconDeck />} label={tr('Enviar a la Steam Deck', 'Send to the Steam Deck')} hint={tr('Copia el juego por tu red local', 'Copies the game over your local network')}
            open={open === 'deck'} onToggle={toggle('deck')}>
            <SendToDeck installation={inst.id} />
          </Option>
        )}
        {ready && isTauri && !isMac() && (
          <Option icon={<IconSteam />} label={tr('Añadir a Steam', 'Add to Steam')}
            hint={isLinux()
              ? tr('Con portada e icono, para abrirlo desde el modo Juego', 'With cover and icon, to open it from game mode')
              : tr('Con portada, cabecera e icono, para abrirlo desde tu Biblioteca de Steam o Big Picture', 'With cover, header and icon, to open it from your Steam Library or Big Picture')}
            open={open === 'steam'} onToggle={toggle('steam')}>
            <AddToSteam installation={inst.id} />
          </Option>
        )}
        {isLinux() && isWindowsGame(inst) && (
          <Option icon={<IconWine />} label="Proton" hint={tr('Con qué versión se abre este juego', 'Which build opens this game')}
            open={open === 'proton'} onToggle={toggle('proton')}>
            <ProtonRow inst={inst} onChange={lib.reload} />
          </Option>
        )}
        {rules.length > 0 && (
          <Option icon={<IconFileCheck />} label={rules.length === 1 ? tr('Tu archivo del juego', 'Your game file') : tr('Tus archivos del juego', 'Your game files')}
            hint={rules.map((r) => r.label).join(' · ')} open={open === 'files'} onToggle={toggle('files')}>
            {rules.map((r) => <UserFileChecker key={r.key} slug={inst.project} rule={r} installation={inst.id} />)}
          </Option>
        )}
        <Option icon={<IconFolder />} label={tr('Abrir la carpeta', 'Open the folder')} hint={<span className="mono">{inst.installDir}</span>}
          onClick={() => { api.openInstallFolder(inst.id).catch((e) => setErr(String(e))) }} />
        {ready && (
          <Option icon={<IconExe />} label={tr('Cambiar el ejecutable', 'Change the executable')}
            hint={inst.executablePath ? <span className="mono">{inst.executablePath.slice(inst.installDir.length + 1) || inst.executablePath}</span> : undefined}
            onClick={changeExe} />
        )}
        {inst.config.updateBackup && (
          <Option icon={<IconUndo />} label={tr('Deshacer la actualización', 'Undo the update')} hint={`${tr('Volver a', 'Go back to')} ${inst.config.updateBackup.fromTag}`}
            onClick={act(() => task({ title: `${tr('Deshaciendo la actualización de', 'Undoing the update of')} ${p?.name ?? ''}`, steps: [tr('Restaurando los archivos anteriores', 'Restoring the previous files'), tr('Quitando los archivos nuevos', 'Removing the new files'), tr('Actualizando la biblioteca', 'Updating the library')], minMs: 2200, done: `${tr('Vuelve a estar en', 'Back on')} ${inst.config.updateBackup?.fromTag}` }, () => api.updateRollback(inst.id)))} />
        )}
        <Option icon={<IconTrash />} label={tr('Desinstalar', 'Uninstall')} danger open={open === 'uninstall'} onToggle={toggle('uninstall')}>
          <p>{tr('Se borrará la carpeta', 'This deletes the folder')} <span className="mono">{inst.installDir}</span>, <strong>{tr('incluidas las partidas y la configuración que el juego guarde dentro', 'including any saves and settings the game keeps inside it')}</strong>.{isLinux() && isWindowsGame(inst) ? ` ${tr('Su prefijo de Proton se conserva.', 'Its Proton prefix is kept.')}` : ''} {tr('No se puede deshacer.', 'This cannot be undone.')}</p>
          <span className="cand-actions">
            <button type="button" className="btn-line err" onClick={act(() => task({ title: `${tr('Desinstalando', 'Uninstalling')} ${p?.name ?? ''}`, steps: [tr('Cerrando la instalación', 'Closing the install'), tr('Borrando los archivos del juego', 'Deleting the game files'), tr('Actualizando la biblioteca', 'Updating the library')], minMs: 2400, done: tr('Desinstalado', 'Uninstalled') }, () => api.uninstall(inst.id, true)))}>{tr('Sí, borrar la carpeta', 'Yes, delete the folder')}</button>
            <button type="button" className="link" onClick={act(() => task({ title: `${tr('Quitando', 'Removing')} ${p?.name ?? ''} ${tr('de la biblioteca', 'from the library')}`, steps: [tr('Quitando la instalación de la biblioteca', 'Removing the install from the library')], minMs: 1000 }, () => api.uninstall(inst.id, false)))}>{tr('Quitar de la biblioteca sin borrar archivos', 'Remove from library without deleting files')}</button>
            <button type="button" className="link" data-cancel onClick={() => setOpen(null)}>{tr('Cancelar', 'Cancel')}</button>
          </span>
        </Option>
      </ul>
      {err && <ErrorNote error={err} />}
    </>
  )
}

/** Facts of the installed copy, for the side column. */
export function InstalledFacts({ inst }: { inst: Installation }) {
  return (
    <>
      <div><dt><IconTag />{tr('Tu versión', 'Your version')}</dt><dd>{inst.versionUnknown ? tr('desconocida', 'unknown') : inst.releaseTag ? <span className="chip mono">{inst.releaseTag}</span> : '—'}{inst.updateAvailable && <><span className="muted chip-arrow">→</span><span className="chip mono is-new">{inst.latestTag}</span></>}</dd></div>
      <div><dt><IconDownload />{tr('Instalado', 'Installed')}</dt><dd className="num">{fmtDateTime(inst.installedAt)}</dd></div>
      {inst.lastPlayedAt && <div><dt><IconClock />{tr('Última partida', 'Last played')}</dt><dd className="num">{fmtDateTime(inst.lastPlayedAt)}</dd></div>}
      {inst.config.imported && <div><dt><IconFolder />{tr('Origen', 'Origin')}</dt><dd>{inst.config.imported.mode === 'in_place' ? tr('Su propia carpeta', 'Its own folder') : tr('Importado', 'Imported')}</dd></div>}
    </>
  )
}

export function UpdateInline({ inst, onClose }: { inst: Installation; onClose: () => void }) {
  return <UpdatePanel inst={inst} onClose={onClose} />
}
