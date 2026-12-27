import { useState, useEffect } from 'react'
import listStyles from '../../shared/styles/ListPage.module.css'
import { useMembersStore } from './membersStore'
import { MemberTable } from './MemberTable'
import { InviteMemberDialog } from './InviteMemberDialog'
import styles from './MembersPage.module.css'

export function MembersPage() {
  const { members, loading, error, fetchMembers } = useMembersStore()
  const [showInvite, setShowInvite] = useState(false)

  useEffect(() => {
    fetchMembers()
  }, [fetchMembers])

  return (
    <div className={listStyles.container}>
      <div className={listStyles.headerWithAction}>
        <h2>Members</h2>
        <button onClick={() => setShowInvite(true)} className={listStyles.action}>
          Invite Member
        </button>
      </div>

      {error && <div className={`${listStyles.error} ${styles.error}`}>{error}</div>}

      {loading ? (
        <div className={listStyles.status}>Loading members...</div>
      ) : (
        <MemberTable members={members} />
      )}

      {showInvite && <InviteMemberDialog onClose={() => setShowInvite(false)} />}
    </div>
  )
}

export default MembersPage
