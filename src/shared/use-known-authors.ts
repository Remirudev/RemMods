import { useQueryClient } from '@tanstack/react-query'
import { useMemo } from 'react'
import type { ModsSnapshot } from '../lib/ipc/types'
import { knownAuthors } from './known-authors'
import { queryKeys } from './query-keys'

// The authors of the mods in the cached list; empty until the list was loaded once.
export function useKnownAuthors(): string[] {
  const client = useQueryClient()
  const snapshot = client.getQueryData<ModsSnapshot>(queryKeys.mods)
  return useMemo(() => knownAuthors(snapshot?.rows ?? []), [snapshot])
}
