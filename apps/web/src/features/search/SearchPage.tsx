import { useState } from 'react'
import listStyles from '../../shared/styles/ListPage.module.css'
import { useSearchStore } from './searchStore'
import { SearchBar } from './SearchBar'
import { SearchResultList } from './SearchResultList'
import styles from './SearchPage.module.css'

export function SearchPage() {
  const { results, loading, error, search } = useSearchStore()
  const [query, setQuery] = useState('')

  const handleSearch = (q: string) => {
    setQuery(q)
    if (q.trim()) {
      search(q.trim())
    }
  }

  return (
    <div className={listStyles.container}>
      <div className={listStyles.header}>
        <h2>Search</h2>
      </div>

      <SearchBar onSearch={handleSearch} />

      {error && <div className={`${listStyles.error} ${styles.error}`}>{error}</div>}

      {query.trim() && !error && (
        <SearchResultList results={results} loading={loading} />
      )}
    </div>
  )
}

export default SearchPage
