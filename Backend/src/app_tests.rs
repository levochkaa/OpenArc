//! HTTP behavior that needs no database: routes, validation before auth,
//! request bodies, OpenAPI, releases and Apple identity verification.

use crate::app::{AppState, router};
use crate::auth::AuthService;
use crate::config::Config;
use crate::shares::ShareService;
use crate::signin::SignInService;
use crate::sync::SyncService;
use crate::updates::UpdatesService;
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use axum::routing::get;
use flate2::Compression;
use flate2::write::GzEncoder;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::Write;
use std::sync::{Arc, Mutex};
use tokio::net::TcpListener;
use tower::ServiceExt;

const DEVICE: &str = "00000000-0000-4000-8000-000000000001";
const MUTATION: &str = "00000000-0000-4000-8000-000000000002";

fn config(extra: &[(&str, &str)]) -> Config {
    let mut environment = HashMap::from([
        // Never connected: these tests stop before storage.
        ("DATABASE_URL".to_string(), "postgres://test:test@127.0.0.1:1/openarc_test".to_string()),
        ("APPLE_CLIENT_ID".to_string(), "com.openarc.tests".to_string()),
        ("JWT_SECRET".to_string(), "test-secret-with-at-least-thirty-two-bytes".to_string()),
        ("JWT_ISSUER".to_string(), "openarc-sync-test".to_string()),
        ("JWT_AUDIENCE".to_string(), "openarc-test-clients".to_string()),
        ("OPENARC_PUBLIC_BASE_URL".to_string(), "https://updates.openarc.test".to_string()),
        ("GITHUB_RELEASE_REPOSITORY".to_string(), "openarc/app".to_string()),
    ]);
    for (key, value) in extra {
        environment.insert((*key).to_string(), (*value).to_string());
    }
    Config::parse(&environment).unwrap()
}

fn app_with_github(github_api: &str) -> Router {
    app_with(github_api, &[])
}

fn app_with(github_api: &str, extra: &[(&str, &str)]) -> Router {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let config = Arc::new(config(extra));
    let http = reqwest::Client::new();
    let auth = AuthService::new(&config, http.clone());
    let pool = crate::db::pool(&config.database_url).unwrap();
    let apple = crate::account::AppleTokens::new(&config, http.clone());
    let account = crate::account::AccountService::new(pool.clone(), apple.clone());
    router(AppState {
        identities: crate::identities::IdentityService::new(
            pool.clone(),
            auth.clone(),
            apple.clone(),
            account.clone(),
            true,
        ),
        account,
        sync: Arc::new(SyncService::new(pool.clone(), auth.clone(), apple)),
        sign_in: SignInService::new(pool.clone(), auth.clone(), config.clone(), http.clone()).unwrap(),
        shares: Arc::new(ShareService::new(pool.clone(), &config.share_base_url, None)),
        usage: crate::usage::UsageService::new(pool),
        updates: UpdatesService::new(config.clone(), http, github_api, &format!("{github_api}/lookup")),
        auth,
        config,
    })
}

fn app() -> Router {
    app_with_github("http://127.0.0.1:1")
}

async fn send(app: Router, request: Request<Body>) -> (StatusCode, axum::http::HeaderMap, String) {
    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, headers, String::from_utf8_lossy(&body).to_string())
}

fn post(path: &str, body: Vec<u8>, gzip: bool, authorization: Option<&str>) -> Request<Body> {
    let mut builder = Request::post(path).header("content-type", "application/json");
    if let Some(authorization) = authorization {
        builder = builder.header("authorization", authorization);
    }
    let body = if gzip {
        builder = builder.header("content-encoding", "gzip");
        let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
        encoder.write_all(&body).unwrap();
        encoder.finish().unwrap()
    } else {
        body
    };
    builder.body(Body::from(body)).unwrap()
}

fn json_bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

