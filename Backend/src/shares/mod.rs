//! Signed-in accounts can share a Space's or folder's pinned tabs, a Split View's ordered panes,
//! a quote, an Easel or a Boost. Anyone with the link can read its snapshot. Republishing the
//! same source and kind updates the link.

mod content;
pub mod page;
pub mod storage;

pub use content::{Kind, Normalized, is_image_name, normalize};

use crate::error::{ApiError, ApiResult};
use crate::time::js_iso;
use chrono::{DateTime, Utc};
use deadpool_postgres::Pool;
use serde_json::{Map, Value, json};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Notify;
use tokio_postgres::Row;
use uuid::Uuid;

/// Publishes per account in the last hour and the last day, updates included.
pub const PUBLISHES_PER_HOUR: i64 = 60;
pub const PUBLISHES_PER_DAY: i64 = 200;
/// The pictures of an account's shared Easels together, at most this large.
pub const IMAGE_BYTES_PER_ACCOUNT: i64 = 50 * 1024 * 1024;
/// Live links per account.
pub const MAX_SHARES: i64 = 1000;
pub const ID_LENGTH: usize = 10;
const ID_ALPHABET: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

/// Which kinds a client can list or a server accepts for publication.
/// Reading a public page and removing an owned link work across versions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShareVersion {
    V1,
    V2,
    V3,
}

impl ShareVersion {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "1" => Some(Self::V1),
            "2" => Some(Self::V2),
            "3" => Some(Self::V3),
            _ => None,
        }
    }

    fn kinds(self) -> &'static [&'static str] {
        match self {
            Self::V1 => &["space", "folder", "quote"],
            Self::V2 => &["space", "folder", "quote", "easel", "boost"],
            Self::V3 => &["space", "folder", "quote", "easel", "boost", "split"],
        }
    }

    pub fn allows(self, kind: &str) -> bool {
        self.kinds().contains(&kind)
    }
}

/// A share as anyone with its link reads it.
pub struct Share {
    pub id: String,
    pub kind: Kind,
    pub content: Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

pub struct ShareService {
    pool: Pool,
    base_url: String,
    /// The bucket of shared Easels' pictures; without one an Easel shares without pictures.
    objects: Option<storage::ObjectStore>,
    cleanup: Notify,
}

impl ShareService {
    /// `base_url` is where the public pages live, such as `https://openarcbrowser.app`.
    pub fn new(pool: Pool, base_url: &str, objects: Option<storage::ObjectStore>) -> Self {
        Self { pool, base_url: base_url.trim_end_matches('/').to_string(), objects, cleanup: Notify::new() }
    }

    pub fn page_url(&self, kind: Kind, id: &str) -> String {
        format!("{}/{}/{id}", self.base_url, kind.path())
    }

