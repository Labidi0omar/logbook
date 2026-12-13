-- What the user wants to build. A feature from the history gets a row only once
-- the user sorts it or writes something about it.
CREATE TABLE plan_items (
    id         INTEGER PRIMARY KEY,
    project_id INTEGER NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
    -- Reports about a feature with this name are about this item.
    title      TEXT NOT NULL,
    note       TEXT NOT NULL DEFAULT '',
    -- NULL: not sorted yet.
    kind       TEXT CHECK (kind IN ('main', 'cool', 'part', 'fix')),
    stage      TEXT NOT NULL CHECK (stage IN ('idea', 'planned', 'doing', 'done')),
    -- When the user chose the stage. A later report decides instead.
    stage_at   INTEGER NOT NULL,
    created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX plan_by_project ON plan_items (project_id);

-- What an idea was made from. Without it, it stays with the project.
ALTER TABLE inbox_items ADD COLUMN plan_id INTEGER REFERENCES plan_items (id) ON DELETE SET NULL;
CREATE INDEX inbox_by_plan ON inbox_items (plan_id);

-- The search index gets a new kind. It is only a copy, so it is made again.
DROP TABLE search_entries;
INSERT INTO search (search) VALUES ('delete-all');
CREATE TABLE search_entries (
    id   INTEGER PRIMARY KEY,
    kind TEXT NOT NULL CHECK (kind IN ('card', 'inbox', 'commit', 'entry', 'chat', 'plan')),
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

CREATE TRIGGER plan_added AFTER INSERT ON plan_items BEGIN
    INSERT INTO search_entries (kind, ref, body)
    VALUES ('plan', new.id, concat_ws(char(10), new.title, new.note));
END;
CREATE TRIGGER plan_changed AFTER UPDATE OF title, note ON plan_items BEGIN
    UPDATE search_entries SET body = concat_ws(char(10), new.title, new.note)
    WHERE kind = 'plan' AND ref = CAST(new.id AS TEXT);
END;
CREATE TRIGGER plan_deleted AFTER DELETE ON plan_items BEGIN
    DELETE FROM search_entries WHERE kind = 'plan' AND ref = CAST(old.id AS TEXT);
END;

INSERT INTO search_entries (kind, ref, body) SELECT 'commit', hash, message FROM commits;
INSERT INTO search_entries (kind, ref, body)
SELECT 'card', id, concat_ws(char(10), doing, broken, next, note) FROM cards;
INSERT INTO search_entries (kind, ref, body)
SELECT 'inbox', id, concat_ws(char(10), name, text, note) FROM inbox_items;
INSERT INTO search_entries (kind, ref, body)
SELECT 'entry', id, concat_ws(char(10), feature, did, broken, next, note) FROM work_entries;
INSERT INTO search_entries (kind, ref, body)
SELECT 'chat', id,
       concat_ws(char(10), title,
                 (SELECT group_concat(value ->> 'text', char(10)) FROM json_each(asked)))
FROM chats;
