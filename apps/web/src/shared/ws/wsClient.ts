import { RealtimeClient } from '@wisdoverse/nexus-client-core/realtime'
import { getSessionSnapshot, logoutSession } from '../session/sessionAccess'
import type { WebSocketClientOptions } from './types'

const WS_URL = import.meta.env.VITE_WS_URL || `${window.location.protocol === 'https:' ? 'wss:' : 'ws:'}//${window.location.host}/ws`
const defaults = { url: WS_URL, getToken: () => getSessionSnapshot().token }

export class WebSocketClient extends RealtimeClient {
  constructor(options: WebSocketClientOptions = {}) {
    super(options, defaults, () => logoutSession())
    if (typeof window !== 'undefined') {
      window.addEventListener('online', this.onOnline)
      window.addEventListener('offline', this.onOffline)
    }
  }

  override dispose(): void {
    super.dispose()
    if (typeof window !== 'undefined') {
      window.removeEventListener('online', this.onOnline)
      window.removeEventListener('offline', this.onOffline)
    }
  }
}

export const wsClient = new WebSocketClient()
