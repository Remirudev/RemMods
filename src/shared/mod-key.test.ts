import { describe, expect, it } from 'vitest'
import { keyName } from './mod-key'

describe('keyName', () => {
  it('cuts the kind before the first colon', () => {
    expect(keyName('Standard:Cool: Skin')).toBe('Cool: Skin')
    expect(keyName('plain')).toBe('plain')
  })
})
