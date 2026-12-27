import { AxiosHeaders, type AxiosResponse } from 'axios'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { MemoryRouter, Route, Routes, useNavigate, type NavigateFunction } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { RoomDetailPage } from '../RoomDetailPage'
import { useRoomsStore } from '../../../entities/room'
import { httpClient } from '../../../shared/api/httpClient'
import { wsClient } from '../../../shared/ws/wsClient'

vi.mock('../../../shared/api/httpClient', () => ({
  httpClient: { get: vi.fn(), post: vi.fn() },
}))

vi.mock('../../../shared/ws/wsClient', () => ({
  wsClient: { connect: vi.fn(), disconnect: vi.fn(), setHandlers: vi.fn() },
}))

function deferResponse() {
  let resolve!: (response: AxiosResponse<unknown>) => void
  let reject!: (error: Error) => void
  const promise = new Promise<AxiosResponse<unknown>>((accept, fail) => {
    resolve = accept
    reject = fail
  })
  return {
    promise,
    resolve: (data: unknown) => resolve({
      data, status: 200, statusText: 'OK', headers: {}, config: { headers: new AxiosHeaders() },
    }),
    reject,
  }
}

const saved = { id: 'saved', roomId: 'a', sender: 'peer', text: 'Saved message' }
const missed = { ...saved, id: 'missed', text: 'Missed message' }

