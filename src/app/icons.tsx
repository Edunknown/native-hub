// Iconos de trazo fino, sin contenedor. 24×24, heredan currentColor.
import type { SVGProps } from 'react'

const base = { viewBox: '0 0 24 24', fill: 'none', stroke: 'currentColor', strokeWidth: 1.6 } as const
type P = SVGProps<SVGSVGElement>

export const IconHome = (p: P) => (<svg {...base} {...p}><path d="M4 11l8-6 8 6v8H4z" /><path d="M10 19v-5h4v5" /></svg>)
export const IconLibrary = (p: P) => (<svg {...base} {...p}><path d="M5 4v16M9.5 4v16M14 5l4.5 15" /></svg>)
export const IconDiscover = (p: P) => (<svg {...base} {...p}><circle cx="12" cy="12" r="8" /><path d="M15 9l-2 4-4 2 2-4z" /></svg>)
export const IconConsoles = (p: P) => (<svg {...base} {...p}><path d="M7 9h10a4 4 0 0 1 0 8c-1.5 0-2.3-1-3-2h-4c-.7 1-1.5 2-3 2a4 4 0 0 1 0-8z" /><path d="M8 11.5v3M6.5 13h3" /></svg>)
export const IconUpdates = (p: P) => (<svg {...base} {...p}><path d="M19 12a7 7 0 1 1-2.1-5" /><path d="M17.5 3.5V7.5H13.5" /></svg>)
export const IconDownload = (p: P) => (<svg {...base} {...p}><path d="M12 4v11M7.5 10.5L12 15l4.5-4.5M5 20h14" /></svg>)
export const IconSettings = (p: P) => (<svg {...base} {...p}><path d="M4 7h10M18 7h2M4 17h4M12 17h8" /><circle cx="16" cy="7" r="2" /><circle cx="10" cy="17" r="2" /></svg>)
export const IconSearch = (p: P) => (<svg {...base} strokeWidth={1.8} {...p}><circle cx="11" cy="11" r="6.5" /><path d="M16 16l4 4" /></svg>)
export const IconTheme = (p: P) => (<svg {...base} {...p}><circle cx="12" cy="12" r="7.5" /><path d="M12 4.5v15a7.5 7.5 0 0 0 0-15z" fill="currentColor" /></svg>)
export const IconOut = (p: P) => (<svg {...base} strokeWidth={2} {...p}><path d="M8 16L16 8M9 8h7v7" /></svg>)
export const IconBack = (p: P) => (<svg {...base} strokeWidth={1.8} {...p}><path d="M14 6l-6 6 6 6" /></svg>)

// The "pixel to native" N on a 5x5 grid, solid pixels snapped to 4 px so it stays sharp at 20 px.
const MARK_PX: [number, number][] = [[0, 0], [0, 1], [0, 2], [0, 3], [0, 4], [1, 1], [2, 2], [3, 3]]
export const Mark = (p: P) => (
  <svg viewBox="0 0 20 20" shapeRendering="crispEdges" {...p}>
    {MARK_PX.map(([c, r]) => <rect key={`${c}${r}`} x={c * 4} y={r * 4} width="4" height="4" fill="currentColor" />)}
    <rect x="16" y="4" width="4" height="16" fill="currentColor" />
    <rect x="16" y="0" width="4" height="4" fill="var(--accent)" />
  </svg>
)

export const IconPlay = (p: P) => (<svg viewBox="0 0 24 24" fill="currentColor" {...p}><path d="M7 5v14l12-7z" /></svg>)
export const IconFolder = (p: P) => (<svg {...base} {...p}><path d="M3 7h6l2 2h10v10H3z" /></svg>)
export const IconSave = (p: P) => (<svg {...base} {...p}><path d="M5 4h11l3 3v13H5z" /><path d="M8 4v5h7V4M8 20v-6h8v6" /></svg>)
export const IconDeck = (p: P) => (<svg {...base} {...p}><rect x="2" y="7" width="20" height="10" rx="2" /><path d="M8 7v10M16 7v10" /></svg>)
export const IconSteam = (p: P) => (<svg {...base} {...p}><path d="M12 5v14M5 12h14" /></svg>)
export const IconExe = (p: P) => (<svg {...base} {...p}><path d="M4 5h16v14H4zM4 9h16" /></svg>)
export const IconFileCheck = (p: P) => (<svg {...base} {...p}><path d="M6 3h9l4 4v14H6z" /><path d="M9 13l2 2 4-4" /></svg>)
export const IconTrash = (p: P) => (<svg {...base} {...p}><path d="M5 7h14M10 7V4h4v3M7 7l1 13h8l1-13" /></svg>)
export const IconUndo = (p: P) => (<svg {...base} {...p}><path d="M9 7L4 12l5 5" /><path d="M4 12h10a6 6 0 0 1 0 12" /></svg>)
export const IconWine = (p: P) => (<svg {...base} {...p}><path d="M8 3h8l-1 7a3 3 0 0 1-6 0zM12 13v8M8 21h8" /></svg>)
export const IconChevron = (p: P) => (<svg {...base} strokeWidth={1.8} {...p}><path d="M10 6l6 6-6 6" /></svg>)
export const IconInfo = (p: P) => (<svg {...base} {...p}><circle cx="12" cy="12" r="8" /><path d="M12 11v5M12 8v.5" /></svg>)
export const IconStar = (p: P) => (<svg viewBox="0 0 24 24" fill="currentColor" {...p}><path d="M12 3.5l2.6 5.6 6.1.7-4.5 4.2 1.2 6-5.4-3-5.4 3 1.2-6-4.5-4.2 6.1-.7z" /></svg>)
export const IconTag = (p: P) => (<svg {...base} {...p}><path d="M4 4h7l9 9-7 7-9-9z" /><circle cx="8.5" cy="8.5" r="1.3" /></svg>)
export const IconCalendar = (p: P) => (<svg {...base} {...p}><path d="M4 6h16v14H4zM4 10h16M8 3v5M16 3v5" /></svg>)
export const IconDisk = (p: P) => (<svg {...base} {...p}><path d="M4 7l8-4 8 4v10l-8 4-8-4z" /><path d="M4 7l8 4 8-4M12 11v10" /></svg>)
export const IconLicense = (p: P) => (<svg {...base} {...p}><path d="M12 4v16M5 20h14M5 8h14M5 8l-2.5 6a2.5 2.5 0 0 0 5 0zM19 8l-2.5 6a2.5 2.5 0 0 0 5 0z" /></svg>)
export const IconClock = (p: P) => (<svg {...base} {...p}><circle cx="12" cy="12" r="8" /><path d="M12 8v4l3 2" /></svg>)
export const IconFilter = (p: P) => (<svg {...base} strokeWidth={1.8} {...p}><path d="M4 7h16M7 12h10M10 17h4" /></svg>)
export const IconDown = (p: P) => (<svg {...base} strokeWidth={1.8} {...p}><path d="M7 10l5 5 5-5" /></svg>)
