import { afterEach, expect, it, vi } from 'vitest'

afterEach(() => {
  vi.unstubAllEnvs()
  vi.unstubAllGlobals()
})

it.each([
  [undefined, 'ws://localhost:8080/ws'],
  ['https://gateway.example.test/v1/', 'wss://gateway.example.test/ws'],
])('resolves the Expo API base %s when there is no window', async (base, expected) => {
  vi.resetModules()
  vi.stubEnv('EXPO_PUBLIC_API_BASE_URL', base)
  const open = vi.fn()
  vi.stubGlobal('WebSocket', class {
    constructor(url: string) { open(url) }
    close() {}
  })

  const { WebSocketClient, wsClient } = await import('../wsClient')
  wsClient.connect()
  const explicit = new WebSocketClient({ url: 'wss://override.example.test/ws' })
  explicit.connect()
  expect(open.mock.calls).toEqual([[expected], ['wss://override.example.test/ws']])
  wsClient.dispose()
  explicit.dispose()
})
