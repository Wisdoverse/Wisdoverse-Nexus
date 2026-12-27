import { mergeMessageHistory } from '@wisdoverse/nexus-client-core'
import { create } from 'zustand'
import { useRoomsStore } from '../../entities/room'
import { useAuthStore } from '../../entities/session'
import type { Message } from '../../shared/api/endpoints/messages'
import { httpClient } from '../../shared/api/httpClient'
import { wsClient } from '../../shared/ws/wsClient'
import type {
  ConnectionState,
  MessageDeliveryStatus,
  MessageStatusPayload,
  ReadReceiptPayload,
  WebSocketMessage,
} from '../../shared/ws/types'

export interface RealtimeMessage extends Message {
  deliveryStatus: MessageDeliveryStatus
  clientId?: string
}

interface QueuedMessage {
  clientId: string
  roomId: string
  text: string
}

interface MessagesState {
  messages: RealtimeMessage[]
  loading: boolean
  error: string | null
  unreadCount: number
  connectionState: ConnectionState
  activeRoomId: string | null
  offlineQueue: QueuedMessage[]
  setMessages: (messages: Message[]) => void
  addMessage: (message: Message) => void
  enterRoom: (roomId: string) => Promise<void>
  fetchMessages: (roomId: string) => Promise<void>
  sendMessage: (roomId: string, text: string) => Promise<void>
  connect: (roomId: string) => void
  disconnect: () => void
  setConnectionState: (state: ConnectionState) => void
  flushOfflineQueue: () => Promise<void>
  handleRealtimeEvent: (event: WebSocketMessage) => void
  markAllRead: () => void
}

function toRealtimeMessage(message: Message, deliveryStatus: MessageDeliveryStatus = 'delivered'): RealtimeMessage {
  return { ...message, deliveryStatus }
}

function mergeHistory(saved: Message[], current: RealtimeMessage[]): RealtimeMessage[] {
  return mergeMessageHistory(saved.map((message) => toRealtimeMessage(message, 'read')), current)
}

let messageSequence = 0n

function createLocalMessage(roomId: string, sender: string, text: string): RealtimeMessage {
  const clientId = `local-${Date.now()}-${++messageSequence}-${Math.random().toString(36).slice(2, 8)}`
  return {
    id: clientId,
    clientId,
    roomId,
    sender,
    text,
    timestamp: new Date().toISOString(),
    deliveryStatus: 'sending',
  }
}

function createVisit() {
  return { historyRequest: Symbol(), recoveredHistory: false, attemptedEntries: new WeakSet<QueuedMessage>() }
}

let roomVisit = createVisit()

const emptyRoom = {
  messages: [],
  loading: false,
  error: null,
  unreadCount: 0,
  offlineQueue: [],
}

function confirmMessage(messages: RealtimeMessage[], localId: string, saved: Message): RealtimeMessage[] {
  const confirmed = toRealtimeMessage(saved)
  if (!messages.some((message) => message.id === localId)) {
    return messages.map((message) => message.id === saved.id ? confirmed : message)
  }
  return messages.flatMap((message) => message.id === localId ? [confirmed]
    : message.id === saved.id ? [] : [message])
}

async function deliver(entry: QueuedMessage, visit: typeof roomVisit, mode: 'send' | 'retry') {
  const { roomId, text, clientId } = entry
  let saved: Message
  try {
    const response = await httpClient.post<Message>('/messages', { roomId, text, clientMessageId: clientId })
    saved = response.data
  } catch {
    if (visit !== roomVisit) return
    visit.attemptedEntries.delete(entry)
    useMessagesStore.setState((state) => ({
      messages: state.messages.map((message) =>
        message.id === clientId ? { ...message, deliveryStatus: 'failed' } : message
      ),
      error: mode === 'retry' ? 'Failed to resend queued messages' : 'Failed to send message',
      offlineQueue: mode === 'retry' ? state.offlineQueue : [...state.offlineQueue, entry],
    }))
    return
  }
  if (visit !== roomVisit) return
  useMessagesStore.setState((state) => ({
    messages: confirmMessage(state.messages, clientId, saved),
    ...(mode === 'retry' && {
      offlineQueue: state.offlineQueue.filter((item) => item !== entry),
      error: null,
    }),
  }))
}

