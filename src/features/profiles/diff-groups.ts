import type { ProfileDiff } from '../../lib/ipc/types'
import type { DiffGroups } from './types'

export function groupDiff(diff: ProfileDiff): DiffGroups {
  return {
    enable: diff.changes.filter((change) => change.enable),
    disable: diff.changes.filter((change) => !change.enable),
    skipped: diff.skipped,
    missing: diff.missing,
    hasChanges: diff.changes.length > 0,
  }
}
