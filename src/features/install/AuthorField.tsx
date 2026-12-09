import { Autocomplete } from '@mantine/core'
import { useTranslation } from 'react-i18next'
import { useKnownAuthors } from '../../shared/use-known-authors'
import { AUTHOR_MAX_CHARS } from './install-model'
import type { AuthorFieldProps } from './types'

const SUGGESTIONS_SHOWN = 8

// Who made the mod: typed, or picked from the authors the installed mods already name.
export function AuthorField({ value, onChange }: AuthorFieldProps) {
  const { t } = useTranslation('install')
  const authors = useKnownAuthors()

  return (
    <Autocomplete
      label={t(($) => $.author.label)}
      description={t(($) => $.author.hint)}
      placeholder={t(($) => $.author.placeholder)}
      data={authors}
      limit={SUGGESTIONS_SHOWN}
      value={value}
      onChange={onChange}
      maxLength={AUTHOR_MAX_CHARS}
    />
  )
}
