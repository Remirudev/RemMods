import { Badge, Checkbox, Group, Paper, Radio, Stack, Switch, Text, TextInput } from '@mantine/core'
import { useTranslation } from 'react-i18next'
import { isNameIssue } from '../../lib/i18n/error-messages'
import { formatSize } from '../../shared/format-size'
import { ItemFileList } from './ItemFileList'
import classes from './install.module.css'
import type { CandidateRowProps } from './types'

export function CandidateRow({
  candidate,
  value,
  root,
  inVariantGroup,
  chosen,
  replace,
  replaceItems,
  autoFix,
  onToggle,
  onReplace,
  onReplaceItems,
  onName,
}: CandidateRowProps) {
  const { t, i18n } = useTranslation('install')
  const { t: tMods } = useTranslation('mods')
  const label = t(($) => $.row.installLabel, { name: candidate.name })
  const existing = candidate.existing
  const issue = candidate.nameIssue
  const issueText = issue ? tMods(($) => $.nameIssue[isNameIssue(issue) ? issue : 'invalid']) : ''

  return (
    <Paper
      withBorder
      p="sm"
      className={chosen ? undefined : classes.dimmed}
      data-testid="candidate"
    >
      <Stack gap={6}>
        <Group wrap="nowrap" align="flex-end" gap="sm">
          {inVariantGroup ? (
            <Radio value={String(candidate.id)} aria-label={label} mb={8} />
          ) : (
            <Checkbox checked={chosen} onChange={onToggle} aria-label={label} mb={8} />
          )}
          <TextInput
            flex={1}
            label={t(($) => $.candidates.name)}
            value={value}
            aria-label={t(($) => $.candidates.nameLabel, { name: candidate.name })}
            onChange={(event) => onName(event.currentTarget.value)}
          />
          {root && (
            <Badge variant="light" tt="none" mb={8} className={classes.rootBadge}>
              {t(($) => $.candidates.into, { root: t(($) => $.root.options[root]) })}
            </Badge>
          )}
        </Group>
        <Text size="xs" c="var(--qc-text-2)" pl={34}>
          {[
            candidate.inner !== '' ? t(($) => $.candidates.from, { inner: candidate.inner }) : null,
            t(($) => $.summary.files, { count: candidate.files }),
            t(($) => $.candidates.payload, { count: candidate.payload }),
            formatSize(candidate.bytes, i18n.language),
          ]
            .filter((part) => part !== null)
            .join(' · ')}
        </Text>
        <Stack gap={2} pl={34}>
          {candidate.shippedOff > 0 && (
            <Text size="xs" c="var(--qc-text-2)">
              {t(($) => $.candidates.shippedOff, { count: candidate.shippedOff })}
            </Text>
          )}
          {candidate.fixedName !== null && (
            <Text size="xs" c="yellow">
              {autoFix
                ? t(($) => $.candidates.willRename, { name: candidate.fixedName })
                : `${t(($) => $.candidates.nameProblem)} ${issueText}`.trim()}
            </Text>
          )}
          {existing?.ambiguous && (
            <Text size="xs" c="red">
              {t(($) => $.candidates.ambiguous)}
            </Text>
          )}
          {existing && !existing.ambiguous && (
            <Switch
              size="xs"
              checked={replace}
              disabled={!chosen}
              onChange={(event) => onReplace(event.currentTarget.checked)}
              label={`${t(($) => $.candidates.replaces, { rel: existing.rel })} ${t(($) => $.candidates.replaceSwitch)}`}
            />
          )}
          {candidate.alsoIn.length > 0 && (
            <Text size="xs" c="var(--qc-text-2)">
              {t(($) => $.candidates.alsoIn, {
                roots: candidate.alsoIn.map((root) => t(($) => $.root.options[root])).join(', '),
              })}
            </Text>
          )}
          {candidate.pathTooLong && (
            <Text size="xs" c="yellow">
              {t(($) => $.candidates.pathTooLong)}
            </Text>
          )}
          <ItemFileList
            items={candidate.itemFiles}
            chosen={chosen}
            replace={replaceItems}
            onReplace={onReplaceItems}
          />
        </Stack>
      </Stack>
    </Paper>
  )
}
