-- A web sign-in started with `link=1` adds the provider's identity to the
-- account of the app that finishes it. The callback keeps the identity here
-- and creates no account; only the signed-in app that holds the verifier can
-- attach it. The row goes with the hourly cleanup.
ALTER TABLE auth_web_sign_ins ADD COLUMN IF NOT EXISTS is_link boolean NOT NULL DEFAULT false;
ALTER TABLE auth_web_sign_ins ADD COLUMN IF NOT EXISTS link_subject text;
ALTER TABLE auth_web_sign_ins ADD COLUMN IF NOT EXISTS link_email text;
ALTER TABLE auth_web_sign_ins ADD COLUMN IF NOT EXISTS link_email_verified boolean;
ALTER TABLE auth_web_sign_ins ADD COLUMN IF NOT EXISTS link_apple_refresh_token text;
ALTER TABLE auth_web_sign_ins ADD COLUMN IF NOT EXISTS link_apple_client_id text;
