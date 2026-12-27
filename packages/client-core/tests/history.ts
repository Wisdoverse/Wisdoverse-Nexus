type Vitest = Pick<typeof import('vitest'), 'expect' | 'it'>

interface Message {
  id: string
  roomId: string
  sender: string
  text: string
}

interface HistoryStore {
  fetch: (response: Promise<Message[]>, roomId?: string) => Promise<void>
  receive: (message: Message) => void
  read: () => Message[]
  status: () => { loading: boolean; error: string | null }
  connect: (roomId: string) => void
  disconnect: () => void
  view?: (message: Message, status: 'read' | 'delivered') => Message
}

function message(id: string, text: string): Message {
  return { id, roomId: 'room-1', sender: 'nexis:human:peer', text }
}

function ids(prefix: string, count: number): string[] {
  return Array.from({ length: count }, (_, index) => `${prefix}-${index}`)
}

function rows(ids: string[], source: string): Message[] {
  return ids.map((id, index) => message(id, `${source}-${index}`))
}

export function testMessageHistory(
  { expect, it }: Vitest,
  { fetch, receive, read, status, connect, disconnect, view = (message) => message }: HistoryStore,
) {
  async function checkRepeatedRefresh(current: Message[], saved: Message[]) {
    const expected = [...saved, ...current.filter((row) => saved.every((other) => row.id !== other.id))]
      .map((row) => view(row, 'read'))
    const savedIds = saved.map((row) => row.id).join(', ')

    await fetch(Promise.resolve(current))
    Object.freeze(saved)
    for (let attempt = 0; attempt < 2; attempt++) {
      Object.freeze(read())
      await fetch(Promise.resolve(saved))
      expect(read(), `saved IDs [${savedIds}], refresh ${attempt + 1}`).toEqual(expected)
      expect(status()).toEqual({ loading: false, error: null })
    }
  }

  it.each([
    ['empty histories', 0, 0, 0],
    ['empty current history', 0, 3, 0],
    ['empty saved history', 3, 0, 0],
    ['reordered overlap and duplicate IDs', 3, 2, 4],
    ['reordered subset of a larger history', 11, 0, 16],
  ] as const)('preserves %s across repeated refreshes', async (_name, currentCount, newCount, overlapCount) => {
    const shared = ids('shared', overlapCount)
    const currentOnly = ids('current', currentCount)
    const retained = rows([...currentOnly, ...currentOnly.slice(0, 1)], 'retained')
    const current = [...rows([...shared, ...shared.slice(0, 1)], 'stale'), ...retained]
    const saved = rows([...shared.slice().reverse(), ...ids('new', newCount), ...shared.slice(0, 1)], 'saved')
    await checkRepeatedRefresh(current, saved)
  })

  const shortLists = ['', 'a', 'b', 'aa', 'ab', 'ba', 'bb', 'aaa', 'aab', 'aba', 'abb', 'baa', 'bab', 'bba', 'bbb']
  it.each(shortLists)('reconciles all short saved histories with current IDs "%s"', async (currentIds) => {
    for (const savedIds of shortLists) {
      connect('room-1')
      await checkRepeatedRefresh(rows([...currentIds], 'current'), rows([...savedIds], 'saved'))
    }
  })

  function startHistory(outcome: Message[] | Error) {
    let settle!: () => void
    const pending = fetch(new Promise((resolve, reject) => {
      settle = () => {
        if (outcome instanceof Error) reject(outcome)
        else resolve(outcome)
      }
    }))
    return async () => {
      settle()
      await pending
    }
  }

  const completionOrders = [
    ['first', 'second', 'latest'],
    ['first', 'latest', 'second'],
    ['second', 'first', 'latest'],
    ['second', 'latest', 'first'],
    ['latest', 'first', 'second'],
    ['latest', 'second', 'first'],
  ] as const
  const outcomes = ['success', 'failure'] as const
  const refreshCases = (['refresh', 'revisit', 'disconnect'] as const).flatMap((transition) =>
    outcomes.flatMap((firstOutcome) => outcomes.flatMap((latestOutcome) =>
      completionOrders.map((order) => ({ transition, firstOutcome, latestOutcome, order })),
    )),
  )

  it.each(refreshCases)(
    'keeps the latest history after $transition with first $firstOutcome, latest $latestOutcome and order $order',
    async ({ transition, firstOutcome, latestOutcome, order }) => {
      function expectState(messages: Message[], loading: boolean, error: string | null = null) {
        expect(read()).toEqual(messages)
        expect(status()).toEqual({ loading, error })
      }

      connect('room-1')
      const live = message('live', 'before refresh')
      receive(live)
      let history = [view(live, 'delivered')]
      expectState(history, false)

      const olderResponses = [[message('stale', 'older request')], new Error('older failure')]
      if (firstOutcome === 'failure') olderResponses.reverse()
      const first = startHistory(olderResponses[0])
      expectState(history, true)
      const second = startHistory(olderResponses[1])
      expectState(history, true)

      if (transition === 'revisit') {
        connect('room-2')
        expectState([], false)
        connect('room-1')
      }
      if (transition === 'disconnect') disconnect()
      if (transition !== 'refresh') history = []
      expectState(history, transition === 'refresh')

      const latestMessage = message('latest', 'latest request')
      const latest = startHistory(latestOutcome === 'success' ? [latestMessage] : new Error('latest failure'))
      expectState(history, true)

      const complete = { first, second, latest }
      let loading = true
      let error: string | null = null
      for (const request of order) {
        await complete[request]()
        if (request === 'latest') {
          loading = false
          if (latestOutcome === 'success') history = [view(latestMessage, 'read'), ...history]
          else error = 'Failed to fetch messages'
        }
        expectState(history, loading, error)
      }
    },
  )

  it.each((['disconnect', 'revisit'] as const).flatMap((transition) =>
    outcomes.map((outcome) => ({ transition, outcome })),
  ))('ignores stale history $outcome after $transition without a new fetch', async ({ transition, outcome }) => {
    connect('room-1')
    const settle = startHistory(outcome === 'success' ? [message('stale', 'previous visit')] : new Error('stale failure'))
    expect(status()).toEqual({ loading: true, error: null })

    const live = message('live', 'current visit')
    if (transition === 'revisit') {
      connect('room-2')
      connect('room-1')
      receive(live)
    } else {
      disconnect()
    }

    await settle()
    expect(read()).toEqual(transition === 'revisit' ? [view(live, 'delivered')] : [])
    expect(status()).toEqual({ loading: false, error: null })
  })

  it('merges realtime arrivals during a history fetch', async () => {
    let respond!: (messages: Message[]) => void
    const pending = fetch(new Promise((resolve) => { respond = resolve }))
    const arrived = rows(['live-a', 'overlap', 'live-b'], 'realtime')
    for (const row of arrived) receive(row)

    const saved = rows(['saved', 'overlap'], 'history')
    respond(saved)
    await pending

    expect(read()).toEqual([
      ...saved.map((row) => view(row, 'read')),
      view(arrived[0], 'delivered'),
      view(arrived[2], 'delivered'),
    ])
  })
}
