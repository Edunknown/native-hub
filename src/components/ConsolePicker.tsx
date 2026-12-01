import { useState } from 'react'
import { useCatalog } from '../app/catalog'
import { IconDown, IconSearch } from '../app/icons'
import { familyLabel, fmtNum } from '../lib/format'
import { fold } from '../lib/discover'
import { tr } from '../lib/i18n'
import type { Platform } from '../lib/types'
import { Popover } from './Popover'

/** Console filter of Explore: a button with the current console and a panel grouped by family. */
export function ConsolePicker({ platform, family, count, onPick }: {
  platform?: string
  family?: string
  /** Games of a console in the current listing. */
  count: (p: Platform) => number
  onPick: (v: { platform?: string; family?: string }) => void
}) {
  const { platforms, summary, platformOf } = useCatalog()
  const [q, setQ] = useState('')
  const current = platform ? platformOf(platform)?.name ?? platform : family ? `${tr('Todo', 'All of')} ${familyLabel(family)}` : tr('Todas', 'All')
  const terms = fold(q)
  const match = (p: Platform) => !terms || fold(`${p.name} ${p.short ?? ''} ${p.family}`).includes(terms)
  const pad = typeof document !== 'undefined' && document.documentElement.dataset.input === 'pad'

  return (
    <Popover className="console-pick" label={tr('Elegir consola', 'Choose a console')}
      trigger={({ open, toggle, props }) => (
        <button type="button" className={`pick-btn${platform || family ? ' on' : ''}`} {...props} onClick={() => { toggle(); if (open) setQ('') }}>
          <span className="pick-k">{tr('Consola', 'Console')}</span>
          <span className="pick-v">{current}</span>
          <IconDown className="pick-chev" data-open={open} />
        </button>
      )}>
      {(close) => {
        const pick = (v: { platform?: string; family?: string }) => { onPick(v); setQ(''); close() }
        const fams = summary.families
          .map((fam) => ({ fam, list: platforms.filter((p) => (count(p) > 0 || p.slug === platform) && match(p) && p.family === fam) }))
          .filter((f) => f.list.length)
        return (
          <>
            <div className="cp-head">
              <label className="cp-find">
                <IconSearch />
                <input type="text" value={q} autoFocus={!pad} placeholder={tr('Buscar consola', 'Find a console')} onChange={(e) => setQ(e.target.value)}
                  onKeyDown={(e) => { if (e.key === 'Enter' && fams.length === 1 && fams[0].list.length === 1) pick({ platform: fams[0].list[0].slug }) }} />
              </label>
              <button type="button" className="cp-opt" aria-pressed={!platform && !family} onClick={() => pick({})}>{tr('Todas las consolas', 'All consoles')}</button>
            </div>
            <div className="cp-cols">
              {fams.map(({ fam, list }) => (
                <div key={fam} className="cp-fam">
                  <button type="button" className="cp-fam-name" aria-pressed={family === fam && !platform} onClick={() => pick({ family: fam })}
                    title={`${tr('Todo', 'All of')} ${familyLabel(fam)}`}>{familyLabel(fam)}</button>
                  <ul>
                    {list.map((p) => (
                      <li key={p.slug}>
                        <button type="button" className="cp-opt" aria-pressed={platform === p.slug} onClick={() => pick({ platform: p.slug })}>
                          <span>{p.name}</span><span className="num">{fmtNum(count(p))}</span>
                        </button>
                      </li>
                    ))}
                  </ul>
                </div>
              ))}
              {!fams.length && <p className="muted cp-none">{tr('Ninguna consola coincide.', 'No console matches.')}</p>}
            </div>
          </>
        )
      }}
    </Popover>
  )
}
