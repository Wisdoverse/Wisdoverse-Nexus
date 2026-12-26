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
  httpClient: { get: vi.fn() },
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
