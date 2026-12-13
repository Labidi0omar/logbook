-- The user pressed Done on what this card says comes next.
ALTER TABLE cards ADD COLUMN step_done INTEGER NOT NULL DEFAULT 0;

-- Claude Code was asked to fill in the history. Reading about old work isn't work.
ALTER TABLE chat_files ADD COLUMN fills_in INTEGER NOT NULL DEFAULT 0;
-- Reads every session file again, to find those.
DELETE FROM chat_files;

-- Clearer colors, in the same order.
UPDATE projects SET color = CASE color
    WHEN '#4f8fd0' THEN '#6ea8ff'
    WHEN '#d0764f' THEN '#ff8a5c'
    WHEN '#4fa58a' THEN '#4fd1a5'
    WHEN '#b06fc4' THEN '#c78bff'
    WHEN '#c79a3b' THEN '#f2c14e'
    WHEN '#d0607f' THEN '#ff7aa2'
    WHEN '#6f7bd6' THEN '#8f96ff'
    WHEN '#7d9a4a' THEN '#a5cf5b'
    ELSE color
END;
-- And two more, for the first projects that had to share one.
WITH shared AS (
    SELECT id, row_number() OVER (ORDER BY id) AS place FROM (
        SELECT id, row_number() OVER (PARTITION BY color ORDER BY id) AS copy FROM projects
    ) WHERE copy > 1
)
UPDATE projects SET color = iif(place = 1, '#5cc8e8', '#e8785c')
FROM shared WHERE shared.id = projects.id AND place <= 2;
