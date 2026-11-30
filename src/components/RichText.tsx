import { Fragment } from 'react'
import { richText, type Inline } from '../lib/richtext'

// Texto largo del catálogo con párrafos, listas, negritas, cursivas y nombres de archivo
// en monoespaciada (ver src/lib/richtext.ts).

function Spans({ v }: { v: Inline[] }) {
  return v.map((x, i) => (
    <Fragment key={i}>
      {x.t === 'b' ? <strong>{x.v}</strong> : x.t === 'i' ? <em>{x.v}</em> : x.t === 'code' ? <code>{x.v}</code> : x.v}
    </Fragment>
  ))
}

export function RichText({ text, leadBold = true, className = 'rich' }: { text: string; leadBold?: boolean; className?: string }) {
  return (
    <div className={className}>
      {richText(text, { leadBold }).map((b, i) => b.t === 'p'
        ? <p key={i}><Spans v={b.v} /></p>
        : <ul key={i}>{b.v.map((li, j) => <li key={j}><Spans v={li} /></li>)}</ul>)}
    </div>
  )
}
