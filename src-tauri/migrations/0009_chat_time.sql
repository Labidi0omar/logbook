-- When a Claude Code session was really at work: JSON, a list of [start, end].
ALTER TABLE chats ADD COLUMN active TEXT NOT NULL DEFAULT '[]';
-- Reads every session file again, to fill that in.
DELETE FROM chat_files;
