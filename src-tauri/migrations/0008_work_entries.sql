-- The history: what was done, written by the AI that did it or by the user.
CREATE TABLE work_entries (
    id         INTEGER PRIMARY KEY,
    project_id INTEGER NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
    -- 'me' for a note, 'user' for a feature the user added, or which AI wrote it.
    source     TEXT NOT NULL,
    -- The AI's session. A note can be about one too.
    session    TEXT NOT NULL DEFAULT '',
    feature    TEXT NOT NULL DEFAULT '',
    -- NULL for the user's own.
    state      TEXT CHECK (state IN ('works', 'untested', 'unfinished', 'broken')),
    did        TEXT NOT NULL DEFAULT '',
    broken     TEXT NOT NULL DEFAULT '',
    next       TEXT NOT NULL DEFAULT '',
    -- The user's own words. An AI never writes to it.
    note       TEXT NOT NULL DEFAULT '',
    started_at INTEGER NOT NULL,
    ended_at   INTEGER NOT NULL
) STRICT;
CREATE INDEX work_by_project ON work_entries (project_id, ended_at);

-- What one Claude Code session did for a project on one day, read from the
-- file Claude Code keeps of it.
CREATE TABLE chats (
    id         INTEGER PRIMARY KEY,
    project_id INTEGER NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
    session    TEXT NOT NULL,
    day        TEXT NOT NULL,
    title      TEXT NOT NULL DEFAULT '',
    -- Where the session was started. It can only be continued from there.
    folder     TEXT NOT NULL DEFAULT '',
    -- JSON: what the user asked, and the files that were changed.
    asked      TEXT NOT NULL,
    files      TEXT NOT NULL,
    started_at INTEGER NOT NULL,
    ended_at   INTEGER NOT NULL,
    -- The user deleted it. The row stays, or it would be read again.
    hidden     INTEGER NOT NULL DEFAULT 0,
    UNIQUE (project_id, session, day)
) STRICT;
-- How far each of those files was read.
CREATE TABLE chat_files (
    path    TEXT PRIMARY KEY,
    size    INTEGER NOT NULL,
    read_to INTEGER NOT NULL,
    -- What the result depended on. If that changes, the file is read again.
    basis   TEXT NOT NULL,
    title   TEXT NOT NULL,
    folder  TEXT NOT NULL
) STRICT;

-- Pictures that belong to an entry. Without it they stay with the project.
ALTER TABLE inbox_items ADD COLUMN entry_id INTEGER REFERENCES work_entries (id) ON DELETE SET NULL;
CREATE INDEX inbox_by_entry ON inbox_items (entry_id);
-- A left-off note that comes from an entry.
ALTER TABLE cards ADD COLUMN entry_id INTEGER REFERENCES work_entries (id) ON DELETE CASCADE;
CREATE UNIQUE INDEX card_of_entry ON cards (entry_id);

-- The search index gets two new kinds. It is only a copy, so it is made again.
DROP TABLE search_entries;
INSERT INTO search (search) VALUES ('delete-all');
CREATE TABLE search_entries (
    id   INTEGER PRIMARY KEY,
    kind TEXT NOT NULL CHECK (kind IN ('card', 'inbox', 'commit', 'entry', 'chat')),
    ref  TEXT NOT NULL,
    body TEXT NOT NULL,
    UNIQUE (kind, ref)
) STRICT;
CREATE TRIGGER search_entries_added AFTER INSERT ON search_entries BEGIN
    INSERT INTO search (rowid, body) VALUES (new.id, new.body);
END;
CREATE TRIGGER search_entries_deleted AFTER DELETE ON search_entries BEGIN
    INSERT INTO search (search, rowid, body) VALUES ('delete', old.id, old.body);
END;
CREATE TRIGGER search_entries_changed AFTER UPDATE ON search_entries BEGIN
    INSERT INTO search (search, rowid, body) VALUES ('delete', old.id, old.body);
    INSERT INTO search (rowid, body) VALUES (new.id, new.body);
END;

CREATE TRIGGER entries_added AFTER INSERT ON work_entries BEGIN
    INSERT INTO search_entries (kind, ref, body)
    VALUES ('entry', new.id,
            concat_ws(char(10), new.feature, new.did, new.broken, new.next, new.note));
END;
CREATE TRIGGER entries_changed
AFTER UPDATE OF feature, did, broken, next, note ON work_entries BEGIN
    UPDATE search_entries
    SET body = concat_ws(char(10), new.feature, new.did, new.broken, new.next, new.note)
    WHERE kind = 'entry' AND ref = CAST(new.id AS TEXT);
END;
CREATE TRIGGER entries_deleted AFTER DELETE ON work_entries BEGIN
    DELETE FROM search_entries WHERE kind = 'entry' AND ref = CAST(old.id AS TEXT);
END;

CREATE TRIGGER chats_added AFTER INSERT ON chats BEGIN
    INSERT INTO search_entries (kind, ref, body)
    VALUES ('chat', new.id,
            concat_ws(char(10), new.title,
                      (SELECT group_concat(value ->> 'text', char(10)) FROM json_each(new.asked))));
END;
CREATE TRIGGER chats_changed AFTER UPDATE OF title, asked ON chats BEGIN
    UPDATE search_entries
    SET body = concat_ws(char(10), new.title,
                         (SELECT group_concat(value ->> 'text', char(10)) FROM json_each(new.asked)))
    WHERE kind = 'chat' AND ref = CAST(new.id AS TEXT);
END;
CREATE TRIGGER chats_deleted AFTER DELETE ON chats BEGIN
    DELETE FROM search_entries WHERE kind = 'chat' AND ref = CAST(old.id AS TEXT);
END;

INSERT INTO search_entries (kind, ref, body) SELECT 'commit', hash, message FROM commits;
INSERT INTO search_entries (kind, ref, body)
SELECT 'card', id, concat_ws(char(10), doing, broken, next, note) FROM cards;
INSERT INTO search_entries (kind, ref, body)
SELECT 'inbox', id, concat_ws(char(10), name, text, note) FROM inbox_items;
