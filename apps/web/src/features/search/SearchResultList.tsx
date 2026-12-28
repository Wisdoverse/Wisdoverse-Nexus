import { Link } from 'react-router-dom'
import listStyles from '../../shared/styles/ListPage.module.css'
import type { SearchResult } from './searchStore'
import styles from './SearchResultList.module.css'

const labels = { message: 'Message', room: 'Room', member: 'Member' }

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
      {results.map(({ type, id, title, roomId, snippet }) => {
        const target = type === 'room' ? id : type === 'message' && roomId
        const content = (
          <>
            <span className={styles.type}>{labels[type]}</span>
            <span className={styles.title}>{title}</span>
            {type === 'message' && snippet && <span className={styles.snippet}>{snippet}</span>}
          </>
        )
        return (
          <div key={`${type}-${id}`} className={styles.item}>
            {target
              ? <Link to={`/app/rooms/${target}`} className={styles.link}>{content}</Link>
              : <div className={styles.link}>{content}</div>}
          </div>
        )
      })}
    </div>
  )
}
