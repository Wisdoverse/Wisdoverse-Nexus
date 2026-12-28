import { Link } from 'react-router-dom'
import listStyles from '../../shared/styles/ListPage.module.css'
import type { SearchResult } from './searchStore'
import styles from './SearchResultList.module.css'

interface SearchResultListProps {
  results: SearchResult[]
  loading: boolean
}

export function SearchResultList({ results, loading }: SearchResultListProps) {
  if (loading) {
    return <div className={listStyles.status}>Searching...</div>
  }

  if (results.length === 0) {
    return <div className={listStyles.status}>No results found</div>
  }

  return (
    <div className={styles.list}>
      {results.map((result) => (
        <div key={`${result.type}-${result.id}`} className={styles.item}>
          {result.type === 'message' && result.roomId ? (
            <Link to={`/app/rooms/${result.roomId}`} className={styles.link}>
              <span className={styles.type}>Message</span>
              <span className={styles.title}>{result.title}</span>
              {result.snippet && <span className={styles.snippet}>{result.snippet}</span>}
            </Link>
          ) : result.type === 'room' ? (
            <Link to={`/app/rooms/${result.id}`} className={styles.link}>
              <span className={styles.type}>Room</span>
              <span className={styles.title}>{result.title}</span>
            </Link>
          ) : (
            <div className={styles.link}>
              <span className={styles.type}>{result.type === 'message' ? 'Message' : 'Member'}</span>
              <span className={styles.title}>{result.title}</span>
              {result.type === 'message' && result.snippet && <span className={styles.snippet}>{result.snippet}</span>}
            </div>
          )}
        </div>
      ))}
    </div>
  )
}
