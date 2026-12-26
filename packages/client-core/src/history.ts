export function mergeMessageHistory<T extends { id: string }>(
  saved: readonly T[],
  current: readonly T[],
): T[] {
  if (saved.length === 0) return [...current]

  const merged = [...saved]
  if (current.length === 0) return merged

  const savedIds = new Set<string>()
  for (const message of saved) savedIds.add(message.id)
  for (const message of current) {
    if (!savedIds.has(message.id)) merged.push(message)
  }
  return merged
}
