import {
  initialSessionData,
  patchSessionData,
  sessionData,
  sessionNeedsRefresh,
  type SessionData,
} from '@wisdoverse/nexus-client-core/session'
import { configureSessionAccess } from '../../shared/session/sessionAccess'
import { create } from 'zustand'

import type { Session, SessionStatus } from '../../shared/session/types'
import { tokenStorage } from '../../shared/auth/tokenStorage'
import { authApi } from '../../shared/api/authApi'

let sessionRevision = 0
let restoration: Promise<void> | null = null
let storageQueue: Promise<unknown> = Promise.resolve()

function withTokenStorage<T>(operation: () => Promise<T>): Promise<T> {
  const next = storageQueue.then(operation)
  storageQueue = next.catch(() => undefined)
  return next
}

interface AuthState extends SessionData {
  isHydrated: boolean
  restorationError: string | null
  restoreSession: () => Promise<void>
  login: (session: Session) => Promise<void>
  logout: () => Promise<void>
  setTenantId: (tenantId: string) => void
  updateSession: (session: Partial<Session>) => void
  setStatus: (status: SessionStatus) => void
  needsRefresh: () => boolean
}

export const useAuthStore = create<AuthState>((set, get) => ({
  ...initialSessionData,
  isHydrated: false,
  restorationError: null,

  restoreSession: () => {
    if (restoration) return restoration
    const revision = ++sessionRevision
    set({ isHydrated: false, restorationError: null })
    const operation = (async () => {
      try {
        const token = await withTokenStorage(() => tokenStorage.getToken())
        if (revision !== sessionRevision) return
        if (!token) {
          set(initialSessionData)
          return
        }
        const session = await authApi.authenticate(token)
        if (revision === sessionRevision) set(sessionData(session))
      } catch (error) {
        if (revision !== sessionRevision) return
        const status = (error as { response?: { status?: number } })?.response?.status
        if (status === 401 || status === 403) {
          set(initialSessionData)
          try {
            await withTokenStorage(() => tokenStorage.clearToken())
          } catch {
            if (revision === sessionRevision) set({ restorationError: 'Could not clear the saved credential. Please sign in again.' })
          }
        } else {
          set({ ...initialSessionData, restorationError: 'Could not restore your session. Check your connection and retry, or sign in again.' })
        }
      } finally {
        if (revision === sessionRevision) set({ isHydrated: true })
      }
    })()
    restoration = operation.finally(() => {
      if (revision === sessionRevision) restoration = null
    })
    return restoration
  },

  login: async (session) => {
    const revision = ++sessionRevision
    restoration = null
    await withTokenStorage(() => tokenStorage.setToken(session.token))
    if (revision === sessionRevision) {
      set({ ...sessionData(session), isHydrated: true, restorationError: null })
    }
  },

  logout: async () => {
    ++sessionRevision
    restoration = null
    set({ ...initialSessionData, isHydrated: true, restorationError: null })
    await withTokenStorage(() => tokenStorage.clearToken())
  },

  setTenantId: (tenantId) => set({ tenantId }),

  updateSession: (session) => {
    set((state) => patchSessionData(state, session))
  },

  setStatus: (status) => set({ status }),

  needsRefresh: () => sessionNeedsRefresh(get().expiresAt),
}))

configureSessionAccess({
  getSnapshot: () => {
    const { token, tenantId, isAuthenticated, needsRefresh } = useAuthStore.getState()
    return { token, tenantId, isAuthenticated, needsRefresh }
  },
  updateSession: (session) => useAuthStore.getState().updateSession(session),
  logout: () => {
    void useAuthStore.getState().logout().catch(() => {
      useAuthStore.setState({ restorationError: 'Could not clear the saved credential. Please sign in again.' })
    })
  },
})
