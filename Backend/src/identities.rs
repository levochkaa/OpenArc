//! The ways to sign in to one account: listing them, adding Apple, Google or
//! GitHub to an account that is already signed in, and removing one.
//!
//! The account's address is its email way: a code sent there signs in to this
//! account, whatever else is linked. It cannot be removed, and removing the
//! provider it came from keeps it. Accounts are never merged: an identity, or
//! a verified email, of another account is refused.

use crate::account::{AccountService, AppleGrant, AppleTokens, queue_apple_revocation, store_apple_grant};
use crate::auth::AuthService;
use crate::error::{ApiError, ApiResult};
use crate::signin::{Identity, WebProvider, lock_email, lock_identity, take_web_code};
use deadpool_postgres::{Pool, Transaction};
use serde_json::{Value, json};
use uuid::Uuid;

const TAKEN: &str = "This sign-in method belongs to another OpenArc account";
const ONE_PER_PROVIDER: &str = "The account already has another sign-in of this provider";
const LAST_WAY: &str = "This is the only way to sign in to the account";
/// Addresses Apple makes for Hide My Email. People don't know them, so a code
/// sent there is not a way to sign in.
const APPLE_RELAY: &str = "@privaterelay.appleid.com";

#[derive(Clone)]
pub struct IdentityService {
    pool: Pool,
    auth: AuthService,
    apple: AppleTokens,
    account: AccountService,
    /// Whether this server sends codes, without which an address is no way in.
    sends_codes: bool,
}

/// A stored identity of the account.
struct Linked {
    provider: String,
    subject: String,
    email: Option<String>,
    email_verified: bool,
    grant: Option<AppleGrant>,
}

impl Linked {
    fn verified_email(&self) -> Option<&str> {
        self.email.as_deref().filter(|_| self.email_verified)
    }

    fn is_web(&self) -> bool {
        self.provider != "email"
    }
}

/// What the account signs in with.
struct Methods {
    linked: Vec<Linked>,
    address: Option<String>,
}

fn same(left: &str, right: &str) -> bool {
    left.to_lowercase() == right.to_lowercase()
}

fn takes_codes(email: &str) -> bool {
    !email.to_lowercase().ends_with(APPLE_RELAY)
}

impl Methods {
    /// The address codes go to: the account's own once a provider or a code
    /// verified it, else another verified one.
    fn code_email(&self) -> Option<&str> {
        let own = self.address.as_deref().filter(|address| self.is_verified(address) && takes_codes(address));
        own.or_else(|| self.linked.iter().filter_map(Linked::verified_email).find(|email| takes_codes(email)))
    }

    fn is_verified(&self, address: &str) -> bool {
        self.linked.iter().filter_map(Linked::verified_email).any(|email| same(email, address))
    }

    /// Whether a way in remains without the provider. The account's address
    /// stays when the provider that brought it goes.
    fn can_unlink(&self, provider: &str, sends_codes: bool) -> bool {
        if self.linked.iter().any(|linked| linked.is_web() && linked.provider != provider) {
            return true;
        }
        sends_codes && self.code_email().is_some_and(|email| self.keeps(email, provider))
    }

    fn keeps(&self, email: &str, provider: &str) -> bool {
        self.address.as_deref().is_some_and(|address| same(address, email))
            || self.linked.iter().any(|linked| {
                linked.provider != provider && linked.verified_email().is_some_and(|own| same(own, email))
            })
    }

    fn json(&self, sends_codes: bool) -> Value {
        let mut identities: Vec<Value> = Vec::new();
        for provider in ["apple", "google", "github"] {
            let mut own = self.linked.iter().filter(|linked| linked.provider == provider).peekable();
            if own.peek().is_some() {
                let email = own.find_map(|linked| linked.email.clone());
                identities.push(json!({
                    "provider": provider,
                    "email": email,
                    "canUnlink": self.can_unlink(provider, sends_codes),
                }));
            }
        }
        json!({"email": self.code_email().filter(|_| sends_codes), "identities": identities})
    }
}

