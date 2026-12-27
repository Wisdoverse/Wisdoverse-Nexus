\if :{?invitations}
\else
\set invitations 128
\endif

INSERT INTO rooms (id,name,creator_id,topic,created_at)
SELECT 'r' || lpad(i::text,4,'0'), 'Room ' || i, 'owner', NULL, '2026-01-01T00:00:00Z'::timestamptz
FROM generate_series(1,2048) AS i;
INSERT INTO room_members (room_id,member_id)
SELECT id, 'm' || j FROM rooms CROSS JOIN generate_series(1,:'invitations'::integer) AS j;
INSERT INTO room_members (room_id,member_id) VALUES ('r0001','reader'),('r2048','reader');
VACUUM ANALYZE rooms;
VACUUM ANALYZE room_members;
SELECT (select count(*) from rooms), count(*) FROM room_members;
