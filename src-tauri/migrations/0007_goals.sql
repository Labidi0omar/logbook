CREATE TABLE goals (
    id         INTEGER PRIMARY KEY,
    title      TEXT NOT NULL,
    -- A calendar day, YYYY-MM-DD.
    deadline   TEXT,
    created_at INTEGER NOT NULL
) STRICT;

CREATE TABLE goal_items (
    id      INTEGER PRIMARY KEY,
    goal_id INTEGER NOT NULL REFERENCES goals (id) ON DELETE CASCADE,
    text    TEXT NOT NULL,
    done    INTEGER NOT NULL DEFAULT 0,
    -- A calendar day, YYYY-MM-DD.
    due     TEXT
) STRICT;
CREATE INDEX goal_items_by_goal ON goal_items (goal_id);

-- The goal that work on this project counts toward.
ALTER TABLE projects ADD COLUMN goal_id INTEGER REFERENCES goals (id) ON DELETE SET NULL;
