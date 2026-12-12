-- Only a few projects can be active at once; `status.rs` keeps to the limit.
ALTER TABLE projects ADD COLUMN status TEXT NOT NULL DEFAULT 'active'
    CHECK (status IN ('active', 'frozen', 'done'));
-- Both are only set while the project is frozen.
ALTER TABLE projects ADD COLUMN frozen_at INTEGER;
ALTER TABLE projects ADD COLUMN frozen_reason TEXT;

-- The projects worked on last stay active, up to the limit.
UPDATE projects SET status = 'frozen', frozen_at = unixepoch()
WHERE id NOT IN (
    SELECT projects.id FROM projects
    LEFT JOIN repos ON project_id = projects.id
    LEFT JOIN commits ON repo_id = repos.id
    GROUP BY projects.id
    ORDER BY max(ts) DESC NULLS LAST, projects.id DESC
    LIMIT min(3, max(1, coalesce(
        (SELECT CAST(value AS INTEGER) FROM settings WHERE key = 'active_project_limit'), 2)))
);
