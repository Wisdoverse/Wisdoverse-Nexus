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
