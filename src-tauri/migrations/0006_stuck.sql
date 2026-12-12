-- Each time the user asked for help with "I'm stuck". The question isn't kept here.
CREATE TABLE stuck_events (
    id         INTEGER PRIMARY KEY,
    project_id INTEGER NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
    ts         INTEGER NOT NULL
) STRICT;
CREATE INDEX stuck_by_time ON stuck_events (ts);