/// Holds the account's row to the end of the transaction; Unauthorized once deleted.
async fn lock_account(tx: &Transaction<'_>, user_id: Uuid) -> ApiResult<()> {
    tx.query_opt("SELECT 1 FROM app_users WHERE id = $1 FOR UPDATE", &[&user_id])
        .await?
        .map(|_| ())
        .ok_or(ApiError::Unauthorized)
}

/// The account's address and identities; Unauthorized once deleted.
async fn methods(tx: &Transaction<'_>, user_id: Uuid) -> ApiResult<Methods> {
    let user =
        tx.query_opt("SELECT email FROM app_users WHERE id = $1", &[&user_id]).await?.ok_or(ApiError::Unauthorized)?;
    let rows = tx
        .query(
            "SELECT provider, subject, email, email_verified, apple_refresh_token, apple_client_id
             FROM auth_identities WHERE user_id = $1 ORDER BY created_at, provider",
            &[&user_id],
        )
        .await?;
    let linked = rows
        .into_iter()
        .map(|row| {
            let token: Option<String> = row.get("apple_refresh_token");
            let client_id: Option<String> = row.get("apple_client_id");
            Linked {
                provider: row.get("provider"),
                subject: row.get("subject"),
                email: row.get("email"),
                email_verified: row.get("email_verified"),
                grant: token.zip(client_id).map(|(refresh_token, client_id)| AppleGrant { client_id, refresh_token }),
            }
        })
        .collect();
    Ok(Methods { linked, address: user.get("email") })
}

impl IdentityService {
    pub fn new(pool: Pool, auth: AuthService, apple: AppleTokens, account: AccountService, sends_codes: bool) -> Self {
        Self { pool, auth, apple, account, sends_codes }
    }

    pub async fn list(&self, user_id: Uuid) -> ApiResult<Value> {
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        let methods = methods(&tx, user_id).await?;
        tx.commit().await?;
        Ok(methods.json(self.sends_codes))
    }

    /// Adds the identity a web sign-in started with `link=1` ended in. The
    /// code works once, only with its verifier.
    pub async fn link_web(&self, user_id: Uuid, body: &Value) -> ApiResult<Value> {
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        let row = take_web_code(&tx, body, true)
            .await?
            .ok_or_else(|| ApiError::status(410, "The sign-in code is invalid or expired"))?;
        let provider: String = row.get("provider");
        let provider = WebProvider::parse(&provider).ok_or_else(|| anyhow::anyhow!("unknown provider {provider}"))?;
        let identity = Identity {
            provider: provider.name(),
            subject: row.get("link_subject"),
            email: row.get("link_email"),
            email_verified: row.get::<_, Option<bool>>("link_email_verified").unwrap_or(false),
        };
        let token: Option<String> = row.get("link_apple_refresh_token");
        let client_id: Option<String> = row.get("link_apple_client_id");
        let grant = token.zip(client_id).map(|(refresh_token, client_id)| AppleGrant { client_id, refresh_token });
        self.link(&tx, user_id, &identity, grant.as_ref()).await?;
        let methods = methods(&tx, user_id).await?;
        tx.commit().await?;
        Ok(methods.json(self.sends_codes))
    }

    /// Adds the identity of native Sign in with Apple.
    pub async fn link_apple(&self, user_id: Uuid, body: &Value) -> ApiResult<Value> {
        let field = |key: &str| body.get(key).and_then(Value::as_str);
        let apple = self.auth.verify_apple_identity_token(field("identityToken").unwrap_or_default()).await?;
        let grant = self.apple.redeem(&apple.audience, field("authorizationCode"), None, &apple.apple_subject).await;
        let identity = Identity {
            provider: "apple",
            subject: apple.apple_subject,
            email: apple.email,
            email_verified: apple.email_verified,
        };
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        self.link(&tx, user_id, &identity, grant.as_ref()).await?;
        let methods = methods(&tx, user_id).await?;
        tx.commit().await?;
        Ok(methods.json(self.sends_codes))
    }

