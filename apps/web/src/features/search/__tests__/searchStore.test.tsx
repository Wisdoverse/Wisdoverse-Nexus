import { renderToStaticMarkup } from 'react-dom/server'
import { MemoryRouter } from 'react-router-dom'
import { SearchResultList } from '../SearchResultList'
import { testSearchResponses } from '@wisdoverse/nexus-client-core/testing'
import { beforeEach, expect, it, vi } from 'vitest'
import { useSearchStore } from '../searchStore'

const post = vi.hoisted(() => vi.fn())
vi.mock('../../../shared/api/httpClient', () => ({ httpClient: { post } }))

beforeEach(() => {
  post.mockReset()
  useSearchStore.setState(useSearchStore.getInitialState())
})

testSearchResponses({ expect, it }, async (response, status = 200) => {
  post.mockImplementationOnce(async () => {
    const data = await response
    if (status === 200) return { data }
    throw { isAxiosError: true, response: { status, data } }
  })
  const before = post.mock.calls.length
  const pending = useSearchStore.getState().search('agenda', 5)
  expect(post.mock.calls.slice(before)).toEqual([['/search', { query: 'agenda', limit: 5 }]])
  await pending
  return useSearchStore.getState()
})

it('labels both messages and links only the one with a room', () => {
  const html = renderToStaticMarkup(
    <MemoryRouter>
      <SearchResultList loading={false} results={[
        { id: 'm1', type: 'message', title: 'Agenda', roomId: 'room-1' },
        { id: 'm2', type: 'message', title: 'Note' },
      ]} />
    </MemoryRouter>,
  )
  const list = new DOMParser().parseFromString(html, 'text/html').body
  expect(list.textContent).toBe('MessageAgendaMessageNote')
  const links = list.querySelectorAll('a')
  expect(links).toHaveLength(1)
  expect(links[0].textContent).toBe('MessageAgenda')
  expect(links[0].getAttribute('href')).toBe('/app/rooms/room-1')
})
