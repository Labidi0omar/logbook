-- One row per setting. `value` is JSON, so lists and numbers keep their type.
CREATE TABLE settings (
    key   TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
) STRICT;
