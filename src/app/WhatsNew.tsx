// «What's new»: shown once on the first start after NATIVE HUB updates to a newer version,
// with the release notes of every version since the last one shown. Never on a fresh install
// (the welcome guide is shown then). It can be opened again from Settings.

import { useEffect, useRef, useState } from 'react'
import { RichText } from '../components/RichText'
import { api, isTauri, openExternal } from '../lib/api'
import { lang, tr } from '../lib/i18n'
import { bundledNotes, cmpVersion, parseNotes, versionsToShow, type Notes } from '../lib/whatsnew'

const RELEASES = 'https://github.com/Edunknown/native-hub/releases'

export function WhatsNew() {
  const [notes, setNotes] = useState<Notes[] | null>(null)
  const current = useRef<string | null>(null)

  useEffect(() => {
    let alive = true
    const show = (versions: string[]) => setNotes(versions.map((v) => parseNotes(v, bundledNotes[v], lang)))
    if (isTauri) {
      api.whatsNewState().then(({ current: v, lastSeen, fresh }) => {
        if (!alive) return
        current.current = v
        const versions = versionsToShow(Object.keys(bundledNotes), v, lastSeen, fresh)
        if (versions.length) show(versions)
        // A fresh install, or a version without notes: start counting from here.
        else if (lastSeen !== v) api.whatsNewSeen(v).catch(() => {})
      }, () => {})
    } else if (import.meta.env.DEV && new URLSearchParams(location.search).has('whatsnew')) {
      // `npm run dev` with ?whatsnew: preview the window with the newest notes.
      const newest = Object.keys(bundledNotes).sort((a, b) => cmpVersion(b, a))[0]
      if (newest) show([newest])
    }
    const again = () => {
      const v = current.current
      if (v && bundledNotes[v]) show([v])
    }
    window.addEventListener('nh-show-whats-new', again)
    return () => { alive = false; window.removeEventListener('nh-show-whats-new', again) }
  }, [])

  const close = () => {
    if (current.current) api.whatsNewSeen(current.current).catch(() => {})
    setNotes(null)
  }

  useEffect(() => {
    if (!notes) return
    const onKey = (e: KeyboardEvent) => { if (e.key === 'Escape') close() }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  })

  if (!notes?.length) return null
  const newest = notes[0].version
  return (
    <div className="task-backdrop" role="dialog" aria-modal="true" aria-labelledby="news-title" onClick={(e) => { if (e.target === e.currentTarget) close() }}>
      <div className="news">
        <div className="eyebrow">{tr('Novedades', 'What’s new')}</div>
        <h1 id="news-title" className="news-title">{tr('NATIVE HUB se ha actualizado a la versión', 'NATIVE HUB was updated to version')} <span className="num">{newest}</span></h1>
        <div className="news-body">
          {notes.map((n) => (
            <section key={n.version} className="news-version">
              {notes.length > 1 && <h2 className="news-version-title num">{n.version}</h2>}
              {n.summary && <p className="news-summary">{n.summary}</p>}
              {n.sections.map((s, i) => (
                <div key={s.title} className="news-section">
                  {/* The first list is the news itself: the window already says so. */}
                  {!(i === 0 && /^(novedades|new)$/i.test(s.title)) && <h3>{s.title}</h3>}
                  <RichText text={s.body} leadBold={false} />
                </div>
              ))}
            </section>
          ))}
        </div>
        <div className="actions">
          <button type="button" className="btn-primary" onClick={close} autoFocus>{tr('Entendido', 'Got it')}</button>
          <button type="button" className="link" onClick={() => openExternal(`${RELEASES}/tag/v${newest}`)}>{tr('Ver la versión en GitHub', 'See the release on GitHub')}</button>
        </div>
      </div>
    </div>
  )
}

/** Opens the news of this version again (Settings). */
export function showWhatsNew() {
  window.dispatchEvent(new CustomEvent('nh-show-whats-new'))
}
