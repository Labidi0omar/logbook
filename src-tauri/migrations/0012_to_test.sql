-- A new stage: built, but the user still has to try it. A check can't be
-- changed, so the column is made again.
ALTER TABLE plan_items ADD COLUMN new_stage TEXT NOT NULL DEFAULT 'idea'
    CHECK (new_stage IN ('idea', 'planned', 'doing', 'testing', 'done'));
UPDATE plan_items SET new_stage = stage;
ALTER TABLE plan_items DROP COLUMN stage;
ALTER TABLE plan_items RENAME COLUMN new_stage TO stage;
