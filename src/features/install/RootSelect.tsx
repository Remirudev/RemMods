import { Select, Stack, Text } from '@mantine/core'
import { useTranslation } from 'react-i18next'
import type { RootKind } from '../../lib/ipc/types'
import { hasSeveralRoots } from './install-model'
import type { RootSelectProps } from './types'

const ROOTS: readonly RootKind[] = ['standard', 'legacy', 'logic']

// A single-root source can be moved to another folder; an archive that names several keeps them.
export function RootSelect({ inspection, value, disabled, onChange }: RootSelectProps) {
  const { t, i18n } = useTranslation('install')
  if (hasSeveralRoots(inspection)) {
    const names = inspection.roots.map((root) => t(($) => $.root.options[root]))
    return (
      <Stack gap={4} data-testid="install-roots">
        <Text size="sm" fw={500}>
          {t(($) => $.root.label)}
        </Text>
        <Text size="sm">
          {new Intl.ListFormat(i18n.language, { type: 'conjunction' }).format(names)}
        </Text>
        <Text size="xs" c="var(--qc-text-2)">
          {t(($) => $.root.several)}
        </Text>
      </Stack>
    )
  }
  const data = ROOTS.map((root) => ({ value: root, label: t(($) => $.root.options[root]) }))

  return (
    <Stack gap={4}>
      <Select
        label={t(($) => $.root.label)}
        data={data}
        value={value}
        allowDeselect={false}
        disabled={disabled}
        onChange={(next) => {
          const root = ROOTS.find((candidate) => candidate === next)
          if (root && root !== value) onChange(root)
        }}
      />
      <Text size="xs" c="var(--qc-text-2)">
        {t(($) => $.root.reasons[inspection.rootReason])}
      </Text>
    </Stack>
  )
}
