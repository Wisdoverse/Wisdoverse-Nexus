import type { Mock } from 'vitest'

type Vitest = Pick<typeof import('vitest'), 'beforeEach' | 'expect' | 'it'>

const roomId = 'c0d812ee-5007-4b1a-8a11-e12b590b43e6'
const first = { id: '98ed18e7-0246-4478-b387-0fe7e307b7c1', score: 0.9, content: 'Agenda', room_id: roomId }
const second = { id: '86a71448-c40d-48e8-9d8c-a0f52ba3a625', score: 0.7, content: 'Note' }
const linked = { id: first.id, type: 'message', title: 'Agenda', roomId }
const standalone = { id: second.id, type: 'message', title: 'Note' }
const legacy = [
  { id: roomId, type: 'room', title: 'Planning' },
  { id: 'member-1', type: 'member', title: 'Example member' },
  { ...linked, snippet: 'Message excerpt' },
]

export function testSearchResponses(
  { beforeEach, expect, it }: Vitest,
  post: Mock,
  getState: () => { results: unknown[]; search: (query: string, limit: number) => Promise<void> },
) {
  beforeEach(() => {
    post.mockReset()
  })

  async function search(response: unknown, status = 200) {
    post.mockImplementationOnce(async () => {
      const data = await response
      if (status === 200) return { data }
      throw { isAxiosError: true, response: { status, data } }
    })
    const before = post.mock.calls.length
    const pending = getState().search('agenda', 5)
    expect(post.mock.calls.slice(before)).toEqual([['/search', { query: 'agenda', limit: 5 }]])
    await pending
    return getState()
  }

  it.each([
    { results: [], expected: [] },
    { results: [first], expected: [linked] },
    { results: [second], expected: [standalone] },
    { results: [first, second], expected: [linked, standalone] },
    { results: [second, first], expected: [standalone, linked] },
  ])('keeps message order and room links for response %#', async ({ results, expected }) => {
    const state = await search({ query: 'agenda', results, total: results.length })
    expect(state.results).toStrictEqual(expected)
    expect(state).toMatchObject({ loading: false, error: null })
  })

  it('preserves legacy arrays and clears stale hits on an invalid response', async () => {
    const invalidHits = [null, legacy[0], { ...second, id: 1 }, { ...second, id: 'm2' },
      { ...second, room_id: 'room' }, { ...second, content: {} }, { ...second, score: null }]
    const invalid = [
      null, [{}], [{ ...linked, snippet: 7 }], [{ ...standalone, roomId: 7 }],
      { query: 'agenda', total: 1, results: [] }, { results: [], total: 0 },
      ...invalidHits.map(hit => ({ query: 'agenda', results: [first, hit], total: 2 })),
    ]
    for (const bad of invalid) {
      expect(await search(legacy)).toMatchObject({ results: legacy, error: null })
      expect(await search(bad)).toMatchObject({ results: [], loading: false, error: 'Search failed' })
    }
  })

  it.each([
    [503, 'SEARCH_UNAVAILABLE', 'Search is not configured'],
    [503, 'OTHER_ERROR', 'Search failed'],
    [500, 'SEARCH_UNAVAILABLE', 'Search failed'],
  ] as const)('reports HTTP %i with code %s', async (status, code, error) => {
    expect(await search({ code }, status)).toMatchObject({ results: [], loading: false, error })
  })

  function startSearch(data: unknown, status: number) {
    let respond!: (data: unknown) => void
    const pending = search(new Promise<unknown>(resolve => { respond = resolve }), status)
    return () => {
      respond(data)
      return pending
    }
  }

  it.each([
    [200, true],
    [503, true],
    [200, false],
    [503, false],
  ] as const)('ignores a superseded HTTP %i response for the same query (latest pending: %s)',
    async (status, latestPending) => {
      const unavailable = { code: 'SEARCH_UNAVAILABLE' }
      const finishOlder = status === 200
        ? startSearch({ query: 'agenda', results: [first], total: 1 }, 200)
        : startSearch(unavailable, 503)
      const finishLatest = status === 200
        ? startSearch(unavailable, 503)
        : startSearch({ query: 'agenda', results: [second], total: 1 }, 200)
      const latestState = status === 200
        ? { results: [], loading: false, error: 'Search is not configured' }
        : { results: [standalone], loading: false, error: null }

      const [finishFirst, finishSecond] = latestPending
        ? [finishOlder, finishLatest]
        : [finishLatest, finishOlder]
      const firstState = await finishFirst()
      const secondState = await finishSecond()

      expect(firstState).toMatchObject(latestPending
        ? { results: [], loading: true, error: null }
        : latestState)
      expect(secondState).toMatchObject(latestState)
    },
  )
}
