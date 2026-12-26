import { beforeEach, describe, expect, it, vi } from 'vitest'
import { AxiosHeaders, type AxiosResponse } from 'axios'
import { testMessageHistory } from '@wisdoverse/nexus-client-core/testing'

vi.mock('../../../entities/session', () => ({
  useAuthStore: {
    getState: () => ({ memberId: 'member-42' }),
  },
}))

vi.mock('../../../shared/api/endpoints/messages', () => ({
  messagesApi: {
    list: vi.fn(),
    send: vi.fn(),
  },
}))

import { useMessagesStore } from '../messagesStore'
import { messagesApi } from '../../../shared/api/endpoints/messages'

vi.mock('../../../shared/ws/wsClient', () => ({
  wsClient: { connect: vi.fn(), disconnect: vi.fn(), setHandlers: vi.fn() },
}))

function axiosResponse<T>(data: T): AxiosResponse<T> {
  return {
    data,
    status: 200,
    statusText: 'OK',
    headers: {},
    config: { headers: new AxiosHeaders() },
  }
}

describe('messagesStore', () => {
  beforeEach(() => {
    vi.mocked(messagesApi.list).mockReset()
    vi.mocked(messagesApi.send).mockReset()
    useMessagesStore.getState().connect('room-1')
  })

  testMessageHistory({ expect, it }, {
    fetch: (response, roomId = 'room-1') => {
      vi.mocked(messagesApi.list).mockImplementationOnce(async () => axiosResponse(await response))
      return useMessagesStore.getState().fetchMessages(roomId)
    },
    receive: (message) => useMessagesStore.getState().handleRealtimeEvent({ type: 'message', payload: message }),
    read: () => useMessagesStore.getState().messages,
    status: () => {
      const { loading, error } = useMessagesStore.getState()
      return { loading, error }
    },
    connect: useMessagesStore.getState().connect,
    disconnect: useMessagesStore.getState().disconnect,
  })

  it('fetches messages into store', async () => {
    vi.mocked(messagesApi.list).mockResolvedValueOnce(
      axiosResponse([
        {
          id: 'msg-1',
          roomId: 'room-1',
          sender: 'member-42',
          text: 'hello',
          timestamp: new Date().toISOString(),
        },
      ]),
    )

    await useMessagesStore.getState().fetchMessages('room-1')

    expect(messagesApi.list).toHaveBeenCalledWith('room-1')
    expect(useMessagesStore.getState().messages).toHaveLength(1)
    expect(useMessagesStore.getState().messages[0].text).toBe('hello')
  })

  it('appends sent message on success', async () => {
    vi.mocked(messagesApi.send).mockResolvedValueOnce(
      axiosResponse({
        id: 'msg-2',
        roomId: 'room-1',
        sender: 'member-42',
        text: 'new message',
        timestamp: new Date().toISOString(),
      }),
    )

    await useMessagesStore.getState().sendMessage('room-1', 'new message')

    expect(messagesApi.send).toHaveBeenCalledWith('room-1', 'member-42', 'new message')
    expect(useMessagesStore.getState().messages).toHaveLength(1)
    expect(useMessagesStore.getState().messages[0].text).toBe('new message')
  })

  it.each(['success', 'failure'] as const)('ignores an old send %s after returning to the room', async (outcome) => {
    const store = useMessagesStore.getState()
    let complete!: () => void
    vi.mocked(messagesApi.send).mockImplementationOnce(() => new Promise((resolve, reject) => {
      complete = () => {
        if (outcome === 'failure') reject(new Error('old failure'))
        else resolve(axiosResponse({ id: 'old', roomId: 'room-1', sender: 'member-42', text: 'old' }))
      }
    }))
    const oldSend = store.sendMessage('room-1', 'old')
    store.connect('room-2')
    store.connect('room-1')
    expect(useMessagesStore.getState().sending).toBe(false)
    let finish!: () => void
    vi.mocked(messagesApi.send).mockImplementationOnce(() => new Promise((resolve) => {
      finish = () => resolve(axiosResponse({ id: 'new', roomId: 'room-1', sender: 'member-42', text: 'new' }))
    }))
    const newSend = store.sendMessage('room-1', 'new')

    complete()
    await oldSend
    expect(useMessagesStore.getState()).toMatchObject({ sending: true, error: null, messages: [] })

    finish()
    await newSend
    expect(useMessagesStore.getState().messages.map((message) => message.id)).toEqual(['new'])
  })
})
