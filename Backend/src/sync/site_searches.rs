//! Exchange only changed shortcuts. Never send search terms or the built-in catalog.
use super::{ApiError, ApiResult, HashSet, SyncService, Uuid, Value, assert_device_belongs_to_user};
use url::Url;

fn invalid() -> ApiError {
    ApiError::BadRequest("Invalid site search".to_owned())
}

fn id(value: &Value) -> ApiResult<Uuid> {
    Uuid::parse_str(value.as_str().ok_or_else(invalid)?).map_err(|_| invalid())
}

fn validate(site: &Value) -> ApiResult<Uuid> {
    let keyword = site["keyword"].as_str().ok_or_else(invalid)?;
    let template = site["urlTemplate"].as_str().ok_or_else(invalid)?;
    let url = Url::parse(template).map_err(|_| invalid())?;
    if site["name"].as_str().is_none_or(|name| name.len() > 1024)
        || keyword.is_empty()
        || keyword.len() > 512
        || keyword.contains(char::is_whitespace)
        || !matches!(url.scheme(), "http" | "https")
        || !url.has_host()
        || !url.username().is_empty()
        || url.password().is_some()
        || template.len() > 8192
        || !template.contains("%s")
        || !site["colorHex"].is_null()
            && !site["colorHex"].as_str().is_some_and(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        || site.as_object().is_none_or(|obj| {
            obj.keys().any(|key| !matches!(key.as_str(), "id" | "name" | "keyword" | "urlTemplate" | "colorHex"))
        })
    {
        return Err(invalid());
    }
    id(&site["id"])
}

impl SyncService {
    pub async fn site_searches(&self, user_id: Uuid, body: &Value) -> ApiResult<Value> {
        let device = id(&body["deviceID"])?;
        let sites = body["upsert"].as_array().ok_or_else(invalid)?;
        let removed = body["removed"].as_array().ok_or_else(invalid)?;
        if sites.len() + removed.len() > 2048 {
            return Err(invalid());
        }
        let mut seen = HashSet::new();
        let mut changes = Vec::new();
        for site in sites {
            changes.push((validate(site)?, Some(site)));
        }
        for item in removed {
            changes.push((id(item)?, None));
        }
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        assert_device_belongs_to_user(&tx, user_id, device).await?;
        tx.execute("SELECT id FROM app_users WHERE id = $1 FOR UPDATE", &[&user_id]).await?;
        for (site_id, site) in changes {
            if !seen.insert(site_id) {
                return Err(invalid());
            }
            tx.execute(
                "INSERT INTO site_searches (user_id, id, site) VALUES ($1,$2,$3)
                ON CONFLICT (user_id,id) DO UPDATE SET site = EXCLUDED.site WHERE site_searches.site IS NOT NULL",
                &[&user_id, &site_id, &site],
            )
            .await?;
        }
        let rows = tx
            .query("SELECT site FROM site_searches WHERE user_id = $1 AND site IS NOT NULL ORDER BY id", &[&user_id])
            .await?;
        if rows.len() > 2048 {
            return Err(invalid());
        }
        tx.commit().await?;
        Ok(Value::Array(rows.iter().map(|row| row.get(0)).collect()))
    }
}

#[test]
fn validates_custom_shortcut_addresses() {
    let mut site = serde_json::json!({"id":Uuid::new_v4().to_string(),"keyword":"docs","name":"Docs","urlTemplate":"https://example.org/?q=%s"});
    assert!(validate(&site).is_ok());
    for template in ["javascript:alert('%s')", "https://example.org/", "https://u:p@example.org/?q=%s"] {
        site["urlTemplate"] = Value::from(template);
        assert!(validate(&site).is_err());
    }
}