export const useMessagesStore = create<MessagesState>((set, get) => ({
  ...emptyRoom,
  connectionState: 'disconnected',
  activeRoomId: null,

  setMessages: (messages) => set({ messages: messages.map((message) => toRealtimeMessage(message, 'read')) }),
  addMessage: (message) =>
    set((state) => ({
      messages: [...state.messages, toRealtimeMessage(message)],
    })),
  setConnectionState: (state) => set({ connectionState: state }),

  enterRoom: async (roomId) => {
    get().connect(roomId)
    const visit = roomVisit
    await useRoomsStore.getState().fetchRoom(roomId, (messages) => {
      if (visit !== roomVisit || visit.recoveredHistory) return
      set((state) => ({ messages: mergeHistory(messages, state.messages) }))
    })
  },

  fetchMessages: async (roomId: string) => {
    const { activeRoomId } = get()
    if (activeRoomId !== null && activeRoomId !== roomId) return
    const request = Symbol()
    roomVisit.historyRequest = request
    set({ loading: true, error: null })
    try {
      const response = await httpClient.get<Message[]>(`/rooms/${roomId}/messages`)
      if (request !== roomVisit.historyRequest) return
      roomVisit.recoveredHistory = true
      set((state) => ({
        messages: mergeHistory(response.data, state.messages),
        loading: false,
        unreadCount: 0,
      }))
    } catch {
      if (request !== roomVisit.historyRequest) return
      set({ error: 'Failed to fetch messages', loading: false })
    }
  },

  sendMessage: async (roomId: string, text: string) => {
    const { activeRoomId } = get()
    if (activeRoomId !== null && activeRoomId !== roomId) return
    const visit = roomVisit
    const sender = useAuthStore.getState().memberId || 'nexis:human:unknown'
    const localMessage = createLocalMessage(roomId, sender, text)

    set((state) => ({ messages: [...state.messages, localMessage], error: null }))

    if (visit !== roomVisit) return
    const entry = { clientId: localMessage.id, roomId, text }
    if (get().connectionState === 'connected') {
      await deliver(entry, visit, 'send')
    } else {
      set((state) => ({ offlineQueue: [...state.offlineQueue, entry] }))
    }
  },

  flushOfflineQueue: async () => {
    const visit = roomVisit
    const { attemptedEntries } = visit
    const queueSnapshot = get().offlineQueue

    for (const queued of queueSnapshot) {
      if (visit !== roomVisit) return
      // Successful entries stay marked while older snapshots hold them.
      if (attemptedEntries.has(queued)) continue
      attemptedEntries.add(queued)
      await deliver(queued, visit, 'retry')
    }
  },

  handleRealtimeEvent: (event) => {
    if (event.type === 'message') {
      const incoming = event.payload as Message
      if (get().activeRoomId && incoming.roomId !== get().activeRoomId) return
      const currentMemberId = useAuthStore.getState().memberId
      set((state) => {
        const exists = state.messages.some((message) => message.id === incoming.id)
        if (exists) {
          return {}
        }
        const shouldCountUnread = incoming.sender !== currentMemberId
        return {
          messages: [...state.messages, toRealtimeMessage(incoming, shouldCountUnread ? 'delivered' : 'read')],
          unreadCount: shouldCountUnread ? state.unreadCount + 1 : state.unreadCount,
        }
      })
      return
    }

    if (event.type === 'message_status') {
      const payload = event.payload as MessageStatusPayload
      set((state) => ({
        messages: state.messages.map((message) =>
          message.id === payload.messageId ? { ...message, deliveryStatus: payload.status } : message
        ),
      }))
      return
    }

    if (event.type === 'read_receipt') {
      const payload = event.payload as ReadReceiptPayload
      set((state) => ({
        messages: state.messages.map((message) =>
          message.id === payload.messageId ? { ...message, deliveryStatus: 'read' } : message
        ),
      }))
    }
  },

  markAllRead: () => {
    const currentMemberId = useAuthStore.getState().memberId
    set((state) => ({
      messages: state.messages.map((message) =>
        message.sender === currentMemberId || message.deliveryStatus === 'read'
          ? message
          : { ...message, deliveryStatus: 'read' }
      ),
      unreadCount: 0,
    }))
  },

  connect: (roomId: string) => {
    roomVisit = createVisit()
    set({ ...emptyRoom, activeRoomId: roomId, connectionState: 'connecting' })
    wsClient.connect(roomId)
  },

  disconnect: () => {
    roomVisit = createVisit()
    wsClient.disconnect()
    set({ ...emptyRoom, connectionState: 'disconnected', activeRoomId: null })
  },
}))

wsClient.setHandlers({
  onMessage: (event) => {
    useMessagesStore.getState().handleRealtimeEvent(event)
  },
  onStateChange: (state) => {
    const previousState = useMessagesStore.getState().connectionState
    useMessagesStore.getState().setConnectionState(state)
    if (state === 'connected' && previousState !== 'connected') {
      const roomId = useMessagesStore.getState().activeRoomId
      if (roomId) void useMessagesStore.getState().fetchMessages(roomId)
      void useMessagesStore.getState().flushOfflineQueue()
    }
  },
})

export type { Message, ConnectionState, MessageDeliveryStatus }