    /// Only an explicit publish for the same owner, kind and source updates a link.
    pub async fn publish(&self, user_id: Uuid, body: &Value) -> ApiResult<Value> {
        let share = normalize(body).map_err(ApiError::BadRequest)?;
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        if tx.query_opt("SELECT 1 FROM app_users WHERE id = $1", &[&user_id]).await?.is_none() {
            return Err(ApiError::Unauthorized);
        }
        // Publishes of one account take turns, so the limits hold.
        tx.execute("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))", &[&format!("shares:{user_id}")]).await?;
        tx.execute(
            "DELETE FROM share_publishes WHERE user_id = $1 AND published_at <= now() - interval '1 day'",
            &[&user_id],
        )
        .await?;
        let counts = tx
            .query_one(
                "SELECT count(*) FILTER (WHERE published_at > now() - interval '1 hour'), count(*)
                 FROM share_publishes WHERE user_id = $1",
                &[&user_id],
            )
            .await?;
        if counts.get::<_, i64>(0) >= PUBLISHES_PER_HOUR {
            return Err(ApiError::status(429, "Too many shared links this hour; try again later"));
        }
        if counts.get::<_, i64>(1) >= PUBLISHES_PER_DAY {
            return Err(ApiError::status(429, "Too many shared links today; try again tomorrow"));
        }
        let kind = share.kind.name();
        let updated = tx
            .query_opt(
                "UPDATE shares SET title = $4, excerpt = $5, item_count = $6, content = $7, updated_at = now()
                 WHERE user_id = $1 AND kind = $2 AND source_id = $3
                 RETURNING id, kind, source_id, title, excerpt, item_count, created_at, updated_at",
                &[&user_id, &kind, &share.source_id, &share.title, &share.excerpt, &share.item_count, &share.content],
            )
            .await?;
        let row = match updated {
            Some(row) => row,
            None => {
                let count: i64 =
                    tx.query_one("SELECT count(*) FROM shares WHERE user_id = $1", &[&user_id]).await?.get(0);
                if count >= MAX_SHARES {
                    return Err(ApiError::status(
                        429,
                        format!("You have {MAX_SHARES} shared links; remove some before sharing more"),
                    ));
                }
                self.insert(&tx, user_id, &share).await?
            }
        };
        // An Easel's pictures are those of its latest publish, within the account's room for pictures.
        let id: String = row.get("id");
        if !share.images.is_empty() {
            let Some(objects) = &self.objects else {
                return Err(ApiError::status(503, "This server keeps no pictures of shared Easels"));
            };
            let others: i64 = tx
                .query_one(
                    "SELECT coalesce(sum(i.size), 0)::bigint FROM share_images i
                     JOIN shares s ON s.id = i.share_id WHERE s.user_id = $1 AND s.id <> $2",
                    &[&user_id, &id],
                )
                .await?
                .get(0);
            let these: i64 = share.images.iter().map(|image| image.data.len() as i64).sum();
            if others + these > IMAGE_BYTES_PER_ACCOUNT {
                return Err(ApiError::status(
                    413,
                    format!(
                        "Your shared Easels' pictures would pass {} MB; stop sharing some Easels in Settings first",
                        IMAGE_BYTES_PER_ACCOUNT / 1024 / 1024
                    ),
                ));
            }
            // Reserve each new key durably before the first PUT. A failed or cancelled transaction,
            // including an ambiguous commit, leaves exactly the uncommitted objects in the queue.
            let keys: Vec<String> =
                share.images.iter().map(|_| format!("shares/{id}/{}", Uuid::new_v4().simple())).collect();
            // Don't wait indefinitely for a second connection if all publishers hold one.
            let journal = tokio::time::timeout(Duration::from_secs(1), self.pool.get())
                .await
                .map_err(|_| ApiError::status(503, "Picture storage is busy"))??;
            journal
                .execute(
                    "INSERT INTO share_object_deletions (object_key, queued_at)
                     SELECT unnest($1::text[]), now() + interval '2 minutes'",
                    &[&keys],
                )
                .await?;
            drop(journal);
            // The worker skips these locked rows. The grace period covers a late PUT after a timeout.
            let reserved =
                tx.execute("DELETE FROM share_object_deletions WHERE object_key = ANY($1)", &[&keys]).await?;
            if reserved != keys.len() as u64 {
                return Err(ApiError::status(503, "Picture storage reservation expired"));
            }
            tx.execute("DELETE FROM share_images WHERE share_id = $1", &[&id]).await?;
            let upload = async {
                for (image, key) in share.images.into_iter().zip(keys) {
                    let size = image.data.len() as i64;
                    objects.put(&key, image.data, image.content_type).await.map_err(|error| {
                        tracing::warn!(error = format!("{error:#}"), "storing a shared Easel's picture failed");
                        ApiError::status(502, "The pictures could not be stored; try again later")
                    })?;
                    tx.execute(
                        "INSERT INTO share_images (share_id, name, content_type, size, object_key) VALUES ($1, $2, $3, $4, $5)",
                        &[&id, &image.name, &image.content_type, &size, &key],
                    ).await?;
                }
                Ok::<_, ApiError>(())
            };
            tokio::time::timeout(Duration::from_secs(60), upload)
                .await
                .map_err(|_| ApiError::status(502, "Picture upload timed out"))??;
        } else {
            tx.execute("DELETE FROM share_images WHERE share_id = $1", &[&id]).await?;
        }
        tx.execute("INSERT INTO share_publishes (user_id) VALUES ($1)", &[&user_id]).await?;
        tx.commit().await?;
        self.remove_queued_objects_soon();
        Ok(self.summary(&row))
    }

