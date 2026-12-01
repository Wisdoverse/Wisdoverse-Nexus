import { expect, it, vi } from 'vitest'
import * as mobile from '../../../../../mobile/src/shared/session/sessionAccess'
import * as web from '../sessionAccess'

it('keeps the web and mobile session adapters independent in one process', () => {
  const snapshot = { tenantId: null, isAuthenticated: true, needsRefresh: () => false }
  const webSession = {
    getSnapshot: () => ({ ...snapshot, token: 'web-test-token' }),
    updateSession: vi.fn(),
    logout: vi.fn(),
  }
  const mobileSession = {
    getSnapshot: () => ({ ...snapshot, token: 'mobile-test-token' }),
    updateSession: vi.fn(),
    logout: vi.fn(),
  }
  const refresh = { token: 'renewed-test-token', expiresAt: 123 }

  expect(web.getSessionSnapshot().token).toBeNull()
  expect(mobile.getSessionSnapshot().token).toBeNull()
  web.configureSessionAccess(webSession)
  expect(mobile.getSessionSnapshot().token).toBeNull()
  mobile.configureSessionAccess(mobileSession)

  expect(web.getSessionSnapshot().token).toBe('web-test-token')
  expect(mobile.getSessionSnapshot().token).toBe('mobile-test-token')
  web.updateSession(refresh)
  mobile.logoutSession()
  expect(webSession.updateSession).toHaveBeenCalledWith(refresh)
  expect(webSession.logout).not.toHaveBeenCalled()
  expect(mobileSession.updateSession).not.toHaveBeenCalled()
  expect(mobileSession.logout).toHaveBeenCalledOnce()
})
