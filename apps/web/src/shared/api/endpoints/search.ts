import { parseSearchResults } from '@wisdoverse/nexus-client-core'
import { httpClient } from '../httpClient'

export type { SearchResult } from '@wisdoverse/nexus-client-core'

export const searchApi = {
  async search(query: string, limit = 20) {
    const response = await httpClient.post<unknown>('/search', { query, limit })
    return { ...response, data: parseSearchResults(response.data) }
  },
}
