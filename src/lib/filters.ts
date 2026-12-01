// Advanced filters of Explore (the manager behind the filter button).
import type { DevStatus, ProjectKind, SortOrder } from './types'

export const KINDS: ProjectKind[] = ['static_recomp', 'decomp_port', 'native_layer', 'engine_reimpl', 'source_port', 'fan_remake', 'decompilation', 'other']
export const STATUSES: DevStatus[] = ['complete', 'stable', 'playable', 'beta', 'experimental', 'unknown']
export type Sort = Exclude<SortOrder, 'relevance'>

export interface Advanced {
  kinds?: ProjectKind[]
  statuses?: DevStatus[]
  hideInactive?: boolean
  sort?: Sort
}

/** Filters in use in the manager (the order does not count: it does not hide games). */
export const advancedCount = (a: Advanced) => (a.kinds?.length ?? 0) + (a.statuses?.length ?? 0) + (a.hideInactive ? 1 : 0)

export const toggleIn = <T,>(list: T[] | undefined, v: T) => {
  const next = list?.includes(v) ? list.filter((x) => x !== v) : [...(list ?? []), v]
  return next.length ? next : undefined
}
