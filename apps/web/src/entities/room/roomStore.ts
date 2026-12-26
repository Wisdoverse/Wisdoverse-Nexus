import { create } from 'zustand'
import type { Message } from '../../shared/api/endpoints/messages'
import { roomsApi, type Room } from '../../shared/api/endpoints/rooms'

export type { Room }

interface RoomsState {
  rooms: Room[]
  currentRoom: Room | null
  detailFailed: boolean
  loading: boolean
  error: string | null
  fetchRooms: () => Promise<void>
  fetchRoom: (id: string, receiveHistory?: (messages: Message[]) => void) => Promise<void>
  createRoom: (name: string, topic?: string) => Promise<Room | null>
  setCurrentRoom: (room: Room | null) => void
}

let detailRequest = 0

export const useRoomsStore = create<RoomsState>((set) => ({
  rooms: [],
  currentRoom: null,
  detailFailed: false,
  loading: false,
  error: null,

  fetchRooms: async () => {
    set({ loading: true, error: null })
    try {
      const { data: rooms } = await roomsApi.list()
      set({ rooms, loading: false })
    } catch {
      set({ error: 'Failed to fetch rooms', loading: false })
    }
  },

  fetchRoom: async (id, receiveHistory) => {
    const request = ++detailRequest
    set({ currentRoom: null, detailFailed: false })
    try {
      const { data: { messages, ...room } } = await roomsApi.get(id)
      if (request !== detailRequest) return
      set({ currentRoom: room })
      receiveHistory?.(messages)
    } catch {
      if (request !== detailRequest) return
      set({ detailFailed: true })
    }
  },

  createRoom: async (name: string, topic?: string) => {
    try {
      const { data: newRoom } = await roomsApi.create(name, topic)
      set((state) => ({ rooms: [...state.rooms, newRoom] }))
      return newRoom
    } catch {
      set({ error: 'Failed to create room' })
      return null
    }
  },

  setCurrentRoom: (room) => {
    detailRequest++
    set({ currentRoom: room, detailFailed: false })
  },
}))
