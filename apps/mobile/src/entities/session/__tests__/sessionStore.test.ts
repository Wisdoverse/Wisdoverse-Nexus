import { beforeEach, describe, expect, it, vi } from 'vitest'

vi.mock('../../../shared/auth/tokenStorage', () => ({
  tokenStorage: { getToken: vi.fn(), setToken: vi.fn(), clearToken: vi.fn() },
}))
vi.mock('../../../shared/api/authApi', () => ({ authApi: { authenticate: vi.fn() } }))

import { useAuthStore } from '..'
import { tokenStorage } from '../../../shared/auth/tokenStorage'
import { authApi } from '../../../shared/api/authApi'

const session = { token: 'synthetic-token', memberId: 'synthetic-member', expiresAt: Date.now() + 60000 }

const restoreSchedules: { callers: number[] }[] = []
let schedulesOfLength: number[][] = [[]]
for (let rounds = 1; rounds <= 3; rounds++) {
  schedulesOfLength = schedulesOfLength.flatMap((schedule) => [1, 2, 3].map((count) => [...schedule, count]))
  restoreSchedules.push(...schedulesOfLength.map((callers) => ({ callers })))
}

describe('mobile session lifecycle', () => {
  beforeEach(async () => {
    vi.resetAllMocks()
    await useAuthStore.getState().logout()
    vi.clearAllMocks()
  })

  it('validates a saved credential before restoring identity and the auth gate', async () => {
    vi.mocked(tokenStorage.getToken).mockResolvedValue(session.token)
    vi.mocked(authApi.authenticate).mockResolvedValue(session)
    const pending = useAuthStore.getState().restoreSession()
    expect(useAuthStore.getState().isHydrated).toBe(false)
    expect(useAuthStore.getState().isAuthenticated).toBe(false)
    await pending
    expect(authApi.authenticate).toHaveBeenCalledWith(session.token)
    expect(useAuthStore.getState()).toMatchObject({ ...session, isAuthenticated: true, isHydrated: true })
  })

  it('finishes startup anonymously when no credential was saved', async () => {
    vi.mocked(tokenStorage.getToken).mockResolvedValue(null)
    await useAuthStore.getState().restoreSession()
    expect(authApi.authenticate).not.toHaveBeenCalled()
    expect(useAuthStore.getState()).toMatchObject({ isHydrated: true, isAuthenticated: false })
  })

  it.each([401, 403])('discards a saved credential rejected with %i', async (status) => {
    vi.mocked(tokenStorage.getToken).mockResolvedValue(session.token)
    vi.mocked(authApi.authenticate).mockRejectedValue({ response: { status } })
    await useAuthStore.getState().restoreSession()
    expect(tokenStorage.clearToken).toHaveBeenCalledOnce()
    expect(useAuthStore.getState()).toMatchObject({ isHydrated: true, isAuthenticated: false, token: null })
  })

  it.each(restoreSchedules)('retries and coalesces restoration with callers $callers', async ({ callers }) => {
    vi.mocked(tokenStorage.getToken).mockResolvedValue(session.token)
    vi.mocked(authApi.authenticate).mockResolvedValue(session)
    const { restoreSession } = useAuthStore.getState()

    for (const [round, count] of callers.entries()) {
      const offline = round < callers.length - 1
      let finishValidation!: () => void
      const validation = new Promise<void>((resolve) => { finishValidation = resolve })
      const validationStarted = new Promise<void>((resolve) => {
        vi.mocked(authApi.authenticate).mockImplementationOnce(async () => {
          resolve()
          await validation
          if (offline) throw new Error('offline')
          return session
        })
      })

      const first = restoreSession()
      const pending = [first]
      if (count >= 2) pending.push(restoreSession())
      await Promise.race([validationStarted, first])
      if (count === 3) pending.push(restoreSession())
      const restoring = useAuthStore.getState()
      finishValidation()
      await Promise.all(pending)

      for (const operation of pending) expect(operation).toBe(first)
      expect(tokenStorage.getToken).toHaveBeenCalledTimes(round + 1)
      expect(authApi.authenticate).toHaveBeenCalledTimes(round + 1)
      expect(authApi.authenticate).toHaveBeenNthCalledWith(round + 1, session.token)
      expect(tokenStorage.clearToken).not.toHaveBeenCalled()
      expect(restoring).toMatchObject({ isAuthenticated: false, isHydrated: false, restorationError: null })
      const restored = useAuthStore.getState()
      if (offline) {
        expect(restored).toMatchObject({ isAuthenticated: false, isHydrated: true, token: null, memberId: null })
        expect(restored.restorationError).toContain('retry')
      } else {
        expect(restored).toMatchObject({ ...session, isAuthenticated: true, isHydrated: true, restorationError: null })
      }
    }
  })

  it('ignores a restoration response arriving after logout', async () => {
    let resolve!: (value: typeof session) => void
    vi.mocked(tokenStorage.getToken).mockResolvedValue(session.token)
    vi.mocked(authApi.authenticate).mockImplementation(() => new Promise((done) => { resolve = done }))
    const pending = useAuthStore.getState().restoreSession()
    await vi.waitFor(() => expect(authApi.authenticate).toHaveBeenCalledOnce())
    await useAuthStore.getState().logout()
    resolve(session)
    await pending
    expect(useAuthStore.getState()).toMatchObject({ isAuthenticated: false, isHydrated: true, token: null })
  })

  it('persists a login before opening the authenticated gate', async () => {
    let resolve!: () => void
    vi.mocked(tokenStorage.setToken).mockImplementation(() => new Promise((done) => { resolve = done }))
    const pending = useAuthStore.getState().login(session)
    await vi.waitFor(() => expect(tokenStorage.setToken).toHaveBeenCalledWith(session.token))
    expect(useAuthStore.getState().isAuthenticated).toBe(false)
    resolve()
    await pending
    expect(useAuthStore.getState().isAuthenticated).toBe(true)
  })

  it('does not authenticate when secure storage fails', async () => {
    vi.mocked(tokenStorage.setToken).mockRejectedValue(new Error('storage unavailable'))
    await expect(useAuthStore.getState().login(session)).rejects.toThrow('storage unavailable')
    expect(useAuthStore.getState().isAuthenticated).toBe(false)
  })

  it('keeps mobile hydration and the selected tenant during a partial update', async () => {
    const store = useAuthStore.getState()
    await store.login({ ...session, tenantId: 'example' })
    store.setStatus('refreshing')
    store.updateSession({ expiresAt: 0, refreshExpiresAt: 123 })
    expect(useAuthStore.getState()).toMatchObject({
      ...session, tenantId: 'example', expiresAt: 0, refreshExpiresAt: 123,
      isHydrated: true, isAuthenticated: true, status: 'refreshing',
    })
    expect(store.needsRefresh()).toBe(false)
  })

  it('clears the credential on logout', async () => {
    await useAuthStore.getState().login(session)
    await useAuthStore.getState().logout()
    expect(tokenStorage.clearToken).toHaveBeenCalledOnce()
    expect(useAuthStore.getState().isAuthenticated).toBe(false)
  })
})