#[tokio::test]
async fn reports_health() {
    let (status, headers, body) = send(app(), Request::get("/health").body(Body::empty()).unwrap()).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["content-type"], "application/json; charset=utf-8");
    assert_eq!(body, r#"{"ok":true}"#);
    // Express also matched a trailing slash.
    let (status, _, _) = send(app(), Request::get("/health/").body(Body::empty()).unwrap()).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn serves_openapi_yaml_json_and_docs() {
    let (status, headers, body) = send(app(), Request::get("/openapi.json").body(Body::empty()).unwrap()).await;
    assert_eq!(status, StatusCode::OK);
    assert!(headers["content-type"].to_str().unwrap().contains("application/json"));
    let document: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(document["info"]["title"], "OpenArc Sync API");
    assert!(document["paths"]["/health"].is_object());
    let parameters = document["paths"]["/v1/shares"]["get"]["parameters"].as_array().unwrap();
    let splits = parameters.iter().find(|p| p["name"] == "includeSplits").unwrap();
    assert_eq!(splits["in"], "query");
    assert_eq!(splits["required"], false);
    assert_eq!(splits["schema"], json!({"type":"boolean","default":false}));
    assert_eq!(document["paths"]["/v1/sync/push"]["post"]["security"], json!([{"bearerAuth": []}]));

    let (status, headers, body) = send(app(), Request::get("/openapi.yaml").body(Body::empty()).unwrap()).await;
    assert_eq!(status, StatusCode::OK);
    assert!(headers["content-type"].to_str().unwrap().contains("application/yaml"));
    assert!(body.contains("openapi: 3.0.3") && body.contains("/v1/sync/push:"));

    let (status, headers, body) = send(app(), Request::get("/docs").body(Body::empty()).unwrap()).await;
    assert_eq!(status, StatusCode::OK);
    assert!(headers["content-type"].to_str().unwrap().contains("text/html"));
    assert!(body.contains("/openapi.json"));
}

#[tokio::test]
async fn unknown_routes_and_methods_answer_like_express() {
    let (status, _, body) = send(app(), Request::get("/v1/sync/push").body(Body::empty()).unwrap()).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(
        serde_json::from_str::<Value>(&body).unwrap(),
        json!({"message": "Cannot GET /v1/sync/push", "error": "Not Found", "statusCode": 404})
    );
}

#[tokio::test]
async fn requires_auth_before_sync_push_reaches_storage() {
    let request = post("/v1/sync/push", json_bytes(&json!({"deviceID": DEVICE, "changes": []})), false, None);
    let (status, _, body) = send(app(), request).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body, r#"{"error":"unauthorized"}"#);
}

#[tokio::test]
async fn account_deletion_needs_a_valid_token_and_the_delete_method() {
    for authorization in [None, Some("Bearer invalid-token"), Some("bearer x")] {
        let mut builder = Request::delete("/v1/account");
        if let Some(authorization) = authorization {
            builder = builder.header("authorization", authorization);
        }
        let (status, _, body) = send(app(), builder.body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{authorization:?}");
        assert_eq!(body, r#"{"error":"unauthorized"}"#);
    }
    let (status, _, _) = send(app(), Request::get("/v1/account").body(Body::empty()).unwrap()).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, _) = send(app(), Request::delete("/V1/Account/").body(Body::empty()).unwrap()).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "routes ignore case and a trailing slash");
}

#[tokio::test]
async fn validates_sync_pull_request_bodies_before_auth() {
    let body = json_bytes(&json!({"deviceID": "not-a-uuid", "cursor": -1, "limit": 1001}));
    let (status, _, body) = send(app(), post("/v1/sync/pull", body, false, Some("Bearer invalid-token"))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let message = serde_json::from_str::<Value>(&body).unwrap()["message"].as_str().unwrap().to_string();
    assert!(message.contains("deviceID") || message.contains("cursor") || message.contains("limit"), "{message}");
}

#[tokio::test]
async fn non_json_and_malformed_bodies_are_rejected() {
    let request = Request::post("/v1/sync/pull").header("content-type", "text/plain").body(Body::from("{}")).unwrap();
    assert_eq!(send(app(), request).await.0, StatusCode::BAD_REQUEST);
    let (status, _, body) = send(app(), post("/v1/sync/pull", b"{\"deviceID\":".to_vec(), false, None)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(serde_json::from_str::<Value>(&body).unwrap()["statusCode"], 400);
    let request = Request::post("/v1/sync/pull")
        .header("content-type", "application/json")
        .header("content-encoding", "zstd")
        .body(Body::from("{}"))
        .unwrap();
    assert_eq!(send(app(), request).await.0, StatusCode::UNSUPPORTED_MEDIA_TYPE);
}

#[tokio::test]
async fn decompresses_gzipped_json_request_bodies_before_auth_handling() {
    let body = json_bytes(&json!({"deviceID": DEVICE, "changes": []}));
    let (status, _, body) = send(app(), post("/v1/sync/push", body, true, None)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body, r#"{"error":"unauthorized"}"#);
}

#[tokio::test]
async fn parses_a_declared_1000_operation_batch_beyond_100_kib_before_auth() {
    let operations: Vec<Value> = (0..1000)
        .map(|index| {
            json!({"kind": "patch", "entityType": "tab", "entityID": format!("tab-{index}"),
                "fields": {"userTitleOverride": "large legitimate batch ".repeat(10)}})
        })
        .collect();
    let body = json_bytes(
        &json!({"protocolVersion": 3, "mutationID": MUTATION, "deviceID": DEVICE, "operations": operations}),
    );
    assert!(body.len() > 100 * 1024);
    for gzip in [false, true] {
        let (status, _, response) = send(app(), post("/v1/sync/push", body.clone(), gzip, None)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{response}");
    }
}

#[tokio::test]
async fn bounds_inflated_json_at_8_mib_for_plain_and_gzip_requests() {
    let body = json_bytes(&json!({"protocolVersion": 3, "mutationID": MUTATION, "deviceID": DEVICE,
        "operations": [{"kind": "patch", "entityType": "tab", "entityID": "tab",
            "fields": {"userTitleOverride": "x".repeat(9 * 1024 * 1024)}}]}));
    for gzip in [false, true] {
        let (status, _, response) = send(app(), post("/v1/sync/push", body.clone(), gzip, None)).await;
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "{response}");
    }
}

#[tokio::test]
async fn compresses_large_json_responses_only_when_asked() {
    let request = Request::get("/openapi.json").header("accept-encoding", "gzip").body(Body::empty()).unwrap();
    let (status, headers, _) = send(app(), request).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["content-encoding"], "gzip");
    let (_, headers, _) =
        send(app(), Request::get("/health").header("accept-encoding", "gzip").body(Body::empty()).unwrap()).await;
    assert!(headers.get("content-encoding").is_none(), "small bodies stay uncompressed");
}

/// A local GitHub that records every request.
async fn fake_github() -> (String, Arc<Mutex<Vec<(String, String)>>>) {
    let calls: Arc<Mutex<Vec<(String, String)>>> = Arc::default();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let recorded = calls.clone();
    let download_url = format!("{base}/download/12345");
    let app = Router::new().fallback(get(move |request: Request<Body>| {
        let recorded = recorded.clone();
        let download_url = download_url.clone();
        async move {
            let accept =
                request.headers().get("accept").and_then(|value| value.to_str().ok()).unwrap_or_default().to_string();
            recorded.lock().unwrap().push((request.uri().path().to_string(), accept));
            if request.uri().path() == "/repos/openarc/app/releases" {
                // Only a pre-release so far.
                axum::Json(json!([{"id": 1, "tag_name": "v0.1.0-1", "html_url": "https://github.com/openarc/app",
                    "draft": false, "prerelease": true, "created_at": "2026-11-07T00:00:00Z",
                    "assets": [{"id": 12345, "name": "OpenArc-1.0.0.dmg", "url": download_url,
                        "content_type": "application/x-apple-diskimage", "size": 42}]}]))
                .into_response()
            } else if request.uri().path() == "/download/12345" {
                (StatusCode::FOUND, [("location", "https://objects.github.test/12345?signature=x")]).into_response()
            } else {
                StatusCode::IM_A_TEAPOT.into_response()
            }
        }
    }));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (base, calls)
}

use axum::response::IntoResponse;

#[tokio::test]
async fn rejects_mismatched_release_asset_filenames_before_fetching_the_asset_body() {
    let (github, calls) = fake_github().await;
    let request = Request::get("/v1/releases/assets/12345/Misleading.dmg").body(Body::empty()).unwrap();
    let (status, _, _) = send(app_with_github(&github), request).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let calls = calls.lock().unwrap().clone();
    assert!(calls.iter().any(|(path, _)| path == "/repos/openarc/app/releases"));
    assert!(!calls.iter().any(|(path, _)| path == "/download/12345"));
    assert!(!calls.iter().any(|(_, accept)| accept == "application/octet-stream"));
    let (status, _, _) =
        send(app_with_github(&github), Request::get("/v1/releases/assets/12x/a.dmg").body(Body::empty()).unwrap())
            .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn release_assets_redirect_to_the_signed_github_url() {
    let (github, calls) = fake_github().await;
    for path in ["/v1/releases/assets/12345/OpenArc-1.0.0.dmg", "/downloads/OpenArc-1.0.0.dmg"] {
        let (status, headers, _) =
            send(app_with_github(&github), Request::get(path).body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::FOUND, "{path}");
        assert_eq!(headers["location"], "https://objects.github.test/12345?signature=x");
        assert_eq!(headers["cache-control"], "no-store");
    }
    // Ids outside the published releases cost no GitHub request of their own.
    let before = calls.lock().unwrap().len();
    let request = Request::get("/v1/releases/assets/999/OpenArc-1.0.0.dmg").body(Body::empty()).unwrap();
    let (status, _, _) = send(app_with_github(&github), request).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let calls = calls.lock().unwrap().clone();
    assert_eq!(
        calls[before..].iter().map(|(path, _)| path.as_str()).collect::<Vec<_>>(),
        ["/repos/openarc/app/releases"]
    );
}

#[tokio::test]
async fn one_app_reads_the_release_list_once_a_minute() {
    let (github, calls) = fake_github().await;
    let app = app_with_github(&github);
    for path in ["/appcast.xml", "/v1/releases?channel=beta", "/v1/releases", "/downloads/OpenArc-1.0.0.dmg"] {
        let (status, _, _) = send(app.clone(), Request::get(path).body(Body::empty()).unwrap()).await;
        assert!(status.is_success() || status.is_redirection(), "{path}: {status}");
    }
    let calls = calls.lock().unwrap().clone();
    assert_eq!(calls.iter().filter(|(path, _)| path == "/repos/openarc/app/releases").count(), 1, "{calls:?}");
}

#[tokio::test]
async fn sign_in_codes_are_limited_per_client() {
    let request = |address: &str| {
        Request::post("/v1/auth/email/start")
            .header("x-forwarded-for", address)
            .header("content-type", "application/json")
            .body(Body::from("{}"))
            .unwrap()
    };
    let app = app();
    for _ in 0..5 {
        let (status, _, _) = send(app.clone(), request("203.0.113.9")).await;
        assert_ne!(status, StatusCode::TOO_MANY_REQUESTS);
    }
    let (status, headers, body) = send(app.clone(), request("203.0.113.9")).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");
    assert!(headers["retry-after"].to_str().unwrap().parse::<u64>().unwrap() > 0);
    let (status, _, _) = send(app, request("203.0.113.10")).await;
    assert_ne!(status, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn a_channel_without_releases_serves_an_empty_appcast() {
    let (github, _) = fake_github().await;
    let (status, headers, body) =
        send(app_with_github(&github), Request::get("/appcast.xml").body(Body::empty()).unwrap()).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["content-type"], "application/xml; charset=utf-8");
    assert!(body.contains("<channel>") && !body.contains("<item>"), "{body}");
}

#[tokio::test]
async fn release_channels_and_limits_are_validated() {
    let (github, _) = fake_github().await;
    for path in
        ["/v1/releases?channel=nightly", "/v1/releases?limit=0", "/v1/releases?limit=101", "/appcast.xml?channel=x"]
    {
        let (status, _, body) = send(app_with_github(&github), Request::get(path).body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{path}: {body}");
    }
}

/// A local GitHub with these releases; `{base}` in an asset URL becomes its
/// address, and `/assets/<release id>/<name>` answers with that path, so a
/// test sees which release's asset the server served.
async fn fake_github_with_releases(releases: Value) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let releases: Value = serde_json::from_str(&releases.to_string().replace("{base}", &base)).unwrap();
    let app = Router::new().fallback(get(move |request: Request<Body>| {
        let releases = releases.clone();
        async move {
            let path = request.uri().path().to_string();
            if path == "/repos/openarc/app/releases" {
                axum::Json(releases).into_response()
            } else if let Some(name) = path.strip_prefix("/assets/") {
                name.to_string().into_response()
            } else {
                StatusCode::IM_A_TEAPOT.into_response()
            }
        }
    }));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    base
}

fn release_json(id: i64, prerelease: bool, published_at: &str, assets: &[&str]) -> Value {
    let assets: Vec<Value> = assets
        .iter()
        .enumerate()
        .map(|(index, name)| {
            json!({"id": id * 100 + index as i64, "name": name,
                "url": format!("{{base}}/assets/{id}/{name}"), "content_type": "application/octet-stream", "size": 1})
        })
        .collect();
    json!({"id": id, "tag_name": format!("v{id}"), "html_url": "https://github.com/openarc/app", "draft": false,
        "prerelease": prerelease, "created_at": published_at, "published_at": published_at, "assets": assets})
}

#[tokio::test]
async fn editions_read_the_newest_release_in_their_channel_with_their_appcast() {
    let github = fake_github_with_releases(json!([
        release_json(1, false, "2026-11-01T00:00:00Z", &["appcast.xml", "appcast-webkit.xml", "appcast-full.xml"]),
        release_json(2, false, "2026-11-02T00:00:00Z", &["appcast.xml", "appcast-full.xml", "appcast-chrome.xml"]),
        release_json(3, true, "2026-11-03T00:00:00Z", &["appcast.xml", "appcast-webkit.xml", "appcast-chrome.xml"]),
        // A Windows-only release has no Mac appcast; every feed passes it over.
        release_json(4, true, "2026-11-04T00:00:00Z", &["desktop-windows.json"]),
    ]))
    .await;
    let cases = [
        // The main appcast, which apps from before the Chrome engine replaced CEF read: the cef edition's in a
        // release with it, the default edition's without deltas in a later one.
        ("/appcast.xml", "2/appcast.xml"),
        ("/appcast.xml?edition=cef", "2/appcast.xml"),
        ("/appcast.xml?channel=beta", "3/appcast.xml"),
        ("/appcast.xml?channel=beta&edition=cef", "3/appcast.xml"),
        // The default edition names itself, like every other, and gets its appcast with deltas.
        ("/appcast.xml?edition=chrome", "2/appcast-chrome.xml"),
        ("/appcast.xml?channel=beta&edition=chrome", "3/appcast-chrome.xml"),
        ("/appcast.xml?edition=full", "2/appcast-full.xml"),
        // The newest stable release has no WebKit edition; the beta's appcast is not for stable users.
        ("/appcast.xml?edition=webkit", "1/appcast-webkit.xml"),
        ("/appcast.xml?channel=stable&edition=webkit", "1/appcast-webkit.xml"),
        // Beta follows the newest release of either kind that carries the edition.
        ("/appcast.xml?channel=beta&edition=webkit", "3/appcast-webkit.xml"),
        ("/appcast-beta.xml?edition=webkit", "3/appcast-webkit.xml"),
        ("/appcast.xml?channel=beta&edition=full", "2/appcast-full.xml"),
    ];
    for (path, expected) in cases {
        let (status, headers, body) =
            send(app_with(&github, &[]), Request::get(path).body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        assert_eq!(headers["content-type"], "application/xml; charset=utf-8");
        assert_eq!(body, expected, "{path}");
    }
}

#[tokio::test]
async fn windows_and_linux_read_the_newest_feed_of_their_platform_in_their_channel() {
    let github = fake_github_with_releases(json!([
        release_json(1, false, "2026-12-01T00:00:00Z", &["appcast.xml", "desktop-windows.json", "desktop-linux.json"]),
        release_json(2, false, "2026-12-02T00:00:00Z", &["appcast.xml", "desktop-linux.json"]),
        release_json(3, true, "2026-12-03T00:00:00Z", &["appcast.xml", "desktop-windows.json"]),
    ]))
    .await;
    let cases = [
        ("/v1/desktop/windows/stable.json", "1/desktop-windows.json"),
        ("/v1/desktop/windows/beta.json", "3/desktop-windows.json"),
        ("/v1/desktop/linux/stable.json", "2/desktop-linux.json"),
        // Beta follows the newest release of either kind that has the platform's feed.
        ("/v1/desktop/linux/beta.json", "2/desktop-linux.json"),
        ("/V1/Desktop/windows/stable.json/", "1/desktop-windows.json"),
    ];
    for (path, expected) in cases {
        let (status, headers, body) =
            send(app_with(&github, &[]), Request::get(path).body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        assert_eq!(headers["content-type"], "application/json; charset=utf-8");
        assert_eq!(body, expected, "{path}");
    }
    for (path, expected) in [
        ("/v1/desktop/macos/stable.json", StatusCode::BAD_REQUEST),
        ("/v1/desktop/windows/nightly.json", StatusCode::BAD_REQUEST),
        ("/v1/desktop/windows/stable.xml", StatusCode::NOT_FOUND),
    ] {
        let (status, _, body) = send(app_with(&github, &[]), Request::get(path).body(Body::empty()).unwrap()).await;
        assert_eq!(status, expected, "{path}: {body}");
    }
    let none =
        fake_github_with_releases(json!([release_json(1, false, "2026-12-01T00:00:00Z", &["appcast.xml"])])).await;
    let (status, _, body) =
        send(app_with(&none, &[]), Request::get("/v1/desktop/windows/beta.json").body(Body::empty()).unwrap()).await;
    assert_eq!((status, body.as_str()), (StatusCode::OK, "null"));
}

#[tokio::test]
async fn the_appimage_update_information_leads_to_the_newest_zsync_of_its_channel() {
    let stable = "OpenArc-Linux-0.5.10-26-x86_64.AppImage.zsync";
    let beta = "OpenArc-Linux-Full-0.5.11-27-x86_64.AppImage.zsync";
    let chrome = "OpenArc-Linux-Chrome-0.5.11-27-x86_64.AppImage.zsync";
    let github = fake_github_with_releases(json!([
        release_json(1, false, "2026-12-01T00:00:00Z", &["appcast.xml", stable, "desktop-linux.json"]),
        release_json(2, true, "2026-12-02T00:00:00Z", &["appcast.xml", chrome, beta, "desktop-linux.json"]),
        release_json(3, true, "2026-12-03T00:00:00Z", &["appcast.xml", "desktop-windows.json"]),
    ]))
    .await;
    for (path, expected) in [
        ("/v1/desktop/linux/stable/OpenArc-x86_64.AppImage.zsync", stable),
        ("/v1/desktop/linux/beta/OpenArc-x86_64.AppImage.zsync", beta),
        ("/v1/desktop/linux/beta/OpenArc-Full-x86_64.AppImage.zsync", beta),
        ("/v1/desktop/linux/beta/OpenArc-Chrome-x86_64.AppImage.zsync", chrome),
    ] {
        let (status, headers, body) =
            send(app_with(&github, &[]), Request::get(path).body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::FOUND, "{path}: {body}");
        assert_eq!(headers["location"], format!("/downloads/{expected}"), "{path}");
    }
    for (path, expected) in [
        ("/v1/desktop/windows/stable/OpenArc-x86_64.AppImage.zsync", StatusCode::NOT_FOUND),
        ("/v1/desktop/linux/stable/OpenArc-aarch64.AppImage.zsync", StatusCode::NOT_FOUND),
        ("/v1/desktop/linux/stable/OpenArc-Chrome-x86_64.AppImage.zsync", StatusCode::NOT_FOUND),
        ("/v1/desktop/linux/nightly/OpenArc-x86_64.AppImage.zsync", StatusCode::BAD_REQUEST),
        ("/v1/desktop/macos/stable/OpenArc-x86_64.AppImage.zsync", StatusCode::BAD_REQUEST),
    ] {
        let (status, _, body) = send(app_with(&github, &[]), Request::get(path).body(Body::empty()).unwrap()).await;
        assert_eq!(status, expected, "{path}: {body}");
    }
    let none =
        fake_github_with_releases(json!([release_json(1, false, "2026-12-01T00:00:00Z", &["appcast.xml"])])).await;
    let (status, _, _) = send(
        app_with(&none, &[]),
        Request::get("/v1/desktop/linux/stable/OpenArc-x86_64.AppImage.zsync").body(Body::empty()).unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn an_app_moving_to_another_edition_gets_its_appcast_without_deltas() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let appcast = concat!(
        "<item><enclosure url=\"OpenArc-WebKit-1-2-arm64.zip\"/><sparkle:deltas><enclosure url=\"d\"/></sparkle:deltas></item>",
        "<item><enclosure url=\"OpenArc-WebKit-1-2-x64.zip\"/></item>",
    );
    let releases = json!([release_json(1, false, "2026-11-01T00:00:00Z", &["appcast.xml", "appcast-webkit.xml"])]);
    let releases: Value = serde_json::from_str(&releases.to_string().replace("{base}", &base)).unwrap();
    let app = Router::new().fallback(get(move |request: Request<Body>| {
        let releases = releases.clone();
        async move {
            if request.uri().path() == "/repos/openarc/app/releases" {
                axum::Json(releases).into_response()
            } else {
                appcast.into_response()
            }
        }
    }));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let cases = [
        ("/appcast.xml?edition=webkit", true),
        ("/appcast.xml?edition=webkit&from=webkit", true),
        ("/appcast.xml?edition=webkit&from=cef", false),
        ("/appcast.xml?from=full", false),
        ("/appcast.xml?from=cef", true),
        // An app from before the Chrome engine replaced CEF that picked the chrome edition.
        ("/appcast.xml?edition=webkit&from=chrome", false),
        ("/appcast-beta.xml?edition=webkit&from=full", false),
    ];
    for (path, keeps_deltas) in cases {
        let (status, _, body) = send(app_with(&base, &[]), Request::get(path).body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        assert_eq!(body.contains("<sparkle:deltas>"), keeps_deltas, "{path}: {body}");
        // Without another edition Sparkle takes the first build the Mac runs, and with one the last.
        let place = |name: &str| body.find(name).unwrap();
        assert_eq!(place("-arm64.zip") < place("-x64.zip"), keeps_deltas, "{path}: {body}");
    }
    let (status, _, _) =
        send(app_with(&base, &[]), Request::get("/appcast.xml?from=chromium").body(Body::empty()).unwrap()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn an_edition_without_a_release_serves_an_empty_appcast_and_unknown_ones_fail() {
    let github = fake_github_with_releases(json!([
        release_json(1, false, "2026-11-01T00:00:00Z", &["appcast.xml"]),
        release_json(2, true, "2026-11-02T00:00:00Z", &["appcast.xml", "appcast-ladybird.xml"]),
    ]))
    .await;
    for path in ["/appcast.xml?edition=ladybird", "/appcast.xml?channel=beta&edition=chrome"] {
        let (status, _, body) = send(app_with(&github, &[]), Request::get(path).body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        assert!(body.contains("<channel>") && !body.contains("<item>"), "{path}: {body}");
    }
    for path in [
        "/appcast.xml?edition=nightly",
        "/appcast.xml?edition=WebKit",
        "/appcast.xml?edition=chromium",
        "/appcast.xml?edition=cef&edition=full",
    ] {
        let (status, _, body) = send(app_with(&github, &[]), Request::get(path).body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{path}: {body}");
        assert!(body.contains("Release edition must be"), "{path}: {body}");
    }
}

#[tokio::test]
async fn the_release_index_names_the_edition_of_each_download() {
    let github = fake_github_with_releases(json!([release_json(
        1,
        false,
        "2026-11-01T00:00:00Z",
        &[
            "OpenArc-CEF-0.5.8-21.dmg",
            "OpenArc-Full-0.5.8-21.dmg",
            "OpenArc-Chrome-0.5.8-21.dmg",
            "OpenArc-WebKit-0.5.8-21.dmg",
            "OpenArc-Ladybird-0.5.8-21.zip",
            "OpenArc-0.5.7-20.dmg",
            "Extra.txt",
            "appcast-webkit.xml",
            "OpenArc-WebKit-21-20.delta"
        ],
    )]))
    .await;
    let (status, _, body) =
        send(app_with(&github, &[]), Request::get("/v1/releases").body(Body::empty()).unwrap()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let index: Value = serde_json::from_str(&body).unwrap();
    let editions: Vec<(String, Value)> = index["releases"][0]["assets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|asset| (asset["name"].as_str().unwrap().to_string(), asset["edition"].clone()))
        .collect();
    assert_eq!(
        editions,
        vec![
            ("OpenArc-CEF-0.5.8-21.dmg".to_string(), json!("cef")),
            ("OpenArc-Full-0.5.8-21.dmg".to_string(), json!("full")),
            ("OpenArc-Chrome-0.5.8-21.dmg".to_string(), json!("chrome")),
            ("OpenArc-WebKit-0.5.8-21.dmg".to_string(), json!("webkit")),
            ("OpenArc-Ladybird-0.5.8-21.zip".to_string(), json!("ladybird")),
            ("OpenArc-0.5.7-20.dmg".to_string(), json!("full")),
            ("Extra.txt".to_string(), Value::Null),
        ]
    );
}

#[tokio::test]
async fn routes_ignore_case_and_404s_name_the_original_url() {
    for path in ["/HEALTH", "/Health/", "/health"] {
        assert_eq!(send(app(), Request::get(path).body(Body::empty()).unwrap()).await.0, StatusCode::OK, "{path}");
    }
    let (status, _, body) = send(app(), Request::get("/nope/?x=1").body(Body::empty()).unwrap()).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(serde_json::from_str::<Value>(&body).unwrap()["message"], "Cannot GET /nope/?x=1");
}

#[tokio::test]
async fn responses_carry_weak_etags_and_fresh_requests_get_304() {
    let (status, headers, _) = send(app(), Request::get("/health").body(Body::empty()).unwrap()).await;
    assert_eq!(status, StatusCode::OK);
    let tag = headers["etag"].to_str().unwrap().to_string();
    // Express (computed with Node): W/"<length in hex>-<27 characters of base64 SHA-1>".
    assert_eq!(tag, "W/\"b-Ai2R8hgEarLmHKwesT1qcY913ys\"");
    let request = Request::get("/health").header("if-none-match", tag.clone()).body(Body::empty()).unwrap();
    let (status, headers, body) = send(app(), request).await;
    assert_eq!(status, StatusCode::NOT_MODIFIED);
    assert!(body.is_empty() && headers.get("content-type").is_none());
    let request = Request::get("/health")
        .header("if-none-match", tag)
        .header("cache-control", "no-cache")
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(app(), request).await.0, StatusCode::OK);
}

#[tokio::test]
async fn bodies_follow_expresss_parsers() {
    let with = |content_type: &str, encoding: Option<&str>, body: &[u8]| {
        let mut builder = Request::post("/v1/devices").header("content-type", content_type);
        if let Some(encoding) = encoding {
            builder = builder.header("content-encoding", encoding);
        }
        builder.body(Body::from(body.to_vec())).unwrap()
    };
    // A valid form passes validation and stops at authentication.
    let (status, _, _) = send(app(), with("application/x-www-form-urlencoded", None, b"name=Mac&platform=macOS")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _, _) = send(app(), with("application/x-www-form-urlencoded", None, b"name=Mac")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    // A byte order mark is skipped.
    let (status, _, _) =
        send(app(), with("application/json", None, b"\xEF\xBB\xBF{\"name\":\"Mac\",\"platform\":\"macOS\"}")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    // Syntax errors, including a body of spaces, are Bad Requests.
    for body in [&b"  "[..], b"{\"name\":", b"\"text\""] {
        let (status, _, response) = send(app(), with("application/json", None, body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(serde_json::from_str::<Value>(&response).unwrap()["error"], "Bad Request");
    }
    for (content_type, encoding) in [("application/json", Some("x-gzip")), ("application/json; charset=latin1", None)] {
        let (status, _, _) = send(app(), with(content_type, encoding, b"{}")).await;
        assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE, "{content_type} {encoding:?}");
    }
}

#[tokio::test]
async fn cors_answers_every_options_request_for_the_configured_origin() {
    let cors = || app_with("http://127.0.0.1:1", &[("CORS_ORIGIN", "https://app.openarc.test")]);
    let request = Request::options("/v1/sync/pull").body(Body::empty()).unwrap();
    let (status, headers, _) = send(cors(), request).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(headers["access-control-allow-origin"], "https://app.openarc.test");
    assert_eq!(headers["access-control-allow-methods"], "GET,HEAD,PUT,PATCH,POST,DELETE");
    let (_, headers, _) = send(cors(), Request::get("/health").body(Body::empty()).unwrap()).await;
    assert_eq!(headers["access-control-allow-origin"], "https://app.openarc.test");
    let (status, headers, _) = send(app(), Request::get("/health").body(Body::empty()).unwrap()).await;
    assert_eq!(status, StatusCode::OK);
    assert!(headers.get("access-control-allow-origin").is_none());
}

#[tokio::test]
async fn repeated_query_parameters_are_rejected_with_json() {
    let (github, _) = fake_github().await;
    for path in ["/appcast.xml?channel=stable&channel=beta", "/v1/releases?limit=5&limit=6"] {
        let (status, headers, body) =
            send(app_with_github(&github), Request::get(path).body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{path}");
        assert!(headers["content-type"].to_str().unwrap().contains("application/json"));
        assert_eq!(serde_json::from_str::<Value>(&body).unwrap()["statusCode"], 400);
    }
}

// MARK: Apple identity tokens

mod apple {
    use super::*;
    use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
    use rsa::pkcs1::EncodeRsaPrivateKey;
    use rsa::traits::PublicKeyParts;

    const DESKTOP: &str = "com.openarc.auth-test-desktop";
    const MOBILE: &str = "com.openarc.auth-test-mobile";

    struct Fixture {
        auth: AuthService,
        key: EncodingKey,
        requests: Arc<Mutex<usize>>,
    }

    async fn fixture() -> Fixture {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let private = rsa::RsaPrivateKey::new(&mut rand::thread_rng(), 2048).unwrap();
        let public = private.to_public_key();
        let encode64 = |bytes: Vec<u8>| base64_url_encode(&bytes);
        let jwk = json!({"kty": "RSA", "kid": "local-apple-test-key", "alg": "RS256", "use": "sig",
            "n": encode64(public.n().to_bytes_be()), "e": encode64(public.e().to_bytes_be())});
        let requests: Arc<Mutex<usize>> = Arc::default();
        let counter = requests.clone();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/keys", listener.local_addr().unwrap());
        let app = Router::new().route(
            "/keys",
            get(move || {
                let counter = counter.clone();
                let jwk = jwk.clone();
                async move {
                    *counter.lock().unwrap() += 1;
                    axum::Json(json!({"keys": [jwk]}))
                }
            }),
        );
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let ids = format!(" {DESKTOP}, {MOBILE} ");
        let config = super::config(&[("APPLE_CLIENT_ID", DESKTOP), ("APPLE_CLIENT_IDS", &ids)]);
        assert_eq!(config.apple_client_ids, vec![DESKTOP, MOBILE]);
        let pem = private.to_pkcs1_pem(rsa::pkcs1::LineEnding::LF).unwrap();
        Fixture {
            // Only key transport is local; signatures, expiry, issuer and
            // audience are verified as in production.
            auth: AuthService::with_apple_keys_url(&config, reqwest::Client::new(), &url),
            key: EncodingKey::from_rsa_pem(pem.as_bytes()).unwrap(),
            requests,
        }
    }

    fn token(fixture: &Fixture, audience: &str, issuer: &str, expired: bool) -> String {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        let mut header = Header::new(Algorithm::RS256);
        header.kid = Some("local-apple-test-key".to_string());
        let claims = json!({"email": "local@example.test", "sub": "local-apple-subject", "iss": issuer, "aud": audience,
            "iat": now, "exp": if expired { now - 1 } else { now + 300 }});
        encode(&header, &claims, &fixture.key).unwrap()
    }

    #[tokio::test]
    async fn accepts_exactly_the_configured_desktop_and_mobile_clients() {
        let fixture = fixture().await;
        for audience in [DESKTOP, MOBILE] {
            let identity = fixture
                .auth
                .verify_apple_identity_token(&token(&fixture, audience, "https://appleid.apple.com", false))
                .await
                .unwrap();
            assert_eq!(identity.apple_subject, "local-apple-subject");
            assert_eq!(identity.email.as_deref(), Some("local@example.test"));
            assert_eq!(identity.audience, audience, "the client ID a refresh token would be issued to");
        }
        assert!(*fixture.requests.lock().unwrap() > 0, "the fixture must fetch its local key set");
    }

    #[tokio::test]
    async fn rejects_unlisted_and_lookalike_audiences_wrong_issuers_and_expired_tokens() {
        let fixture = fixture().await;
        let mobile_upper = MOBILE.to_uppercase();
        let lookalike = format!("{MOBILE}.other");
        for audience in ["com.openarc.unlisted", lookalike.as_str(), mobile_upper.as_str()] {
            let token = token(&fixture, audience, "https://appleid.apple.com", false);
            assert!(fixture.auth.verify_apple_identity_token(&token).await.is_err(), "{audience}");
        }
        let wrong_issuer = token(&fixture, MOBILE, "https://not-apple.example.test", false);
        assert!(fixture.auth.verify_apple_identity_token(&wrong_issuer).await.is_err());
        let expired = token(&fixture, MOBILE, "https://appleid.apple.com", true);
        assert!(fixture.auth.verify_apple_identity_token(&expired).await.is_err());
    }

    fn base64_url_encode(bytes: &[u8]) -> String {
        const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let mut output = String::new();
        for chunk in bytes.chunks(3) {
            let value = chunk
                .iter()
                .enumerate()
                .fold(0u32, |value, (index, byte)| value | (u32::from(*byte) << (16 - 8 * index)));
            for index in 0..=chunk.len() {
                output.push(ALPHABET[((value >> (18 - 6 * index)) & 63) as usize] as char);
            }
        }
        output
    }
}

#[tokio::test]
async fn shares_check_the_body_before_the_token() {
    let invalid = json!({"kind": "space", "sourceID": "S", "title": "Work", "items": []});
    let (status, _, body) = send(app(), post("/v1/shares", json_bytes(&invalid), false, None)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(body.contains("items"), "{body}");
    let unknown = json!({"kind": "note", "text": "x"});
    let (status, _, _) = send(app(), post("/v1/shares", json_bytes(&unknown), false, None)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let valid = json!({"kind": "quote", "text": "Words", "url": "https://example.com/"});
    let (status, _, body) = send(app(), post("/v1/shares", json_bytes(&valid), false, None)).await;
    assert_eq!((status, body.as_str()), (StatusCode::UNAUTHORIZED, r#"{"error":"unauthorized"}"#));
    let (status, _, _) = send(app(), Request::get("/v1/shares").body(Body::empty()).unwrap()).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _, _) = send(app(), Request::delete("/v1/shares/AbCdEfGh12").body(Body::empty()).unwrap()).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn malformed_share_links_are_missing_without_storage() {
    // Identifiers of the wrong shape never reach the database.
    let (status, headers, body) = send(app(), Request::get("/s/not-an-id").body(Body::empty()).unwrap()).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(headers["content-type"], "text/html; charset=utf-8");
    assert!(headers["content-security-policy"].to_str().unwrap().contains("default-src 'none'"));
    assert_eq!(headers["x-robots-tag"], "noindex");
    assert!(body.contains("This link was removed"));
    let (status, _, _) = send(app(), Request::get("/Q/short/").body(Body::empty()).unwrap()).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, headers, body) = send(app(), Request::get("/v1/shares/short").body(Body::empty()).unwrap()).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(headers["content-type"].to_str().unwrap().starts_with("application/json"));
    assert_eq!(body, r#"{"statusCode":404,"message":"Share not found"}"#);
}

#[tokio::test]
async fn tells_the_version_in_the_app_store() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let store = Router::new().route(
        "/lookup",
        get(|| async {
            axum::Json(json!({"resultCount": 1, "results": [{"version": "0.6.0", "price": 0,
                "currentVersionReleaseDate": "2026-12-23T07:38:08Z", "releaseNotes": "Pinch."}]}))
        }),
    );
    tokio::spawn(async move { axum::serve(listener, store).await.unwrap() });
    let request = || Request::get("/v1/releases/ios").body(Body::empty()).unwrap();
    let (status, headers, body) = send(app_with_github(&base), request()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(headers["access-control-allow-origin"], "*");
    assert_eq!(
        serde_json::from_str::<Value>(&body).unwrap(),
        json!({"releases": [{"version": "0.6.0", "publishedAt": "2026-12-23T07:38:08Z", "notes": "Pinch."}]})
    );

    let (status, _, _) = send(app_with_github(&format!("{base}/none")), request()).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
}

/// A local bucket whose listing has these files, one a page; any other address answers with its own path.
async fn fake_bucket(files: &'static [&'static str]) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let app = Router::new().fallback(get(move |request: Request<Body>| async move {
        if request.uri().path() != "/" {
            return request.uri().path().trim_start_matches('/').to_string();
        }
        let query = request.uri().query().unwrap_or_default().to_string();
        let page = query.split_once("continuation-token=").map_or(0, |(_, token)| token.parse::<usize>().unwrap());
        let next = page + 1;
        format!(
            "<ListBucketResult><IsTruncated>{}</IsTruncated><NextContinuationToken>{next}</NextContinuationToken>\
             <Contents><Key>{}</Key><Size>7</Size></Contents></ListBucketResult>",
            next < files.len(),
            files[page],
        )
    }));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    base
}

#[tokio::test]
async fn release_files_come_from_the_bucket_and_githubs_stay_the_reserve() {
    let github = fake_github_with_releases(json!([
        release_json(1, false, "2026-12-01T00:00:00Z", &["OpenArc-Chrome-1-1-arm64.dmg", "appcast.xml"]),
        release_json(2, true, "2026-12-02T00:00:00Z", &[]),
    ]))
    .await;
    let bucket = fake_bucket(&[
        "v1/OpenArc-Chrome-1-1-arm64.dmg",
        "v1/OpenArc-Full-1-1-arm64.dmg",
        "v1/OpenArc-Full-arm64-1-0.delta",
        "v1/appcast-full.xml",
        // Not a release on GitHub, or a draft: nobody gets its files.
        "v3/OpenArc-Full-3-3-arm64.dmg",
    ])
    .await;
    let settings =
        [("OPENARC_RELEASES_URL", bucket.as_str()), ("OPENARC_RELEASES_CDN_URL", "https://cdn.example/files/")];
    let app = app_with(&github, &settings);
    let get = |path: &str, relayed: bool| {
        let request = Request::get(path);
        let request = if relayed { request.header("x-openarc-relay", "1") } else { request };
        send(app.clone(), request.body(Body::empty()).unwrap())
    };

    let (status, headers, _) = get("/downloads/OpenArc-Full-1-1-arm64.dmg", false).await;
    assert_eq!(status, StatusCode::FOUND);
    assert_eq!(headers["location"], "https://cdn.example/files/v1/OpenArc-Full-1-1-arm64.dmg");
    let (_, headers, _) = get("/downloads/OpenArc-Full-arm64-1-0.delta", true).await;
    assert_eq!(headers["location"], "/files/v1/OpenArc-Full-arm64-1-0.delta");
    let (_, headers, _) = get("/downloads/OpenArc-Chrome-1-1-arm64.dmg", false).await;
    assert_eq!(headers["location"], "https://cdn.example/files/v1/OpenArc-Chrome-1-1-arm64.dmg");
    assert_eq!(get("/downloads/OpenArc-Full-3-3-arm64.dmg", false).await.0, StatusCode::NOT_FOUND);

    // Feeds come from the bucket itself, and one GitHub alone has from there.
    assert_eq!(get("/appcast.xml?edition=full", false).await.2, "v1/appcast-full.xml");
    assert_eq!(get("/appcast.xml", false).await.2, "1/appcast.xml");

    let (_, _, body) = get("/v1/releases", false).await;
    let index: Value = serde_json::from_str(&body).unwrap();
    let assets = index["releases"][1]["assets"].as_array().unwrap();
    let names: Vec<&str> = assets.iter().map(|asset| asset["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["OpenArc-Chrome-1-1-arm64.dmg", "OpenArc-Full-1-1-arm64.dmg"]);
    assert_eq!(assets[1]["edition"], "full");
    assert_eq!(assets[1]["size"], 7);
    let path = url::Url::parse(assets[1]["downloadURL"].as_str().unwrap()).unwrap().path().to_string();
    let (status, headers, _) = get(&path, false).await;
    assert_eq!(status, StatusCode::FOUND);
    assert_eq!(headers["location"], "https://cdn.example/files/v1/OpenArc-Full-1-1-arm64.dmg");
}

#[tokio::test]
async fn downloads_go_to_github_while_the_bucket_does_not_answer() {
    let (github, _) = fake_github().await;
    let app = app_with(&github, &[("OPENARC_RELEASES_URL", "http://127.0.0.1:1")]);
    let (status, headers, _) =
        send(app, Request::get("/downloads/OpenArc-1.0.0.dmg").body(Body::empty()).unwrap()).await;
    assert_eq!(status, StatusCode::FOUND);
    assert_eq!(headers["location"], "https://objects.github.test/12345?signature=x");
}