    async fn insert(
        &self,
        tx: &deadpool_postgres::Transaction<'_>,
        user_id: Uuid,
        share: &Normalized,
    ) -> ApiResult<Row> {
        // A new identifier until one is free; a collision is unlikely.
        for _ in 0..8 {
            let id = random_id()?;
            let row = tx
                .query_opt(
                    "INSERT INTO shares (id, user_id, kind, source_id, title, excerpt, item_count, content)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
                     ON CONFLICT (id) DO NOTHING
                     RETURNING id, kind, source_id, title, excerpt, item_count, created_at, updated_at",
                    &[
                        &id,
                        &user_id,
                        &share.kind.name(),
                        &share.source_id,
                        &share.title,
                        &share.excerpt,
                        &share.item_count,
                        &share.content,
                    ],
                )
                .await?;
            if let Some(row) = row {
                return Ok(row);
            }
        }
        Err(ApiError::Internal(anyhow::anyhow!("no free share identifier")))
    }

    /// The account's links, the most recently shared first.
    pub async fn list(&self, user_id: Uuid, version: ShareVersion) -> ApiResult<Value> {
        let client = self.pool.get().await?;
        let rows = client
            .query(
                "SELECT id, kind, source_id, title, excerpt, item_count, created_at, updated_at
                 FROM shares WHERE user_id = $1 AND kind = ANY($2)
                 ORDER BY updated_at DESC, id",
                &[&user_id, &version.kinds()],
            )
            .await?;
        Ok(json!({"shares": rows.iter().map(|row| self.summary(row)).collect::<Vec<_>>()}))
    }

    /// Removes the link at once; its page then says so.
    pub async fn delete(&self, user_id: Uuid, id: &str) -> ApiResult<()> {
        if !is_share_id(id) {
            return Err(not_found());
        }
        let client = self.pool.get().await?;
        let deleted = client.execute("DELETE FROM shares WHERE id = $1 AND user_id = $2", &[&id, &user_id]).await?;
        if deleted == 0 {
            return Err(not_found());
        }
        self.remove_queued_objects_soon();
        Ok(())
    }

    pub async fn find(&self, id: &str) -> ApiResult<Option<Share>> {
        if !is_share_id(id) {
            return Ok(None);
        }
        let client = self.pool.get().await?;
        let row =
            client.query_opt("SELECT kind, content, created_at, updated_at FROM shares WHERE id = $1", &[&id]).await?;
        Ok(row.and_then(|row| {
            Some(Share {
                id: id.to_string(),
                kind: Kind::parse(row.get("kind"))?,
                content: row.get("content"),
                created_at: row.get("created_at"),
                updated_at: row.get("updated_at"),
            })
        }))
    }

    /// A shared Easel's picture: its type and its object's answer, to stream.
    pub async fn image(&self, id: &str, name: &str) -> ApiResult<Option<(String, reqwest::Response)>> {
        let Some(objects) = &self.objects else { return Ok(None) };
        if !is_share_id(id) || !is_image_name(name) {
            return Ok(None);
        }
        let client = self.pool.get().await?;
        let row = client
            .query_opt(
                "SELECT content_type, object_key, size FROM share_images WHERE share_id = $1 AND name = $2",
                &[&id, &name],
            )
            .await?;
        let Some(row) = row else { return Ok(None) };
        drop(client);
        let size: i64 = row.get("size");
        if !(1..=content::MAX_EASEL_IMAGE_BYTES as i64).contains(&size) {
            return Err(ApiError::status(502, "Invalid picture size"));
        }
        let key: String = row.get("object_key");
        let object = objects.get(&key, size as u64).await.map_err(|error| {
            tracing::warn!(error = format!("{error:#}"), "reading a shared Easel's picture failed");
            ApiError::status(502, "The picture could not be read")
        })?;
        Ok(object.map(|object| (row.get("content_type"), object)))
    }

    pub fn remove_queued_objects_soon(&self) {
        self.cleanup.notify_one();
    }

    /// One worker per server. Notifications coalesce, including while a cleanup is running.
    pub async fn remove_queued_objects_periodically(self: Arc<Self>) {
        let Some(objects) = &self.objects else { return };
        let mut interval = tokio::time::interval(Duration::from_secs(600));
        loop {
            tokio::select! {
                _ = interval.tick() => {},
                _ = self.cleanup.notified() => {},
            }
            if let Err(error) = remove_queued_objects(&self.pool, objects).await {
                tracing::warn!(error = format!("{error:#}"), "removing shared pictures will be retried");
            }
        }
    }