    /// Takes the locks a first sign-in takes, in its order, so the identity
    /// cannot also start an account of its own.
    async fn link(
        &self,
        tx: &Transaction<'_>,
        user_id: Uuid,
        identity: &Identity,
        grant: Option<&AppleGrant>,
    ) -> ApiResult<()> {
        lock_identity(tx, identity).await?;
        let owner: Option<Uuid> = tx
            .query_opt(
                "SELECT user_id FROM auth_identities WHERE provider = $1 AND subject = $2",
                &[&identity.provider, &identity.subject],
            )
            .await?
            .map(|row| row.get("user_id"));
        if owner.is_some_and(|owner| owner != user_id) {
            return Err(ApiError::Conflict(TAKEN.to_string()));
        }
        // A code to this address must keep leading to the account it leads to now.
        if let Some(email) = identity.email.as_deref().filter(|_| identity.email_verified) {
            lock_email(tx, email).await?;
            let other = tx
                .query_opt(
                    "SELECT 1 FROM auth_identities
                     WHERE email_verified AND lower(email) = lower($1) AND user_id <> $2 LIMIT 1",
                    &[&email, &user_id],
                )
                .await?;
            if other.is_some() {
                return Err(ApiError::Conflict(TAKEN.to_string()));
            }
        }
        lock_account(tx, user_id).await?;
        let before = methods(tx, user_id).await?;
        if owner.is_none() && before.linked.iter().any(|linked| linked.provider == identity.provider) {
            return Err(ApiError::Conflict(ONE_PER_PROVIDER.to_string()));
        }
        tx.execute(
            "INSERT INTO auth_identities (provider, subject, user_id, email, email_verified)
             VALUES ($1, $2, $3, $4, $5)
             ON CONFLICT (provider, subject) DO UPDATE SET
               email = COALESCE(EXCLUDED.email, auth_identities.email),
               email_verified = auth_identities.email_verified OR EXCLUDED.email_verified,
               updated_at = now()",
            &[&identity.provider, &identity.subject, &user_id, &identity.email, &identity.email_verified],
        )
        .await?;
        store_apple_grant(tx, &identity.subject, grant).await?;
        tx.execute(
            "UPDATE app_users SET email = COALESCE(email, $2), updated_at = now() WHERE id = $1",
            &[&user_id, &identity.email],
        )
        .await?;
        Ok(())
    }

