import { memo, useEffect, useRef } from 'react'
import { useParams } from 'react-router-dom'
import { useMessagesStore, type RealtimeMessage } from './messagesStore'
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

  // Refresh memoized timestamps when the browser's default time format changes.
  const { locale, timeZone, hourCycle, numberingSystem } = new Intl.DateTimeFormat(undefined, { hour: 'numeric' }).resolvedOptions()
  const timeFormatKey = `${locale}|${timeZone}|${hourCycle}|${numberingSystem}`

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
          messages.map((message) => <MessageRow key={message.id} message={message} timeFormatKey={timeFormatKey} />)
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

const MessageRow = memo(function MessageRow({ message }: { message: RealtimeMessage, timeFormatKey: string }) {
  return (
    <div id={`message-${message.id}`} className={`${styles.message} ${message.sender.startsWith('nexis:ai:') ? styles.ai : ''}`}>
      <div className={styles.sender}>{message.sender}</div>
      <div className={styles.text}>{message.text}</div>
      <div className={styles.meta}>
        <span className={styles.time}>{message.timestamp ? new Date(message.timestamp).toLocaleTimeString() : ''}</span>
        <span
          className={`${styles.status} ${message.deliveryStatus === 'failed' ? styles.failed : ''} ${
            message.deliveryStatus === 'sending' ? styles.sending : ''
          }`}
        >
          {message.deliveryStatus}
        </span>
      </div>
    </div>
  )
})

export default RoomDetailPage
