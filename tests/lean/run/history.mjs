import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { mergeMessageHistory } from '../../../packages/client-core/src/history.ts'

const cases = new Set()
for (const line of readFileSync(0, 'utf8').trimEnd().split('\n')) {
  const [saved, current, positions] = line.split('\t')
  const rows = [...saved, ...current].map((id, index) => Object.freeze({ id, index }))
  const split = [...saved].length
  const actual = mergeMessageHistory(rows.slice(0, split), rows.slice(split))
  assert.deepEqual(actual, JSON.parse(positions).map(i => rows[i]), line)
  cases.add(saved + '\t' + current)
}
assert.equal(cases.size, 31 * 31)
console.log(`Matched ${cases.size} history pairs against Lean`)
