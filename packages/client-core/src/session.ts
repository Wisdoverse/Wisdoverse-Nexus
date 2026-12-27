export interface User {
  id: string
  email: string
  name?: string
}

export type SessionStatus = 'anonymous' | 'authenticated' | 'refreshing' | 'expired'

export interface Session {
  token: string
  memberId: string
  tenantId?: string
  user?: User
  expiresAt?: number
  refreshExpiresAt?: number
  roles?: string[]
  permissions?: string[]
}

export interface SessionData {
  token: string | null
  memberId: string | null
  tenantId: string | null
  user: User | null
  isAuthenticated: boolean
  expiresAt: number | null
  refreshExpiresAt: number | null
  status: SessionStatus
}

export const initialSessionData: Readonly<SessionData> = {
  token: null,
  memberId: null,
  tenantId: null,
  user: null,
  isAuthenticated: false,
  expiresAt: null,
  refreshExpiresAt: null,
  status: 'anonymous',
}

export function sessionData(session: Session): SessionData {
  return {
    token: session.token,
    memberId: session.memberId,
    tenantId: session.tenantId || null,
    user: session.user || null,
    isAuthenticated: true,
    expiresAt: session.expiresAt ?? null,
    refreshExpiresAt: session.refreshExpiresAt ?? null,
    status: 'authenticated',
  }
}

export function patchSessionData(state: SessionData, session: Partial<Session>) {
  return {
    token: session.token ?? state.token,
    memberId: session.memberId ?? state.memberId,
    tenantId: session.tenantId ?? state.tenantId,
    user: session.user ?? state.user,
    expiresAt: session.expiresAt ?? state.expiresAt,
    refreshExpiresAt: session.refreshExpiresAt ?? state.refreshExpiresAt,
  }
}

const REFRESH_THRESHOLD_MS = 60 * 1000

export function sessionNeedsRefresh(expiresAt: number | null): boolean {
  if (!expiresAt) return false
  return Date.now() >= expiresAt - REFRESH_THRESHOLD_MS
}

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
