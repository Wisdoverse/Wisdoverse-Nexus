import { createSearchState, searchErrorMessage, type SearchState } from '@wisdoverse/nexus-client-core'
import { isAxiosError } from 'axios'
import { create } from 'zustand'
import { searchApi } from '../../shared/api/endpoints/search'

export type { SearchResult } from '../../shared/api/endpoints/search'

export const useSearchStore = create<SearchState>((set) =>
  createSearchState(searchApi.search, set, (error) => {
    const response = isAxiosError<unknown>(error) ? error.response : undefined
    return searchErrorMessage(response?.status, response?.data)
  }),
)
