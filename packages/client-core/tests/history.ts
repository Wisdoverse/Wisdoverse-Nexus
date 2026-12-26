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
    const expected = [...saved, ...retained].map((row) => view(row, 'read'))

    await fetch(Promise.resolve(current))
    Object.freeze(read())
    Object.freeze(saved)

    await fetch(Promise.resolve(saved))
    expect(read()).toEqual(expected)
    expect(status()).toEqual({ loading: false, error: null })

    await fetch(Promise.resolve(saved))
    expect(read()).toEqual(expected)
    expect(status()).toEqual({ loading: false, error: null })
  })

  it.each(['refresh', 'revisit', 'disconnect'] as const)(
    'ignores older history completion after a %s',
    async (transition) => {
      connect('room-1')
      let respond!: (messages: Message[]) => void
      let reject!: (error: Error) => void
      const olderSuccess = fetch(new Promise((resolve) => { respond = resolve }))
      const olderFailure = fetch(new Promise((_resolve, rejectRequest) => { reject = rejectRequest }))
      if (transition === 'revisit') {
        connect('room-2')
        connect('room-1')
      }
      if (transition === 'disconnect') disconnect()
      expect(status()).toEqual({ loading: transition === 'refresh', error: null })

      let complete!: (messages: Message[]) => void
      const latest = fetch(new Promise((resolve) => { complete = resolve }))
      reject(new Error('older failure'))
      await olderFailure
      expect(status()).toEqual({ loading: true, error: null })

      const latestMessage = message('latest', 'current visit')
      complete([latestMessage])
      await latest
      respond([message('stale', 'older request')])
      await olderSuccess
      expect(read()).toEqual([view(latestMessage, 'read')])
      expect(status()).toEqual({ loading: false, error: null })
    },
  )

  it('keeps the latest history failure after an older success', async () => {
    connect('room-1')
    let respond!: (messages: Message[]) => void
    const older = fetch(new Promise((resolve) => { respond = resolve }))
    await fetch(Promise.reject(new Error('latest failure')))
    respond([message('stale', 'older request')])
    await older

    expect(read()).toEqual([])
    expect(status()).toEqual({ loading: false, error: 'Failed to fetch messages' })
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
