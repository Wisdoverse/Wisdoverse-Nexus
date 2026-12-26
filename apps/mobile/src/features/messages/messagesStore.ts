import { mergeMessageHistory } from '@wisdoverse/nexus-client-core'
import { create } from 'zustand'

import { messagesApi, type Message } from '../../shared/api/endpoints/messages'
import { wsClient } from '../../shared/ws/wsClient'
import type { ConnectionState, WebSocketMessage } from '../../shared/ws/types'
import { useAuthStore } from '../../entities/session'

interface MessagesState {
  activeRoomId: string | null
  connectionState: ConnectionState
  connect: (roomId: string) => void
  disconnect: () => void
  handleRealtimeEvent: (event: WebSocketMessage) => void
  messages: Message[]
  loading: boolean
  sending: boolean
  error: string | null
  fetchMessages: (roomId: string) => Promise<void>
  sendMessage: (roomId: string, text: string) => Promise<void>
}

let roomVisit = { historyRequest: 0 }

const emptyRoom = {
  messages: [],
  loading: false,
  sending: false,
  error: null,
}

export const useMessagesStore = create<MessagesState>((set, get) => ({
  ...emptyRoom,
  activeRoomId: null,
  connectionState: 'disconnected',
  connect: (roomId) => {
    roomVisit = { historyRequest: 0 }
    set({ ...emptyRoom, activeRoomId: roomId, connectionState: 'connecting' })
    wsClient.connect(roomId)
  },
  disconnect: () => {
    roomVisit = { historyRequest: 0 }
    wsClient.disconnect()
    set({ ...emptyRoom, activeRoomId: null, connectionState: 'disconnected' })
  },
  handleRealtimeEvent: (event) => {
    if (event.type !== 'message') return
    const message = event.payload as Message
    if (message.roomId !== get().activeRoomId) return
    set((state) => ({ messages: state.messages.some((item) => item.id === message.id)
      ? state.messages : [...state.messages, message] }))
  },

  fetchMessages: async (roomId) => {
    const { activeRoomId } = get()
    if (activeRoomId !== null && activeRoomId !== roomId) return
    const visit = roomVisit
    const request = ++visit.historyRequest
    set({ loading: true, error: null })
    try {
      const response = await messagesApi.list(roomId)
      if (visit !== roomVisit || request !== visit.historyRequest) return
      set((state) => ({ messages: mergeMessageHistory(response.data, state.messages), loading: false }))
    } catch {
      if (visit !== roomVisit || request !== visit.historyRequest) return
      set({ error: 'Failed to fetch messages', loading: false })
    }
  },

  sendMessage: async (roomId, text) => {
    const { activeRoomId } = get()
    if (activeRoomId !== null && activeRoomId !== roomId) return
    const visit = roomVisit
    const sender = useAuthStore.getState().memberId || 'nexis:human:unknown'
    set({ sending: true, error: null })

    try {
      const response = await messagesApi.send(roomId, sender, text)
      if (visit !== roomVisit) return
      set((state) => ({
        sending: false,
        messages: state.messages.some((message) => message.id === response.data.id)
          ? state.messages : [...state.messages, response.data],
      }))
    } catch {
      if (visit !== roomVisit) return
      set({ error: 'Failed to send message', sending: false })
    }
  },
}))

wsClient.setHandlers({
  onMessage: (event) => useMessagesStore.getState().handleRealtimeEvent(event),
  onStateChange: (connectionState) => {
    useMessagesStore.setState({ connectionState })
    const roomId = useMessagesStore.getState().activeRoomId
    if (connectionState === 'connected' && roomId) void useMessagesStore.getState().fetchMessages(roomId)
  },
})
