export interface SessionSnapshot {
  token: string | null
  tenantId: string | null
  isAuthenticated: boolean
  needsRefresh: () => boolean
}

export interface RefreshSessionResult {
  token: string
  expiresAt: number
  refreshExpiresAt?: number
}

interface SessionAccess {
  getSnapshot: () => SessionSnapshot
  updateSession: (session: RefreshSessionResult) => void
  logout: () => void
}

export function createSessionAccess() {
  const anonymousSession: SessionSnapshot = {
    token: null,
    tenantId: null,
    isAuthenticated: false,
    needsRefresh: () => false,
  }

  let access: SessionAccess = {
    getSnapshot: () => anonymousSession,
    updateSession: () => {},
    logout: () => {},
  }

  function configureSessionAccess(nextAccess: SessionAccess): void {
    access = nextAccess
  }

  function getSessionSnapshot(): SessionSnapshot {
    return access.getSnapshot()
  }

  function updateSession(session: RefreshSessionResult): void {
    access.updateSession(session)
  }

  function logoutSession(): void {
    access.logout()
  }

  return { configureSessionAccess, getSessionSnapshot, updateSession, logoutSession }
}
