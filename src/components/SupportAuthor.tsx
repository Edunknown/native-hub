import { useState } from 'react'
import { IconOut } from '../app/icons'
import { openExternal } from '../lib/api'
import { tr } from '../lib/i18n'
import type { FundingLink } from '../lib/types'

const NAMES: Record<string, string> = {
  github: 'GitHub Sponsors',
  patreon: 'Patreon',
  ko_fi: 'Ko-fi',
  buy_me_a_coffee: 'Buy Me a Coffee',
  liberapay: 'Liberapay',
  open_collective: 'Open Collective',
  polar: 'Polar',
  thanks_dev: 'thanks.dev',
  issuehunt: 'IssueHunt',
  community_bridge: 'LFX',
  lfx_crowdfunding: 'LFX Crowdfunding',
  tidelift: 'Tidelift',
}

/** Service name, or the domain for a custom link (paypal.me, author's site…). */
function fundingLabel(l: FundingLink): string {
  if (NAMES[l.kind]) return NAMES[l.kind]
  try {
    return new URL(l.url).hostname.replace(/^www\./, '')
  } catch {
    return l.url
  }
}

/**
 * «Apoyar al autor»: the donation page the author publishes in the FUNDING.yml of the
 * repository (the GitHub «Sponsor» button). Nothing is shown when there is none.
 */
export function SupportAuthor({ links }: { links: FundingLink[] | null | undefined }) {
  const valid = (links ?? []).filter((l) => l.url.startsWith('https://'))
  if (!valid.length) return null
  const label = tr('Apoyar al autor', 'Support the author')
  if (valid.length === 1) {
    return (
      <button type="button" className="link support" title={`${fundingLabel(valid[0])} · ${valid[0].url}`} onClick={() => openExternal(valid[0].url)}>
        {label}<IconOut />
      </button>
    )
  }
  // Several services: the link opens the list, each by name; two links on the same
  // service show the account.
  return <SupportList links={valid} label={label} />
}

function SupportList({ links, label }: { links: FundingLink[]; label: string }) {
  const [open, setOpen] = useState(false)
  const names = links.map(fundingLabel)
  return (
    <span className="support">
      <button type="button" className="link" aria-expanded={open} onClick={() => setOpen(!open)}>{label}{open ? ':' : ' ›'}</button>
      {open && links.map((l, i) => {
        const dup = names.filter((n) => n === names[i]).length > 1
        const name = dup ? `${names[i]} (${l.url.replace(/\/+$/, '').split('/').pop()})` : names[i]
        return (
          <span key={l.url}>
            {i > 0 ? ' · ' : ' '}
            <button type="button" className="link" title={l.url} onClick={() => openExternal(l.url)}>{name}<IconOut /></button>
          </span>
        )
      })}
    </span>
  )
}
