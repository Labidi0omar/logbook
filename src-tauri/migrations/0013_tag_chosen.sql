-- Whether the user chose the tag, or chose to have none. An AI only gives a tag
-- to what the user left open.
ALTER TABLE plan_items ADD COLUMN kind_chosen INTEGER NOT NULL DEFAULT 0
    CHECK (kind_chosen IN (0, 1));
UPDATE plan_items SET kind_chosen = 1 WHERE kind IS NOT NULL;
