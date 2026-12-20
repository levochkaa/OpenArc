-- A NULL site remembers a deletion, including across offline client upgrades.
CREATE TABLE site_searches (
    user_id uuid NOT NULL REFERENCES app_users(id) ON DELETE CASCADE,
    id uuid NOT NULL,
    site jsonb,
    PRIMARY KEY (user_id, id)
);
