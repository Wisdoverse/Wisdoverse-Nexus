import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import { resetAuthStore, setRememberMe, useAuthStore } from '../../../entities/session'
import type { Session } from '../../../shared/api/endpoints/auth'

const createMockSession = (overrides?: Partial<Session>): Session => ({
  token: 'test-token',
  memberId: 'member-123',
  tenantId: 'tenant-456',
  ...overrides,
})

describe('authStore', () => {
  beforeEach(() => {
    resetAuthStore()
    localStorage.clear()
    sessionStorage.clear()
  })

  afterEach(() => {
    vi.restoreAllMocks()
  })

  describe('basic auth flow', () => {
    it('should start with default values', () => {
      const state = useAuthStore.getState()
      expect(state.token).toBeNull()
      expect(state.memberId).toBeNull()
      expect(state.isAuthenticated).toBe(false)
    })

    it('should login successfully', () => {
      const { login } = useAuthStore.getState()
      login(createMockSession())

      const state = useAuthStore.getState()
      expect(state.token).toBe('test-token')
      expect(state.memberId).toBe('member-123')
      expect(state.tenantId).toBe('tenant-456')
      expect(state.isAuthenticated).toBe(true)
    })

    it('should logout successfully', () => {
      const { login, logout } = useAuthStore.getState()
      login(createMockSession())

      logout()

      const state = useAuthStore.getState()
      expect(state.token).toBeNull()
      expect(state.memberId).toBeNull()
      expect(state.isAuthenticated).toBe(false)
    })

    it('should update tenant id', () => {
      const { login, setTenantId } = useAuthStore.getState()
      login(createMockSession())

      setTenantId('new-tenant')

      const state = useAuthStore.getState()
      expect(state.tenantId).toBe('new-tenant')
    })
  })

  describe('session model extensions', () => {
    it('should store expiresAt from login', () => {
      const expiresAt = Date.now() + 3600000
      const { login } = useAuthStore.getState()
      login(createMockSession({ expiresAt }))

      const state = useAuthStore.getState()
      expect(state.expiresAt).toBe(expiresAt)
    })

    it('keeps roles and permissions until a partial update replaces them', () => {
      const roles = ['admin', 'user']
      const permissions = ['read:all', 'write:all']
      const { login } = useAuthStore.getState()
      login(createMockSession({ roles, permissions }))

      const state = useAuthStore.getState()
      expect(state.roles).toEqual(roles)
      expect(state.permissions).toEqual(permissions)
      state.setStatus('refreshing')
      state.updateSession({ roles: [], expiresAt: 0 })
      expect(useAuthStore.getState()).toMatchObject({
        ...createMockSession(), roles: [], permissions, expiresAt: 0, status: 'refreshing',
      })
      state.updateSession({ permissions: ['read:own'] })
      expect(useAuthStore.getState().permissions).toEqual(['read:own'])
    })

    it('should have session status', () => {
      const state = useAuthStore.getState()
      expect(state.status).toBe('anonymous')

      const { login } = useAuthStore.getState()
      login(createMockSession())

      expect(useAuthStore.getState().status).toBe('authenticated')
    })

    it('should track lastActivityAt', () => {
      const beforeLogin = Date.now()
      const { login } = useAuthStore.getState()
      login(createMockSession())

      const state = useAuthStore.getState()
      expect(state.lastActivityAt).toBeGreaterThanOrEqual(beforeLogin)
    })
  })

  describe('rememberMe storage strategy', () => {
    it.each(Array.from({ length: 16 }, (_, i) => i.toString(2).padStart(4, '0')))(
      'persists the selected storage after each change in %s',
      async (choices) => {
        const session = createMockSession({ roles: ['viewer'], permissions: ['read:own'] })
        useAuthStore.getState().login(session)
        const writes = [vi.spyOn(sessionStorage, 'setItem'), vi.spyOn(localStorage, 'setItem')]
        let previous = false
        for (const choice of choices) {
          const rememberMe = choice === '1'
          for (const write of writes) write.mockClear()
          setRememberMe(rememberMe)
          expect(writes[Number(rememberMe)]).toHaveBeenCalledTimes(rememberMe === previous ? 0 : 1)
          expect(writes[Number(!rememberMe)]).not.toHaveBeenCalled()
          previous = rememberMe
          const selected = rememberMe ? localStorage : sessionStorage
          const other = rememberMe ? sessionStorage : localStorage
          expect(other.getItem('nexis-auth')).toBeNull()
          const saved = JSON.parse(selected.getItem('nexis-auth')!)
          expect(saved.state).toMatchObject({ ...session, rememberMe })
          expect(useAuthStore.getState().rememberMe).toBe(rememberMe)
        }
        vi.resetModules()
        const { useAuthStore: reloaded } = await import('../../../entities/session')
        expect(reloaded.getState()).toMatchObject({
          ...session, isAuthenticated: true, rememberMe: choices.endsWith('1'),
        })
        reloaded.getState().logout()
        expect(localStorage.getItem('nexis-auth')).toBeNull()
        expect(sessionStorage.getItem('nexis-auth')).toBeNull()
      },
    )

    it('uses session storage by default and respects the selection before each login', () => {
      const { login, logout } = useAuthStore.getState()
      expect(useAuthStore.getState().rememberMe).toBe(false)
      login(createMockSession())
      expect(sessionStorage.getItem('nexis-auth')).toContain('test-token')
      expect(localStorage.getItem('nexis-auth')).toBeNull()

      for (const remember of [true, false]) {
        logout()
        setRememberMe(remember)
        login(createMockSession({ token: 'next-token' }))
        expect((remember ? localStorage : sessionStorage).getItem('nexis-auth')).toContain('next-token')
        expect((remember ? sessionStorage : localStorage).getItem('nexis-auth')).toBeNull()
      }
    })
  })

  describe('permission checking', () => {
    it('hasPermission should return true when user has required permission', () => {
      const { login } = useAuthStore.getState()
      login(createMockSession({ permissions: ['read:all', 'write:own'] }))

      const { hasPermission } = useAuthStore.getState()
      expect(hasPermission('read:all')).toBe(true)
      expect(hasPermission('write:own')).toBe(true)
    })

    it('hasPermission should return false when user lacks permission', () => {
      const { login } = useAuthStore.getState()
      login(createMockSession({ permissions: ['read:own'] }))

      const { hasPermission } = useAuthStore.getState()
      expect(hasPermission('write:all')).toBe(false)
    })

    it('hasRole should return true when user has required role', () => {
      const { login } = useAuthStore.getState()
      login(createMockSession({ roles: ['admin', 'moderator'] }))

      const { hasRole } = useAuthStore.getState()
      expect(hasRole('admin')).toBe(true)
    })

    it('hasRole should return false when user lacks role', () => {
      const { login } = useAuthStore.getState()
      login(createMockSession({ roles: ['user'] }))

      const { hasRole } = useAuthStore.getState()
      expect(hasRole('admin')).toBe(false)
    })
  })

  it.each([
    [undefined, false, false],
    [0, true, true],
    [-1, true, true],
    [30_000, false, true],
    [60_000, false, true],
    [60_001, false, false],
    [3_600_000, false, false],
  ] as const)('checks expiry and the refresh threshold for %s ms', (remaining, expired, refresh) => {
    const now = 1_000_000
    vi.spyOn(Date, 'now').mockReturnValue(now)
    const expiresAt = remaining === undefined ? undefined : now + remaining
    const store = useAuthStore.getState()
    store.login(createMockSession({ expiresAt }))
    expect(store.isTokenExpired()).toBe(expired)
    expect(store.needsRefresh()).toBe(refresh)
  })
})
