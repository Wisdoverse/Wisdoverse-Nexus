import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { createSearchState } from '../../../packages/client-core/src/search.ts'

const cases = new Set()
for (const line of readFileSync(0, 'utf8').trimEnd().split('\n')) {
  const [events, expected] = line.split('\t').map(field => JSON.parse(field))
  const key = JSON.stringify(events)
  assert.equal(events.length, 6, line)
  assert(!cases.has(key), line)
  cases.add(key)
  const requests = new Map()
  let started = 0
  const state = createSearchState(() => requests.get(started).promise, patch => Object.assign(state, patch), String)
  const actual = []
  for (const event of events) {
    if (event === 0) {
      const request = Promise.withResolvers()
      requests.set(++started, request)
      request.done = state.search('same query')
    } else {
      const id = Math.floor(event / 2)
      const request = requests.get(id)
      assert(request && Number.isInteger(event), line)
      requests.delete(id)
      if (event % 2) request.reject(id)
      else request.resolve({ data: [{ id: String(id), type: 'message', title: 'Result' }] })
      await request.done
    }
    const { loading, error, results } = state
    assert.equal(Number(loading) + Number(error !== null) + results.length, 1, line)
    actual.push(loading ? 0 : Number(error ?? results[0].id) * 2 + Number(error !== null))
  }
  assert.equal(started, 3, line)
  assert.equal(requests.size, 0, line)
  assert.deepEqual(actual, expected, line)
}
assert.equal(cases.size, 120)
console.log(`Matched ${cases.size} search schedules against Lean`)
