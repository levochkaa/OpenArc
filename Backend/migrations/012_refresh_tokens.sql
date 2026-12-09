-- A device's refresh token, kept as its SHA-256. A refresh replaces it and
-- keeps the one it replaced as the previous token, which still works until
-- the new one is used: a client that lost the answer to a refresh can send
-- its old token again. Deleting the device or the account ends both.
ALTER TABLE devices
  ADD COLUMN refresh_token_hash text,
  ADD COLUMN previous_refresh_token_hash text,
  ADD COLUMN refresh_token_used_at timestamptz;

CREATE UNIQUE INDEX devices_refresh_token_hash_idx ON devices(refresh_token_hash)
  WHERE refresh_token_hash IS NOT NULL;
CREATE INDEX devices_previous_refresh_token_hash_idx ON devices(previous_refresh_token_hash)
  WHERE previous_refresh_token_hash IS NOT NULL;