describe('room entry', () => {
  let container: HTMLDivElement
  let root: ReturnType<typeof createRoot>
  let navigate: NavigateFunction

  function Page() {
    navigate = useNavigate()
    return <RoomDetailPage />
  }

  beforeEach(() => {
    vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true)
    Element.prototype.scrollIntoView = vi.fn()
    vi.mocked(httpClient.get).mockReset()
    useRoomsStore.setState({ loading: false, error: null })
    vi.mocked(httpClient.post).mockReset()
    container = document.createElement('div')
    root = createRoot(container)
  })

  afterEach(async () => {
    await act(async () => root.unmount())
    Reflect.deleteProperty(Element.prototype, 'scrollIntoView')
    vi.unstubAllGlobals()
  })

  async function mount() {
    await act(async () => root.render(
      <MemoryRouter initialEntries={['/rooms/a']}>
        <Routes><Route path="/rooms/:roomId" element={<Page />} /><Route path="/" element={null} /></Routes>
      </MemoryRouter>,
    ))
  }

  async function mountActiveRoom() {
    vi.mocked(httpClient.get).mockImplementation((path) => {
      const response = deferResponse()
      response.resolve(path.endsWith('/messages') ? [] : { id: path.split('/').at(-1), name: 'Room', messages: [] })
      return response.promise
    })
    await mount()
    await act(async () => vi.mocked(wsClient.setHandlers).mock.calls[0][0].onStateChange?.('connected'))
    return container.querySelector<HTMLInputElement>('input')!
  }

  function typeDraft(input: HTMLInputElement, text: string) {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, text)
    input.dispatchEvent(new Event('input', { bubbles: true }))
  }

  function pressEnter(input: HTMLInputElement, options: KeyboardEventInit = {}) {
    input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, ...options }))
  }

  it.each(['success', 'failure'] as const)('sends trimmed drafts and keeps a new draft after a send %s', async (outcome) => {
    const input = await mountActiveRoom()
    const first = deferResponse()
    const second = deferResponse()
    vi.mocked(httpClient.post).mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise)
    const send = container.querySelector<HTMLButtonElement>('button')!

    await act(async () => typeDraft(input, '   '))
    await act(async () => send.click())
    expect(httpClient.post).not.toHaveBeenCalled()
    expect(input.value).toBe('   ')

    await act(async () => typeDraft(input, '  First message  '))
    await act(async () => {
      send.click()
      pressEnter(input)
    })
    expect(httpClient.post).toHaveBeenCalledExactlyOnceWith('/messages', {
      roomId: 'a', text: 'First message', clientMessageId: expect.any(String),
    })
    expect(input.value).toBe('')

    await act(async () => typeDraft(input, '  Second message  '))
    await act(async () => {
      if (outcome === 'success') first.resolve({ ...saved, text: 'First message' })
      else first.reject(new Error('Send unavailable'))
    })
    expect(container.querySelector('input')?.value).toBe('  Second message  ')

    await act(async () => pressEnter(input, { isComposing: true }))
    expect(httpClient.post).toHaveBeenCalledTimes(1)
    expect(input.value).toBe('  Second message  ')

    await act(async () => pressEnter(input))
    expect(httpClient.post).toHaveBeenNthCalledWith(2, '/messages', {
      roomId: 'a', text: 'Second message', clientMessageId: expect.any(String),
    })
    expect(input.value).toBe('')
    await act(async () => second.resolve({ ...missed, text: 'Second message' }))
  })

  it('keeps a draft while peer messages arrive and an existing message status changes', async () => {
    const input = await mountActiveRoom()
    const { onMessage } = vi.mocked(wsClient.setHandlers).mock.calls[0][0]
    await act(async () => typeDraft(input, 'Unsent draft'))

    await act(async () => onMessage?.({ type: 'message', payload: saved }))
    expect(container.querySelector('#message-saved')?.textContent).toContain('Saved message')
    expect(container.querySelector('#message-saved span:last-child')?.textContent).toBe('read')
    await act(async () => onMessage?.({ type: 'message', payload: missed }))
    expect(container.querySelector('#message-missed')?.textContent).toContain('Missed message')
    expect(container.querySelector('input')?.value).toBe('Unsent draft')

    await act(async () => onMessage?.({
      type: 'message_status', payload: { messageId: saved.id, status: 'delivered' },
    }))
    expect(container.querySelector('#message-saved span:last-child')?.textContent).toBe('delivered')
    expect(container.querySelector('#message-missed span:last-child')?.textContent).toBe('read')
    expect(container.querySelector('input')?.value).toBe('Unsent draft')
  })

  it('refreshes timestamps for already-read messages when the time zone changes before an arrival', async () => {
    let timeZone = 'UTC'
    const resolveOptions = Intl.DateTimeFormat.prototype.resolvedOptions
    const resolvedOptions = vi.spyOn(Intl.DateTimeFormat.prototype, 'resolvedOptions').mockImplementation(function (
      this: Intl.DateTimeFormat,
    ) {
      return { ...resolveOptions.call(this), timeZone }
    })
    const formatTime = Date.prototype.toLocaleTimeString
    const toLocaleTimeString = vi.spyOn(Date.prototype, 'toLocaleTimeString').mockImplementation(function (this: Date) {
      return formatTime.call(this, 'en-US', { timeZone })
    })
    const timestamp = '2026-10-01T12:00:00Z'

    try {
      await mountActiveRoom()
      const { onMessage } = vi.mocked(wsClient.setHandlers).mock.calls[0][0]
      await act(async () => onMessage?.({ type: 'message', payload: { ...saved, timestamp } }))
      expect(container.querySelector('#message-saved span:first-child')?.textContent).toBe('12:00:00 PM')
      expect(container.querySelector('#message-saved span:last-child')?.textContent).toBe('read')

      timeZone = 'America/Los_Angeles'
      await act(async () => onMessage?.({ type: 'message', payload: { ...missed, timestamp } }))
      expect(container.querySelector('#message-missed span:first-child')?.textContent).toBe('5:00:00 AM')
      expect(container.querySelector('#message-saved span:first-child')?.textContent).toBe('5:00:00 AM')
    } finally {
      toLocaleTimeString.mockRestore()
      resolvedOptions.mockRestore()
    }
  })

  it('keeps the active draft through history refresh and resets it on room navigation', async () => {
    const input = await mountActiveRoom()
    const handlers = vi.mocked(wsClient.setHandlers).mock.calls[0][0]
    await act(async () => typeDraft(input, 'Unsent draft'))
    await act(async () => handlers.onStateChange?.('reconnecting'))
    const refresh = deferResponse()
    vi.mocked(httpClient.get).mockReturnValueOnce(refresh.promise)
    await act(async () => handlers.onStateChange?.('connected'))
    await act(async () => refresh.resolve([missed]))
    expect(container.textContent).toContain('Missed message')
    expect(container.querySelector('input')?.value).toBe('Unsent draft')

    await act(async () => { void navigate('/rooms/b') })
    expect(container.querySelector('input')?.value).toBe('')
    await act(async () => { void navigate('/rooms/a') })
    expect(container.querySelector('input')?.value).toBe('')
    expect(httpClient.post).not.toHaveBeenCalled()
  })

  it.each(['offline snapshot', 'admission pending', 'admission complete'])('shows metadata and reconciled messages with %s', async (first) => {
    const details = deferResponse()
    const history = deferResponse()
    vi.mocked(httpClient.get).mockImplementation((path) =>
      (path === '/rooms/a' ? details.promise : history.promise),
    )
    await mount()
    expect(vi.mocked(httpClient.get).mock.calls.map(([path]) => path)).toEqual(['/rooms/a'])

    const showDetails = () => act(async () => details.resolve({ id: 'a', name: 'Room A', messages: [saved] }))
    if (first === 'offline snapshot') {
      await showDetails()
      expect(container.textContent).toContain('Saved message')
    }

    await act(async () => vi.mocked(wsClient.setHandlers).mock.calls[0][0].onStateChange?.('connected'))
    expect(httpClient.get).toHaveBeenLastCalledWith('/rooms/a/messages')
    if (first === 'admission pending') await showDetails()
    await act(async () => history.resolve([{ ...saved, text: 'Updated message' }, missed]))
    if (first === 'admission complete') await showDetails()

    expect(container.querySelector('h2')?.textContent).toBe('Room A')
    expect(container.textContent).toContain('Updated message')
    expect(container.textContent).toContain('Missed message')
    expect(container.textContent).not.toContain('Saved message')
    expect(useRoomsStore.getState().currentRoom).toEqual({ id: 'a', name: 'Room A' })
  })

  it.each(['success', 'failure'])('keeps waiting for room details after a late list %s', async (outcome) => {
    const list = deferResponse()
    const details = deferResponse()
    vi.mocked(httpClient.get).mockImplementation((path) =>
      (path === '/rooms' ? list : details).promise,
    )
    const listing = useRoomsStore.getState().fetchRooms()
    await mount()
    await act(async () => {
      if (outcome === 'success') list.resolve({ rooms: [], total: 0 })
      else list.reject(new Error('List unavailable'))
      await listing
    })
    expect(container.textContent).toBe('Loading...')
    await act(async () => details.resolve({ id: 'a', name: 'Room A', messages: [saved] }))
    expect(container.querySelector('h2')?.textContent).toBe('Room A')
    expect(container.textContent).toContain('Saved message')
  })

  it('reports a failure for the active room even while the list loads', async () => {
    useRoomsStore.setState({ loading: true })
    vi.mocked(httpClient.get).mockRejectedValueOnce(new Error('Room unavailable'))
    await mount()
    expect(container.textContent).toBe('Room not found')
    expect(useRoomsStore.getState().loading).toBe(true)
  })

  it.each(['success', 'failure'])('ignores a stale detail %s after returning to the same room and leaving', async (outcome) => {
    const first = deferResponse()
    const second = deferResponse()
    const latest = deferResponse()
    const roomA = [first, latest]
    vi.mocked(httpClient.get).mockImplementation((path) =>
      (path === '/rooms/a' ? roomA.shift()! : second).promise,
    )
    await mount()
    await act(async () => { void navigate('/rooms/b') })
    await act(async () => { void navigate('/rooms/a') })
    await act(async () => latest.resolve({ id: 'a', name: 'Current room', messages: [] }))
    await act(async () => {
      if (outcome === 'success') first.resolve({ id: 'a', name: 'Old room', messages: [] })
      else first.reject(new Error('Old failure'))
    })
    expect(useRoomsStore.getState()).toMatchObject({
      currentRoom: { id: 'a', name: 'Current room' }, detailFailed: false, error: null,
    })

    await act(async () => { void navigate('/rooms/b') })
    expect(container.querySelector('h2')).toBeNull()
    expect(container.querySelector('input')).toBeNull()
    await act(async () => { void navigate('/') })
    await act(async () => {
      if (outcome === 'success') second.resolve({ id: 'b', name: 'Other room', messages: [] })
      else second.reject(new Error('Failure after leaving'))
    })
    expect(useRoomsStore.getState()).toMatchObject({ currentRoom: null, detailFailed: false, error: null })
  })
})
