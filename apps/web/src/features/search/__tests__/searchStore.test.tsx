import { renderToStaticMarkup } from 'react-dom/server'
import { MemoryRouter } from 'react-router-dom'
import { SearchResultList } from '../SearchResultList'
import { testSearchResponses } from '@wisdoverse/nexus-client-core/testing'
import { beforeEach, expect, it, vi } from 'vitest'
import { useSearchStore } from '../searchStore'

const post = vi.hoisted(() => vi.fn())
vi.mock('../../../shared/api/httpClient', () => ({ httpClient: { post } }))

beforeEach(() => useSearchStore.setState(useSearchStore.getInitialState()))

testSearchResponses({ beforeEach, expect, it }, post, useSearchStore.getState)

it('links rooms and messages with a room but leaves members and unscoped messages unlinked', () => {
  const html = renderToStaticMarkup(
    <MemoryRouter>
      <SearchResultList loading={false} results={[
        { id: 'm1', type: 'message', title: 'Agenda', roomId: 'room-1' },
        { id: 'm2', type: 'message', title: 'Note', snippet: 'Excerpt' },
        { id: 'room-2', type: 'room', title: 'Planning' },
        { id: 'u1', type: 'member', title: 'Host', roomId: 'room-3' },
      ]} />
    </MemoryRouter>,
  )
  const list = new DOMParser().parseFromString(html, 'text/html').body
  expect(list.textContent).toBe('MessageAgendaMessageNoteExcerptRoomPlanningMemberHost')
  const links = list.querySelectorAll('a')
  expect(links).toHaveLength(2)
  expect(links[1].getAttribute('href')).toBe('/app/rooms/room-2')
  expect(links[0].textContent).toBe('MessageAgenda')
  expect(links[0].getAttribute('href')).toBe('/app/rooms/room-1')
})
