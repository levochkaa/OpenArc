-- Each Split View has its own public link. The existing unique index
-- (user_id, kind, source_id) keeps another kind's link separate.
ALTER TABLE shares DROP CONSTRAINT shares_kind_check;
ALTER TABLE shares ADD CONSTRAINT shares_kind_check
  CHECK (kind IN ('space', 'folder', 'quote', 'easel', 'boost', 'split'));
