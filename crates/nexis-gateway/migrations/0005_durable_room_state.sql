LOCK TABLE rooms, messages, members, room_members IN ACCESS EXCLUSIVE MODE;

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM rooms WHERE tenant_id IS NOT NULL)
        OR EXISTS (SELECT 1 FROM messages WHERE tenant_id IS NOT NULL)
        OR EXISTS (SELECT 1 FROM members WHERE tenant_id IS NOT NULL) THEN
        RAISE EXCEPTION 'the single-tenant room profile cannot migrate tenant-labeled records';
    END IF;
    IF current_setting('nexis.legacy_plaintext', true) IS DISTINCT FROM 'on'
        AND EXISTS (SELECT 1 FROM messages) THEN
        RAISE EXCEPTION 'legacy messages require confirmed plaintext provenance before migration';
    END IF;
END
$$;

ALTER TABLE rooms ADD CONSTRAINT rooms_single_tenant CHECK (tenant_id IS NULL);
ALTER TABLE messages ADD CONSTRAINT messages_single_tenant CHECK (tenant_id IS NULL);

CREATE SEQUENCE room_message_positions;
ALTER TABLE messages ADD COLUMN position BIGINT;
ALTER SEQUENCE room_message_positions OWNED BY messages.position;

WITH ordered AS (
    SELECT id, ROW_NUMBER() OVER (ORDER BY created_at, id) AS position
    FROM messages
)
UPDATE messages SET position = ordered.position FROM ordered WHERE messages.id = ordered.id;

SELECT setval('room_message_positions', COALESCE(MAX(position), 1), COUNT(*) > 0)
FROM messages;

ALTER TABLE messages
    ALTER COLUMN position SET DEFAULT nextval('room_message_positions'),
    ALTER COLUMN position SET NOT NULL,
    ADD COLUMN content_bytes BYTEA,
    ALTER COLUMN content DROP NOT NULL,
    ADD CONSTRAINT message_has_one_payload CHECK ((content IS NULL) <> (content_bytes IS NULL)),
    ADD UNIQUE (room_id, position),
    ADD UNIQUE (room_id, id);

ALTER TABLE messages ADD CONSTRAINT reply_in_room
    FOREIGN KEY (room_id, reply_to) REFERENCES messages(room_id, id);

CREATE TABLE room_message_retries (
    room_id TEXT NOT NULL CHECK (octet_length(room_id) <= 512),
    sender_id TEXT NOT NULL CHECK (octet_length(sender_id) <= 1024),
    client_message_id BYTEA NOT NULL CHECK (octet_length(client_message_id) BETWEEN 1 AND 128),
    message_id TEXT NOT NULL UNIQUE,
    accepted_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (room_id, sender_id, client_message_id),
    FOREIGN KEY (room_id, message_id) REFERENCES messages(room_id, id) ON DELETE CASCADE
);
CREATE INDEX room_message_retries_accepted_at ON room_message_retries (accepted_at);
