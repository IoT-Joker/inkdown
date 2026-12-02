/** Only these suffixes can reach the operating system's file associations. */
const sourceSuffix = /\.(?:c|h|cc|hh|cpp|hpp|cxx|hxx|inl|rs|go|java|cs|swift|json|toml|ya?ml|ini|log)$/i
const documentSuffix = /\.(?:md|markdown|mdown|mkd|mkdn|mdx|txt)$/i
const deviceName = /^(?:con|prn|aux|nul|conin\$|conout\$|(?:com|lpt)[0-9¹²³]) *(?:\.|$)/i

/** Accept fully qualified local paths only. Check both the requested and real path. */
export function localLinkFileKind(path: unknown): 'document' | 'source' | null {
  if (typeof path !== 'string' || !path) return null
  const file = path.replace(/\\/g, '/')
  if (!/^(?:[a-z]:\/|\/(?!\/))/i.test(file) || /^\/(?:dev|proc|sys)(?:\/|$)/i.test(file)) return null
  const parts = file.replace(/^(?:[a-z]:)?\//i, '').split('/')
  if (parts.some(part => !part || /[\x00-\x1f\x7f<>:"|?*]|[. ]$/.test(part) || deviceName.test(part))) return null
  if (documentSuffix.test(file)) return 'document'
  return sourceSuffix.test(file) ? 'source' : null
}
