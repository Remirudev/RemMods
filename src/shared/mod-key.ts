// Keys read "Standard:Name": the part after the first colon is what the user knows.
export function keyName(key: string): string {
  const colon = key.indexOf(':')
  return colon < 0 ? key : key.slice(colon + 1)
}
