import { createSessionAccess } from '@wisdoverse/nexus-client-core/session'

export type { RefreshSessionResult, SessionSnapshot } from '@wisdoverse/nexus-client-core/session'

export const { configureSessionAccess, getSessionSnapshot, updateSession, logoutSession } = createSessionAccess()
