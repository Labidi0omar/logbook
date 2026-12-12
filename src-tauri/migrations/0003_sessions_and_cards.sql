-- Whether an AI provider may read this project's repos.
ALTER TABLE projects ADD COLUMN allow_ai INTEGER NOT NULL DEFAULT 0;

-- Sessions the user started by hand. At most one is running.
CREATE TABLE timers (
    id         INTEGER PRIMARY KEY,
    project_id INTEGER NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
    start_ts   INTEGER NOT NULL,
    -- Updated while it runs, so a crash or sleep can't add hours to it.
    seen_ts    INTEGER NOT NULL,
    -- NULL: still running.
    end_ts     INTEGER
) STRICT;
CREATE INDEX timers_by_project ON timers (project_id, start_ts);
CREATE UNIQUE INDEX one_running_timer ON timers ((end_ts IS NULL)) WHERE end_ts IS NULL;

-- Derived tables: which time was started by hand.
ALTER TABLE sessions ADD COLUMN timed INTEGER NOT NULL DEFAULT 0;
ALTER TABLE daily_totals ADD COLUMN timed_seconds INTEGER NOT NULL DEFAULT 0;

-- Left-off notes. Sessions are rebuilt often, so a card keeps its own times.
CREATE TABLE cards (
    id            INTEGER PRIMARY KEY,
    project_id    INTEGER NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
    session_start INTEGER NOT NULL,
    session_end   INTEGER NOT NULL,
    doing         TEXT NOT NULL DEFAULT '',
    broken        TEXT NOT NULL DEFAULT '',
    next          TEXT NOT NULL DEFAULT '',
    -- The user's own line. Nothing else ever writes to it.
    note          TEXT NOT NULL DEFAULT '',
    -- 'commits' (no AI), 'claude', 'codex' or 'api'
    source        TEXT NOT NULL DEFAULT 'commits',
    -- The user changed the text, so it is never overwritten.
    edited        INTEGER NOT NULL DEFAULT 0,
    -- Still to be written. Survives quitting in the middle.
    queued        INTEGER NOT NULL DEFAULT 1,
    -- Why the AI couldn't write it.
    problem       TEXT
) STRICT;
CREATE INDEX cards_by_project ON cards (project_id, session_end);

CREATE TABLE ai_calls (
    id          INTEGER PRIMARY KEY,
    ts          INTEGER NOT NULL,
    provider    TEXT NOT NULL,
    -- NULL for a test call.
    project_id  INTEGER REFERENCES projects (id) ON DELETE CASCADE,
    duration_ms INTEGER NOT NULL,
    success     INTEGER NOT NULL,
    error       TEXT,
    -- What the provider answered, kept for failed calls only.
    output      TEXT
) STRICT;

-- Providers that were turned off because the repo changed during a call.
CREATE TABLE ai_blocks (
    provider TEXT PRIMARY KEY NOT NULL,
    reason   TEXT NOT NULL
) STRICT;
