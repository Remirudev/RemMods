import type { ModRow } from '../lib/ipc/types'

// Every author the installed mods name (their modinfo.json or their author folder), once and
// sorted, for suggestions. The "Unknown" default names nobody.
export function knownAuthors(rows: readonly ModRow[]): string[] {
  const authors = new Map<string, string>()
  for (const row of rows) {
    if (row.info.defaulted.author) continue
    const author = row.info.author.trim()
    const key = author.toLocaleLowerCase()
    if (author !== '' && !authors.has(key)) authors.set(key, author)
  }
  return [...authors.values()].sort((left, right) =>
    left.localeCompare(right, undefined, { sensitivity: 'base' }),
  )
}
