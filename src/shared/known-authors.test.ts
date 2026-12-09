import { describe, expect, it } from 'vitest'
import { makeModRow, TEST_INFO } from '../test/fixtures'
import { knownAuthors } from './known-authors'

function byAuthor(name: string, author: string) {
  return makeModRow(name, {
    info: { ...TEST_INFO, author, defaulted: { ...TEST_INFO.defaulted, author: false } },
  })
}

describe('knownAuthors', () => {
  it('lists each named author once, sorted, without the Unknown default', () => {
    const rows = [
      byAuthor('Knit', 'Finemod'),
      makeModRow('Plain'),
      byAuthor('Zhuyuan', 'PRD'),
      byAuthor('Apron', 'finemod'),
      byAuthor('Moon', ' UMIN '),
      byAuthor('Blank', '  '),
    ]
    expect(knownAuthors(rows)).toEqual(['Finemod', 'PRD', 'UMIN'])
  })

  it('is empty without rows', () => {
    expect(knownAuthors([])).toEqual([])
  })
})