    /// Removes a provider from the account, and what only it brought: another
    /// address codes could go to, and OpenArc's access at Apple. Removing one
    /// that is not there answers with the list again, for a retry after a lost
    /// reply.
    pub async fn unlink(&self, user_id: Uuid, provider: &str) -> ApiResult<Value> {
        let provider =
            WebProvider::parse(provider).ok_or_else(|| ApiError::status(404, "Unknown sign-in method"))?.name();
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        // The address before the account's row, as a first sign-in locks them.
        if let Some(address) = tx
            .query_opt("SELECT email FROM app_users WHERE id = $1", &[&user_id])
            .await?
            .and_then(|row| row.get::<_, Option<String>>("email"))
        {
            lock_email(&tx, &address).await?;
        }
        lock_account(&tx, user_id).await?;
        let before = methods(&tx, user_id).await?;
        let (removed, kept): (Vec<&Linked>, Vec<&Linked>) =
            before.linked.iter().partition(|linked| linked.provider == provider);
        if removed.is_empty() {
            tx.commit().await?;
            return Ok(before.json(self.sends_codes));
        }
        if !before.can_unlink(provider, self.sends_codes) {
            return Err(ApiError::Conflict(LAST_WAY.to_string()));
        }
        let mut revocations = Vec::new();
        for grant in removed.iter().filter_map(|linked| linked.grant.as_ref()) {
            revocations.push(queue_apple_revocation(&tx, grant).await?);
        }
        tx.execute("DELETE FROM auth_identities WHERE user_id = $1 AND provider = $2", &[&user_id, &provider]).await?;
        if provider == "apple" {
            // A server before identities looked Apple accounts up here, and sign-in still does.
            tx.execute("UPDATE app_users SET apple_subject = NULL WHERE id = $1", &[&user_id]).await?;
        }
        let own = before.address.as_deref().filter(|address| before.is_verified(address) && takes_codes(address));
        // Codes to the provider's other address no longer open this account.
        for linked in kept.iter().filter(|linked| !linked.is_web()) {
            let brought =
                removed.iter().filter_map(|linked| linked.verified_email()).any(|email| same(email, &linked.subject));
            let stays = own.is_some_and(|own| same(own, &linked.subject))
                || kept.iter().any(|other| {
                    other.is_web() && other.verified_email().is_some_and(|email| same(email, &linked.subject))
                });
            if brought && !stays {
                tx.execute(
                    "DELETE FROM auth_identities WHERE provider = 'email' AND subject = $1 AND user_id = $2",
                    &[&linked.subject, &user_id],
                )
                .await?;
            }
        }
        match own {
            // The account keeps its address, so a code sent there still opens it.
            Some(address) => {
                let address = address.to_lowercase();
                tx.execute(
                    "INSERT INTO auth_identities (provider, subject, user_id, email, email_verified)
                     VALUES ('email', $1, $2, $1, true) ON CONFLICT DO NOTHING",
                    &[&address, &user_id],
                )
                .await?;
            }
            // An address of Hide My Email goes with Apple.
            None => {
                let after = methods(&tx, user_id).await?;
                let address = match &after.address {
                    Some(address)
                        if after
                            .linked
                            .iter()
                            .any(|linked| linked.email.as_deref().is_some_and(|email| same(email, address))) =>
                    {
                        Some(address.clone())
                    }
                    _ => after
                        .code_email()
                        .map(str::to_string)
                        .or_else(|| after.linked.iter().find_map(|linked| linked.email.clone())),
                };
                tx.execute("UPDATE app_users SET email = $2 WHERE id = $1", &[&user_id, &address]).await?;
            }
        }
        tx.execute("UPDATE app_users SET updated_at = now() WHERE id = $1", &[&user_id]).await?;
        let after = methods(&tx, user_id).await?;
        tx.commit().await?;
        tracing::info!(user = %user_id, provider, "sign-in method removed");
        self.account.revoke_soon(revocations);
        Ok(after.json(self.sends_codes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn linked(provider: &str, email: Option<&str>, email_verified: bool) -> Linked {
        Linked {
            provider: provider.to_string(),
            subject: email.unwrap_or("subject").to_string(),
            email: email.map(str::to_string),
            email_verified,
            grant: None,
        }
    }

    fn methods(address: Option<&str>, linked: Vec<Linked>) -> Methods {
        Methods { linked, address: address.map(str::to_string) }
    }

    #[test]
    fn a_verified_address_is_a_way_in_and_lets_the_only_provider_go() {
        let account = methods(Some("Ada@example.test"), vec![linked("google", Some("ada@example.test"), true)]);
        assert_eq!(account.code_email(), Some("Ada@example.test"));
        assert!(account.can_unlink("google", true));
        assert!(!account.can_unlink("google", false), "a server that sends no codes");
    }

    #[test]
    fn an_unverified_or_hidden_address_does_not() {
        let unverified = methods(Some("x@example.test"), vec![linked("github", Some("x@example.test"), false)]);
        assert_eq!(unverified.code_email(), None);
        assert!(!unverified.can_unlink("github", true));
        let relay = "a1@privaterelay.appleid.com";
        let hidden = methods(Some(relay), vec![linked("apple", Some(relay), true)]);
        assert_eq!(hidden.code_email(), None);
        assert!(!hidden.can_unlink("apple", true));
        let both = methods(
            Some(relay),
            vec![linked("apple", Some(relay), true), linked("google", Some("ada@example.test"), true)],
        );
        assert_eq!(both.code_email(), Some("ada@example.test"));
        assert!(both.can_unlink("apple", true));
        assert!(both.can_unlink("google", true), "Apple still signs in");
    }

    #[test]
    fn lists_providers_in_order_with_the_address_codes_go_to() {
        let account = methods(
            Some("ada@icloud.test"),
            vec![
                linked("github", None, false),
                linked("apple", Some("ada@icloud.test"), true),
                linked("email", Some("ada@icloud.test"), true),
            ],
        );
        assert_eq!(
            account.json(true),
            json!({"email": "ada@icloud.test", "identities": [
                {"provider": "apple", "email": "ada@icloud.test", "canUnlink": true},
                {"provider": "github", "email": null, "canUnlink": true},
            ]})
        );
    }
}
