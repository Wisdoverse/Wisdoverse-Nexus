import { useEffect, useRef } from 'react'
import { useParams } from 'react-router-dom'
import { useMessagesStore } from './messagesStore'
import { useRoomsStore } from '../../entities/room'
import { ConnectionState } from './ConnectionState'
import styles from './RoomDetailPage.module.css'

export function RoomDetailPage() {
  const { roomId } = useParams<{ roomId: string }>()
  const { currentRoom, detailFailed, setCurrentRoom } = useRoomsStore()
  const { messages, error, sendMessage, enterRoom, disconnect, connectionState, unreadCount, markAllRead } =
    useMessagesStore()
  const messageInputRef = useRef<HTMLInputElement>(null)
  const messagesEndRef = useRef<HTMLDivElement>(null)

  useEffect(() => {
    if (!roomId) return
    void enterRoom(roomId)
    return () => {
      setCurrentRoom(null)
      disconnect()
    }
  }, [roomId, enterRoom, disconnect, setCurrentRoom])

  useEffect(() => {
    markAllRead()
  }, [messages.length, markAllRead])

  useEffect(() => {
    messagesEndRef.current?.scrollIntoView({ behavior: 'smooth' })
  }, [messages])

  const handleSend = () => {
    const input = messageInputRef.current
    if (!input || !roomId) return
    const text = input.value.trim()
    if (!text) return
    input.value = ''
    void sendMessage(roomId, text)
  }

  if (!currentRoom || currentRoom.id !== roomId) {
    return <div className={styles.container}>{!roomId || detailFailed ? 'Room not found' : 'Loading...'}</div>
  }

  return (
    <div className={styles.container}>
      <div className={styles.header}>
        <div>
          <h2>{currentRoom.name}</h2>
          {currentRoom.topic && <p className={styles.topic}>{currentRoom.topic}</p>}
        </div>
        <ConnectionState state={connectionState} unreadCount={unreadCount} />
      </div>

      {error && <div className={styles.error}>{error}</div>}

      <div className={styles.messages}>
        {messages.length === 0 ? (
          <div className={styles.empty}>No messages yet. Start the conversation!</div>
        ) : (
          messages.map((msg) => (
            <div key={msg.id} id={`message-${msg.id}`} className={`${styles.message} ${msg.sender.startsWith('nexis:ai:') ? styles.ai : ''}`}>
              <div className={styles.sender}>{msg.sender}</div>
              <div className={styles.text}>{msg.text}</div>
              <div className={styles.meta}>
                <span className={styles.time}>{msg.timestamp ? new Date(msg.timestamp).toLocaleTimeString() : ''}</span>
                <span
                  className={`${styles.status} ${msg.deliveryStatus === 'failed' ? styles.failed : ''} ${
                    msg.deliveryStatus === 'sending' ? styles.sending : ''
                  }`}
                >
                  {msg.deliveryStatus}
                </span>
              </div>
            </div>
          ))
        )}
        <div ref={messagesEndRef} />
      </div>

      <div className={styles.input}>
        <input
          type="text"
          ref={messageInputRef}
          onKeyDown={(e) => {
            if (e.key === 'Enter' && !e.nativeEvent.isComposing) handleSend()
          }}
          placeholder="Type a message..."
        />
        <button onClick={handleSend} disabled={connectionState === 'reconnecting' || connectionState === 'connecting'}>
          {connectionState === 'connected' ? 'Send' : 'Queue'}
        </button>
      </div>
    </div>
  )
}

export default RoomDetailPage
