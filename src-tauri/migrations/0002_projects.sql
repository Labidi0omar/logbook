CREATE TABLE projects (
    id         INTEGER PRIMARY KEY,
    name       TEXT NOT NULL,
    color      TEXT NOT NULL,
    created_at INTEGER NOT NULL
) STRICT;

CREATE TABLE repos (
    id              INTEGER PRIMARY KEY,
    project_id      INTEGER NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
    path            TEXT NOT NULL UNIQUE,
    last_scanned_at INTEGER,
    -- JSON list of the branch tips seen by the last scan. NULL: read everything.
    tips            TEXT,
    last_error      TEXT
) STRICT;
CREATE INDEX repos_by_project ON repos (project_id);

-- Only the user's own, non-merge commits. All times are UTC seconds.
CREATE TABLE commits (
    hash          TEXT PRIMARY KEY NOT NULL,
    repo_id       INTEGER NOT NULL REFERENCES repos (id) ON DELETE CASCADE,
    ts            INTEGER NOT NULL,
    author_email  TEXT NOT NULL,
    message       TEXT NOT NULL,
    files_changed INTEGER NOT NULL,
    insertions    INTEGER NOT NULL,
    deletions     INTEGER NOT NULL,
    is_ignored    INTEGER NOT NULL
) STRICT;
CREATE INDEX commits_by_repo ON commits (repo_id, ts);

-- The tables below are derived from commits and can be rebuilt at any time.
CREATE TABLE sessions (
    id         INTEGER PRIMARY KEY,
    project_id INTEGER NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
    start_ts   INTEGER NOT NULL,
    end_ts     INTEGER NOT NULL,
    commits    INTEGER NOT NULL
) STRICT;
CREATE INDEX sessions_by_project ON sessions (project_id, start_ts);

CREATE TABLE daily_stats (
    day        TEXT NOT NULL,
    project_id INTEGER NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
    seconds    INTEGER NOT NULL,
    commits    INTEGER NOT NULL,
    PRIMARY KEY (day, project_id)
) STRICT;

-- Across all projects. Time spent on two projects at once counts once here.
CREATE TABLE daily_totals (
    day     TEXT PRIMARY KEY NOT NULL,
    seconds INTEGER NOT NULL,
    commits INTEGER NOT NULL
) STRICT;
