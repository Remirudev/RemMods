import { Stack, Switch, Text } from '@mantine/core'
import { useTranslation } from 'react-i18next'
import type { ItemFileState } from '../../lib/ipc/types'
import { keyName } from '../../shared/mod-key'
import { hasForeignItems } from './install-model'
import type { ItemFileListProps } from './types'

const STATE_COLOR: Record<ItemFileState, string> = {
  new: 'var(--qc-text-2)',
  replaces: 'var(--qc-text-2)',
  foreign: 'yellow',
  owned: 'red',
  noFolder: 'yellow',
}

// The TKData Mod Loader's item files a candidate ships, with what each meets in the item folder.
export function ItemFileList({ items, chosen, replace, onReplace }: ItemFileListProps) {
  const { t } = useTranslation('install')
  if (items.length === 0) return null

  return (
    <Stack gap={2} data-testid="item-files">
      <Text size="xs" fw={600}>
        {t(($) => $.candidates.items.title, { count: items.length })}
      </Text>
      {items.map((item) => (
        <Text key={item.name} size="xs" c={STATE_COLOR[item.state]}>
          <bdi>{item.name}</bdi>
          {' · '}
          {t(($) => $.candidates.items.state[item.state], { owner: keyName(item.owner ?? '') })}
        </Text>
      ))}
      {hasForeignItems(items) && (
        <Switch
          size="xs"
          checked={replace}
          disabled={!chosen}
          onChange={(event) => onReplace(event.currentTarget.checked)}
          label={t(($) => $.candidates.items.replaceSwitch)}
        />
      )}
    </Stack>
  )
}
