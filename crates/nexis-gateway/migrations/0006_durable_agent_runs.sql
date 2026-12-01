CREATE TABLE agent_runs (
    id TEXT PRIMARY KEY,
    room_id TEXT NOT NULL REFERENCES rooms(id) ON DELETE CASCADE,
    actor_id TEXT NOT NULL CHECK (octet_length(actor_id) BETWEEN 1 AND 1024),
    replay_digest BYTEA NOT NULL CHECK (octet_length(replay_digest) = 32),
    fingerprint BYTEA NOT NULL CHECK (octet_length(fingerprint) = 32),
    owner_generation UUID NOT NULL,
    revision BIGINT NOT NULL DEFAULT 0 CHECK (revision >= 0),
    status TEXT NOT NULL CHECK (status IN ('queued', 'running', 'completed', 'failed', 'cancelled')),
    state BYTEA NOT NULL CHECK (octet_length(state) BETWEEN 1 AND 262144),
    created_at TIMESTAMPTZ NOT NULL,
    deadline_at TIMESTAMPTZ NOT NULL,
    finished_at TIMESTAMPTZ,
    CHECK ((finished_at IS NULL) = (status IN ('queued', 'running'))),
    UNIQUE (room_id, actor_id, replay_digest),
    UNIQUE (room_id, id)
);

CREATE UNIQUE INDEX agent_runs_active_room ON agent_runs(room_id) WHERE finished_at IS NULL;
CREATE INDEX agent_runs_finished_at ON agent_runs(finished_at) WHERE finished_at IS NOT NULL;
CREATE INDEX agent_runs_actor ON agent_runs(actor_id);

CREATE TABLE agent_run_sources (
    run_id TEXT NOT NULL,
    room_id TEXT NOT NULL,
    message_id TEXT NOT NULL,
    author_id TEXT NOT NULL,
    PRIMARY KEY (run_id, message_id),
    FOREIGN KEY (room_id, run_id) REFERENCES agent_runs(room_id, id) ON DELETE CASCADE,
    FOREIGN KEY (room_id, message_id) REFERENCES messages(room_id, id)
        DEFERRABLE INITIALLY DEFERRED
);

CREATE INDEX agent_run_sources_message ON agent_run_sources(room_id, message_id);
CREATE INDEX agent_run_sources_author ON agent_run_sources(author_id);

CREATE FUNCTION nexis_lock_room_writes() RETURNS void
    LANGUAGE sql
    AS $$ SELECT pg_advisory_xact_lock(1313167433, 5) $$;

CREATE FUNCTION nexis_delete_member_agent_runs(subject TEXT) RETURNS BIGINT
    LANGUAGE sql
    AS $$
        WITH removed AS (
            DELETE FROM agent_runs r
            WHERE r.actor_id = subject
               OR EXISTS (SELECT 1 FROM agent_run_sources s WHERE s.run_id = r.id AND s.author_id = subject)
               OR EXISTS (SELECT 1 FROM rooms room WHERE room.id = r.room_id AND room.creator_id = subject)
            RETURNING 1
        )
        SELECT COUNT(*) FROM removed
    $$;

CREATE FUNCTION nexis_invalidate_changed_agent_source() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
    BEGIN
        DELETE FROM agent_runs r
        USING agent_run_sources s
        WHERE r.id = s.run_id AND s.room_id = OLD.room_id AND s.message_id = OLD.id;
        RETURN NEW;
    END;
    $$;

CREATE TRIGGER invalidate_changed_agent_source
    AFTER UPDATE OF sender_id, content, content_bytes ON messages
    FOR EACH ROW
    WHEN (OLD.sender_id IS DISTINCT FROM NEW.sender_id
        OR OLD.content IS DISTINCT FROM NEW.content
        OR OLD.content_bytes IS DISTINCT FROM NEW.content_bytes)
    EXECUTE FUNCTION nexis_invalidate_changed_agent_source();
