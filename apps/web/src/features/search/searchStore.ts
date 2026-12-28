import { searchErrorMessage } from '@wisdoverse/nexus-client-core'
import { isAxiosError } from 'axios'
import { create } from 'zustand'
import { searchApi, type SearchResult } from '../../shared/api/endpoints/search'

export type { SearchResult }

interface SearchState {
  query: string
  results: SearchResult[]
  loading: boolean
  error: string | null
  search: (query: string, limit?: number) => Promise<void>
}

export const useSearchStore = create<SearchState>((set) => ({
  query: '',
  results: [],
  loading: false,
  error: null,

  search: async (query, limit) => {
    set({ loading: true, error: null, query })
    try {
      const response = await searchApi.search(query, limit)
      set({ results: response.data, loading: false })
    } catch (error) {
      const response = isAxiosError<unknown>(error) ? error.response : undefined
      set({ results: [], error: searchErrorMessage(response?.status, response?.data), loading: false })
    }
  },
}))