    /// The content anyone with the link can read, for importing.
    pub fn public_json(&self, share: &Share) -> Value {
        let mut object = Map::new();
        object.insert("id".to_string(), json!(share.id));
        object.insert("kind".to_string(), json!(share.kind.name()));
        object.insert("shareURL".to_string(), json!(self.page_url(share.kind, &share.id)));
        match (&share.content, share.kind) {
            // A Boost reads back as the sync protocol's, on for whoever adds it.
            (Value::Object(content), Kind::Boost) => {
                let mut boost = content.clone();
                boost.insert("isEnabled".to_string(), json!(true));
                if let Some(title) = content.get("title") {
                    object.insert("title".to_string(), title.clone());
                }
                object.insert("boost".to_string(), Value::Object(boost));
            }
            (Value::Object(content), _) => {
                for (key, value) in content {
                    object.insert(key.clone(), value.clone());
                }
            }
            _ => {}
        }
        object.insert("createdAt".to_string(), json!(js_iso(share.created_at)));
        object.insert("updatedAt".to_string(), json!(js_iso(share.updated_at)));
        Value::Object(object)
    }

    fn summary(&self, row: &Row) -> Value {
        let id: String = row.get("id");
        let kind = Kind::parse(row.get("kind")).unwrap_or(Kind::Space);
        json!({
            "id": id,
            "kind": kind.name(),
            "url": self.page_url(kind, &id),
            "sourceID": row.get::<_, String>("source_id"),
            "title": row.get::<_, String>("title"),
            "excerpt": row.get::<_, Option<String>>("excerpt"),
            "itemCount": row.get::<_, i32>("item_count"),
            "createdAt": js_iso(row.get("created_at")),
            "updatedAt": js_iso(row.get("updated_at")),
        })
    }
}

/// Claim one due object at a time, without holding a connection across the network call.
/// A failed delete or a worker crash postpones only this key. DELETE is idempotent.
async fn remove_queued_objects(pool: &Pool, objects: &storage::ObjectStore) -> anyhow::Result<()> {
    loop {
        let row = pool
            .get()
            .await?
            .query_opt(
                "UPDATE share_object_deletions SET queued_at = now() + interval '10 minutes'
                 WHERE object_key = (
                     SELECT object_key FROM share_object_deletions WHERE queued_at <= now()
                     ORDER BY queued_at, object_key LIMIT 1 FOR UPDATE SKIP LOCKED
                 ) RETURNING object_key",
                &[],
            )
            .await?;
        let Some(row) = row else { return Ok(()) };
        let key: String = row.get(0);
        if let Err(error) = objects.delete(&key).await {
            tracing::warn!(error = format!("{error:#}"), "removing a shared picture will be retried");
            continue;
        }
        pool.get().await?.execute("DELETE FROM share_object_deletions WHERE object_key = $1", &[&key]).await?;
    }
}

fn not_found() -> ApiError {
    ApiError::status(404, "Share not found")
}

pub fn is_share_id(id: &str) -> bool {
    id.len() == ID_LENGTH && id.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

/// Ten characters of 62, drawn without bias.
fn random_id() -> anyhow::Result<String> {
    let mut id = String::with_capacity(ID_LENGTH);
    while id.len() < ID_LENGTH {
        let mut bytes = [0u8; 16];
        getrandom::fill(&mut bytes).map_err(|error| anyhow::anyhow!("random source failed: {error}"))?;
        for byte in bytes {
            // 248 is the largest multiple of 62 a byte holds.
            if byte < 248 && id.len() < ID_LENGTH {
                id.push(ID_ALPHABET[usize::from(byte % 62)] as char);
            }
        }
    }
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_are_ten_alphanumerics() {
        let id = random_id().unwrap();
        assert!(is_share_id(&id), "{id}");
        assert_ne!(random_id().unwrap(), id);
        assert!(!is_share_id("short"));
        assert!(!is_share_id("abcdefghi-"));
        assert!(!is_share_id("abcdefghijk"));
    }
}
