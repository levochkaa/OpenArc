-- Whether a folder is open, synced with the folder. NULL until a client that
-- sends it creates or patches the folder: older clients never name the field,
-- so their writes leave it as it is.
ALTER TABLE folders ADD COLUMN is_expanded boolean;
