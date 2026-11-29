// Proton on Linux / Steam Deck: which build opens Windows games, in general (Settings) or
// for one game (Library). Shown only on Linux.

import { useEffect, useState } from 'react'
import { api } from '../lib/api'
import { tr } from '../lib/i18n'
import type { ProtonStatus } from '../lib/types'
import { ErrorNote } from './ErrorNote'

export function useProtonStatus() {
  const [status, setStatus] = useState<ProtonStatus | null>(null)
  useEffect(() => { api.protonStatus().then(setStatus, () => {}) }, [])
  return [status, setStatus] as const
}

/** Select with the installed Proton builds, Wine if installed, and "recommended". */
export function ProtonSelect({ status, value, onChange, inheritLabel }: { status: ProtonStatus; value: string | null; onChange: (v: string | null) => void; inheritLabel: string }) {
  return (
    <span className="refine proton-select">
      <select value={value ?? ''} onChange={(e) => onChange(e.target.value || null)} aria-label="Proton">
        <option value="">{inheritLabel}</option>
        {status.protons.map((p) => <option key={p.path} value={p.path}>{p.name}</option>)}
        {status.wine && <option value="wine">Wine ({tr('sin Proton', 'without Proton')})</option>}
      </select>
    </span>
  )
}

export function ProtonSetting() {
  const [status, setStatus] = useProtonStatus()
  const [err, setErr] = useState<string | null>(null)
  if (!status) return <span className="tbd">{tr('Buscando Proton…', 'Looking for Proton…')}</span>
  const recommended = status.protons[0]?.name
  return (
    <>
      {status.runner
        ? <p><span className="yes">{status.runner.label}</span></p>
        : <p className="err">{tr('No hay Proton ni Wine instalados', 'Neither Proton nor Wine is installed')}</p>}
      {status.protons.length > 0 && (
        <ProtonSelect status={status} value={status.selected} onChange={(v) => { setErr(null); api.protonSet(v).then(setStatus, (e) => setErr(String(e))) }}
          inheritLabel={`${tr('Recomendado', 'Recommended')}${recommended ? ` (${recommended})` : ''}`} />
      )}
      <p className="note-line">
        {tr(
          'Los juegos que solo publican versión de Windows se abren con Proton, el mismo que usa Steam. Cada juego tiene su propio prefijo, así sus partidas y ajustes no se mezclan. Si tienes umu-launcher, se usa para abrir Proton igual que lo hace Steam.',
          'Games that only publish a Windows build open with Proton, the same one Steam uses. Each game has its own prefix, so its saves and settings never mix. If umu-launcher is installed, it is used to run Proton the way Steam does.',
        )}
      </p>
      <p className="note-line">
        umu-launcher: {status.umu ? <span className="yes">{tr('instalado', 'installed')}</span> : tr('no instalado (se usa Proton directamente)', 'not installed (Proton is used directly)')}
        {status.protons.length === 0 && <> · {tr('Instala Proton desde Steam: Biblioteca › Herramientas › Proton Experimental, o GE-Proton con ProtonUp-Qt.', 'Install Proton from Steam: Library › Tools › Proton Experimental, or GE-Proton with ProtonUp-Qt.')}</>}
      </p>
      {err && <ErrorNote error={err} />}
    </>
  )
}
