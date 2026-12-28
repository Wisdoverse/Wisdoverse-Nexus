import { testSearchResponses } from '@wisdoverse/nexus-client-core/testing'
import { beforeEach, expect, it, vi } from 'vitest'
import { useSearchStore } from '../searchStore'

const post = vi.hoisted(() => vi.fn())
vi.mock('../../../shared/api/httpClient', () => ({ httpClient: { post } }))

beforeEach(() => useSearchStore.setState(useSearchStore.getInitialState()))

testSearchResponses({ expect, it }, async (data, status = 200) => {
  post.mockReset()
  if (status === 200) post.mockResolvedValueOnce({ data })
  else post.mockRejectedValueOnce({ isAxiosError: true, response: { status, data } })
  await useSearchStore.getState().search('agenda', 5)
  expect(post).toHaveBeenCalledExactlyOnceWith('/search', { query: 'agenda', limit: 5 })
  return useSearchStore.getState()
})
