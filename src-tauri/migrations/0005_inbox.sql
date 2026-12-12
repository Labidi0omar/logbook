CREATE TABLE inbox_items (
    id          INTEGER PRIMARY KEY,
    -- NULL: not sorted yet. Deleting a project puts its items back in the inbox.
    project_id  INTEGER REFERENCES projects (id) ON DELETE SET NULL,
    kind        TEXT NOT NULL CHECK (kind IN ('image', 'file', 'text')),
    -- The original file name. Empty for text.
    name        TEXT NOT NULL DEFAULT '',
    -- The copy in Logbook's own inbox folder. NULL for text.
    stored_name TEXT,
    text        TEXT,
    note        TEXT NOT NULL DEFAULT '',
    source      TEXT NOT NULL CHECK (source IN ('drop', 'paste', 'watch')),
    created_at  INTEGER NOT NULL
) STRICT;
CREATE INDEX inbox_by_project ON inbox_items (project_id, created_at);

-- Files in the watched folder that were already handled. One that changed since
-- counts as new.
CREATE TABLE watched_files (
    path     TEXT PRIMARY KEY NOT NULL,
    size     INTEGER NOT NULL,
    modified INTEGER NOT NULL
) STRICT;

-- Everything that can be searched, kept up to date by the triggers below. It
-- has its own ids because a commit only has a hash.
CREATE TABLE search_entries (
    id   INTEGER PRIMARY KEY,
    kind TEXT NOT NULL CHECK (kind IN ('card', 'inbox', 'commit')),
    ref  TEXT NOT NULL,
    body TEXT NOT NULL,
    UNIQUE (kind, ref)
) STRICT;
CREATE VIRTUAL TABLE search USING fts5 (
    body, content = 'search_entries', content_rowid = 'id',
    tokenize = 'unicode61 remove_diacritics 2', prefix = '2 3'
);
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

CREATE TRIGGER commits_added AFTER INSERT ON commits BEGIN
    INSERT INTO search_entries (kind, ref, body) VALUES ('commit', new.hash, new.message);
END;
CREATE TRIGGER commits_deleted AFTER DELETE ON commits BEGIN
    DELETE FROM search_entries WHERE kind = 'commit' AND ref = old.hash;
END;

CREATE TRIGGER cards_added AFTER INSERT ON cards BEGIN
    INSERT INTO search_entries (kind, ref, body)
    VALUES ('card', new.id, concat_ws(char(10), new.doing, new.broken, new.next, new.note));
END;
CREATE TRIGGER cards_changed AFTER UPDATE OF doing, broken, next, note ON cards BEGIN
    UPDATE search_entries
    SET body = concat_ws(char(10), new.doing, new.broken, new.next, new.note)
    WHERE kind = 'card' AND ref = CAST(new.id AS TEXT);
END;
CREATE TRIGGER cards_deleted AFTER DELETE ON cards BEGIN
    DELETE FROM search_entries WHERE kind = 'card' AND ref = CAST(old.id AS TEXT);
END;

CREATE TRIGGER inbox_added AFTER INSERT ON inbox_items BEGIN
    INSERT INTO search_entries (kind, ref, body)
    VALUES ('inbox', new.id, concat_ws(char(10), new.name, new.text, new.note));
END;
CREATE TRIGGER inbox_changed AFTER UPDATE OF name, text, note ON inbox_items BEGIN
    UPDATE search_entries SET body = concat_ws(char(10), new.name, new.text, new.note)
    WHERE kind = 'inbox' AND ref = CAST(new.id AS TEXT);
END;
CREATE TRIGGER inbox_deleted AFTER DELETE ON inbox_items BEGIN
    DELETE FROM search_entries WHERE kind = 'inbox' AND ref = CAST(old.id AS TEXT);
END;

INSERT INTO search_entries (kind, ref, body) SELECT 'commit', hash, message FROM commits;
INSERT INTO search_entries (kind, ref, body)
SELECT 'card', id, concat_ws(char(10), doing, broken, next, note) FROM cards;
