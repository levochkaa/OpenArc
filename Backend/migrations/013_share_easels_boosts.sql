-- Shared links to an Easel, which anyone with the link can view, and to a
-- Boost, which anyone with the link can add.
ALTER TABLE shares DROP CONSTRAINT IF EXISTS shares_kind_check;
ALTER TABLE shares ADD CONSTRAINT shares_kind_check
  CHECK (kind IN ('space', 'folder', 'quote', 'easel', 'boost'));

-- A shared Easel's pictures: the bytes live in the shares bucket under
-- object_key, a key of its own for each publish; each publish replaces them,
-- removing the link removes them.
CREATE TABLE IF NOT EXISTS share_images (
  share_id text NOT NULL REFERENCES shares(id) ON DELETE CASCADE,
  name text NOT NULL,
  content_type text NOT NULL,
  size bigint NOT NULL,
  object_key text NOT NULL UNIQUE,
  PRIMARY KEY (share_id, name)
);

CREATE INDEX IF NOT EXISTS share_images_share_idx ON share_images(share_id);

-- Objects to remove from the bucket: every picture row that goes, also with
-- its link or account, is queued here in the same transaction, and the
-- server removes the object afterwards, retrying until the bucket answers.
CREATE TABLE IF NOT EXISTS share_object_deletions (
  object_key text PRIMARY KEY,
  queued_at timestamptz NOT NULL DEFAULT now()
);

-- queued_at also schedules cleanup after an interrupted upload or failed deletion.
CREATE INDEX IF NOT EXISTS share_object_deletions_due_idx ON share_object_deletions(queued_at, object_key);

CREATE OR REPLACE FUNCTION queue_share_object_deletion() RETURNS trigger AS $$
BEGIN
  INSERT INTO share_object_deletions (object_key) VALUES (OLD.object_key) ON CONFLICT DO NOTHING;
  RETURN OLD;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS share_images_queue_deletion ON share_images;
CREATE TRIGGER share_images_queue_deletion AFTER DELETE ON share_images
  FOR EACH ROW EXECUTE FUNCTION queue_share_object_deletion();
