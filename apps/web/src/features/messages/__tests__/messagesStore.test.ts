import { beforeEach, describe, expect, it, vi } from 'vitest'
import { AxiosHeaders, type AxiosResponse } from 'axios'
import { testMessageHistory } from '@wisdoverse/nexus-client-core/testing'
import { useMessagesStore, type Message } from '../messagesStore'
import { resetAuthStore, useAuthStore } from '../../../entities/session'
import { httpClient } from '../../../shared/api/httpClient'

vi.mock('../../../shared/api/httpClient', () => ({
  httpClient: {
    get: vi.fn(),
    post: vi.fn(),
  },
}))

vi.mock('../../../shared/ws/wsClient', () => ({
  wsClient: { connect: vi.fn(), disconnect: vi.fn(), setHandlers: vi.fn() },
}))

function axiosResponse<T>(data: T): AxiosResponse<T> {
  return { data, status: 200, statusText: 'OK', headers: {}, config: { headers: new AxiosHeaders() } }
}

function fetchHistory(response: Promise<Message[]>, roomId = 'room-1') {
  vi.mocked(httpClient.get).mockImplementationOnce(async () => axiosResponse(await response))
  return useMessagesStore.getState().fetchMessages(roomId)
}

describe('messagesStore', () => {
  beforeEach(() => {
    resetAuthStore()
    useAuthStore.getState().login({
      token: 'token',
      memberId: 'nexis:human:tester',
      tenantId: 'tenant-1',
    })

    useMessagesStore.getState().disconnect()
    vi.mocked(httpClient.post).mockReset()
    vi.mocked(httpClient.get).mockReset()
  })

  testMessageHistory({ expect, it }, {
    fetch: fetchHistory,
    receive: (message) => useMessagesStore.getState().handleRealtimeEvent({ type: 'message', payload: message }),
    read: () => useMessagesStore.getState().messages,
    status: () => {
      const { loading, error } = useMessagesStore.getState()
      return { loading, error }
    },
    connect: useMessagesStore.getState().connect,
    disconnect: useMessagesStore.getState().disconnect,
    view: (message, deliveryStatus) => ({ ...message, deliveryStatus }),
  })

  it('keeps failed and pending messages in order when history arrives', async () => {
    const store = useMessagesStore.getState()
    store.setConnectionState('connected')
    vi.mocked(httpClient.post).mockRejectedValueOnce(new Error('network'))
    await store.sendMessage('room-1', 'failed')
    store.setConnectionState('disconnected')

    let respond!: (messages: Message[]) => void
    const pending = fetchHistory(new Promise((resolve) => { respond = resolve }))
    await store.sendMessage('room-1', 'pending')
    const incoming = { id: 'next', roomId: 'room-1', sender: 'nexis:human:peer', text: 'next' }
    store.handleRealtimeEvent({ type: 'message', payload: incoming })
    const { messages: [failed, queued], offlineQueue } = useMessagesStore.getState()
    expect(failed.deliveryStatus).toBe('failed')
    expect(queued.deliveryStatus).toBe('sending')
    expect(useMessagesStore.getState().unreadCount).toBe(1)

    const saved = { ...incoming, id: 'saved', text: 'saved' }
    respond([saved])
    await pending

    expect(useMessagesStore.getState()).toMatchObject({
      loading: false,
      unreadCount: 0,
      offlineQueue,
    })
    expect(useMessagesStore.getState().messages).toEqual([
      { ...saved, deliveryStatus: 'read' },
      failed,
      queued,
      { ...incoming, deliveryStatus: 'delivered' },
    ])
  })

  it('queues outgoing messages while offline and flushes them when recovered', async () => {
    vi.mocked(httpClient.post).mockResolvedValueOnce(axiosResponse({
      id: 'server-1', roomId: 'room-1', sender: 'nexis:human:tester', text: 'hello',
      timestamp: new Date().toISOString(),
    }))

    await useMessagesStore.getState().sendMessage('room-1', 'hello')

    const queued = useMessagesStore.getState().messages[0]
    expect(queued.deliveryStatus).toBe('sending')

    await useMessagesStore.getState().flushOfflineQueue()

    const delivered = useMessagesStore.getState().messages[0]
    expect(delivered.deliveryStatus).toBe('delivered')
    expect(delivered.id).toBe('server-1')
  })

  it('marks message as failed when sending fails online', async () => {
    useMessagesStore.getState().setConnectionState('connected')
    vi.mocked(httpClient.post).mockRejectedValueOnce(new Error('network'))

    await useMessagesStore.getState().sendMessage('room-1', 'oops')

    const failed = useMessagesStore.getState().messages[0]
    expect(failed.deliveryStatus).toBe('failed')
    expect(useMessagesStore.getState().offlineQueue[0].clientId).toBe(failed.id)
  })

  it.each([
    ['direct', 'delivered'], ['queued', 'delivered'],
    ['direct', 'failed'], ['queued', 'failed'],
  ] as const)('keeps the %s result when a subscriber throws on %s', async (mode, outcome) => {
    const store = useMessagesStore.getState()
    const saved = { id: 'saved', roomId: 'room-1', sender: 'nexis:human:tester', text: 'hello' }
    const post = vi.mocked(httpClient.post)
    if (outcome === 'failed') post.mockRejectedValueOnce(new Error('response lost'))
    post.mockResolvedValueOnce(axiosResponse(saved))
    if (mode === 'queued') await store.sendMessage(saved.roomId, saved.text)
    else store.setConnectionState('connected')

    const notificationError = new Error('subscriber failed')
    const unsubscribe = useMessagesStore.subscribe(({ messages }) => {
      if (messages[0]?.deliveryStatus !== outcome) return
      unsubscribe()
      throw notificationError
    })
    try {
      const delivery = mode === 'queued' ? store.flushOfflineQueue() : store.sendMessage(saved.roomId, saved.text)
      await expect(delivery).rejects.toBe(notificationError)
    } finally {
      unsubscribe()
    }

    if (outcome === 'failed') {
      const { messages, offlineQueue, error } = useMessagesStore.getState()
      const clientId = messages[0].id
      expect(messages[0].deliveryStatus).toBe('failed')
      expect(offlineQueue).toEqual([{ roomId: saved.roomId, text: saved.text, clientId }])
      expect(error).toBe(mode === 'queued' ? 'Failed to resend queued messages' : 'Failed to send message')
      const request = { roomId: saved.roomId, text: saved.text, clientMessageId: clientId }
      await store.flushOfflineQueue()
      expect(post.mock.calls.map((call) => call[1])).toEqual([request, request])
    }
    expect(useMessagesStore.getState()).toMatchObject({
      messages: [{ ...saved, deliveryStatus: 'delivered' }],
      offlineQueue: [],
      error: null,
    })
    await store.flushOfflineQueue()
    expect(post).toHaveBeenCalledTimes(outcome === 'failed' ? 2 : 1)
  })

  it('flushes each key once and keeps the confirmed message when its websocket echo arrives first', async () => {
    let acknowledge!: (response: AxiosResponse<Message>) => void
    vi.mocked(httpClient.post).mockImplementationOnce(() => new Promise((resolve) => { acknowledge = resolve }))
    await useMessagesStore.getState().sendMessage('room-1', 'hello')
    const firstFlush = useMessagesStore.getState().flushOfflineQueue()
    await useMessagesStore.getState().flushOfflineQueue()
    const saved = { id: 'saved', roomId: 'room-1', sender: 'nexis:human:tester', text: 'hello' }
    useMessagesStore.getState().handleRealtimeEvent({ type: 'message', payload: saved })
    acknowledge(axiosResponse(saved))
    await firstFlush
    expect(httpClient.post).toHaveBeenCalledTimes(1)
    expect(useMessagesStore.getState().messages).toEqual([{ ...saved, deliveryStatus: 'delivered' }])
    expect(useMessagesStore.getState().offlineQueue).toHaveLength(0)
  })

  it.each([0, 1, 2])('skips confirmed sends across overlapping flushes with %i failed attempts', async (failures) => {
    const store = useMessagesStore.getState()
    const first = { id: 'first', roomId: 'room-1', sender: 'tester', text: 'first' }
    const second = { ...first, id: 'second', text: 'second' }
    const third = { ...first, id: 'third', text: 'third' }
    let acknowledge!: (response: AxiosResponse<Message>) => void
    const post = vi.mocked(httpClient.post)
    post.mockImplementationOnce(() => new Promise((resolve) => { acknowledge = resolve }))
    if (failures > 0) post.mockRejectedValueOnce(new Error('response lost'))
    else post.mockResolvedValueOnce(axiosResponse(second))
    post.mockResolvedValueOnce(axiosResponse(third))
    if (failures > 1) post.mockRejectedValueOnce(new Error('still unavailable'))
    post.mockResolvedValue(axiosResponse(second))

    const now = vi.spyOn(Date, 'now').mockReturnValue(123)
    const random = vi.spyOn(Math, 'random').mockReturnValue(0.5)
    try {
      await store.sendMessage('room-1', first.text)
      await store.sendMessage('room-1', second.text)
    } finally {
      random.mockRestore()
      now.mockRestore()
    }
    const firstFlush = store.flushOfflineQueue()
    await store.sendMessage('room-1', third.text)
    const queue = useMessagesStore.getState().offlineQueue
    await store.flushOfflineQueue()
    acknowledge(axiosResponse(first))
    await firstFlush

    expect(queue[0].clientId).not.toBe(queue[1].clientId)
    if (failures === 2) {
      expect(useMessagesStore.getState().offlineQueue).toEqual([queue[1]])
      expect(useMessagesStore.getState().messages[1].deliveryStatus).toBe('failed')
      await store.flushOfflineQueue()
    }

    const requests = queue.map(({ clientId, roomId, text }) => ({ clientMessageId: clientId, roomId, text }))
    expect(post.mock.calls.map((call) => call[1])).toEqual([...requests, ...Array(failures).fill(requests[1])])
    expect(useMessagesStore.getState().messages).toEqual(
      [first, second, third].map((message) => ({ ...message, deliveryStatus: 'delivered' })),
    )
    expect(useMessagesStore.getState().offlineQueue).toHaveLength(0)
  })

  it('marks unread peer messages as read and keeps unchanged messages', () => {
    const store = useMessagesStore.getState()
    const peer = { id: 'msg-1', roomId: 'room-1', sender: 'nexis:human:peer', text: 'ping' }
    store.setMessages([{ ...peer, id: 'history' }])
    store.addMessage({ ...peer, id: 'mine', sender: 'nexis:human:tester', text: 'hello' })
    store.handleRealtimeEvent({ type: 'message', payload: peer })

    const [history, mine, incoming] = useMessagesStore.getState().messages
    expect(useMessagesStore.getState().unreadCount).toBe(1)

    store.markAllRead()

    const { messages, unreadCount } = useMessagesStore.getState()
    expect(unreadCount).toBe(0)
    expect(messages[0]).toBe(history)
    expect(messages[1]).toBe(mine)
    expect(messages[2]).toEqual({ ...incoming, deliveryStatus: 'read' })
    expect(incoming.deliveryStatus).toBe('delivered')
  })

  it('ignores a failed send after returning to the same room', async () => {
    const store = useMessagesStore.getState()
    store.connect('room-1')
    store.setConnectionState('connected')
    let reject!: (error: Error) => void
    vi.mocked(httpClient.post).mockReturnValueOnce(new Promise((_resolve, fail) => { reject = fail }))
    const sending = store.sendMessage('room-1', 'old')
    store.handleRealtimeEvent({
      type: 'message',
      payload: { id: 'peer', roomId: 'room-1', sender: 'nexis:human:peer', text: 'old' },
    })
    expect(useMessagesStore.getState().unreadCount).toBe(1)
    store.disconnect()
    store.connect('room-1')
    await store.sendMessage('room-1', 'new')
    const { offlineQueue } = useMessagesStore.getState()

    reject(new Error('old failure'))
    await sending
    expect(useMessagesStore.getState()).toMatchObject({ error: null, unreadCount: 0, offlineQueue })
  })

  it.each(['success', 'failure'] as const)('stops an old queue flush after its first %s', async (outcome) => {
    const store = useMessagesStore.getState()
    store.connect('room-1')
    await store.sendMessage('room-1', 'first')
    await store.sendMessage('room-1', 'second')
    let complete!: () => void
    vi.mocked(httpClient.post).mockImplementationOnce(() => new Promise((resolve, reject) => {
      complete = () => {
        if (outcome === 'failure') reject(new Error('old failure'))
        else resolve(axiosResponse({ id: 'saved', roomId: 'room-1', sender: 'tester', text: 'first' }))
      }
    }))
    const flushing = store.flushOfflineQueue()
    store.connect('room-2')
    store.connect('room-1')
    store.setConnectionState('connected')
    vi.mocked(httpClient.post).mockRejectedValueOnce(new Error('current failure'))
    await store.sendMessage('room-1', 'current')
    const { messages, offlineQueue } = useMessagesStore.getState()

    complete()
    await flushing
    expect(httpClient.post).toHaveBeenCalledTimes(2)
    expect(useMessagesStore.getState()).toMatchObject({ messages, offlineQueue, error: 'Failed to send message' })
  })
})
