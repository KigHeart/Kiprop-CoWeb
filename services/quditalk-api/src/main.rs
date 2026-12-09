use axum::{
    extract::State,
    http::{HeaderMap, Method, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use base64::{engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD}, Engine as _};
use hmac::{Hmac, Mac};
use jsonwebtoken::{encode, Algorithm, EncodingKey, Header};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::{env, sync::Arc, time::{SystemTime, UNIX_EPOCH}};
use tower_http::cors::CorsLayer;
use uuid::Uuid;

type HmacSha256 = Hmac<Sha256>;

#[derive(Clone)]
struct Config {
    livekit_url: String,
    livekit_api_url: String,
    livekit_key: String,
    livekit_secret: String,
    host_key: String,
    invite_secret: Vec<u8>,
    allowed_origin: String,
    recording_endpoint: String,
    recording_region: String,
    recording_bucket: String,
    recording_access_key: String,
    recording_secret: String,
    publish_token: Option<String>,
    publish_repository: Option<String>,
    publish_branch: String,
}

#[derive(Deserialize)]
struct InviteRequest { room_name: String }

#[derive(Serialize)]
struct InviteResponse { invite_token: String, expires_at: u64 }

#[derive(Deserialize)]
struct RecordingRequest { room_name: String, consent_confirmed: bool }

#[derive(Deserialize)]
struct StopRecordingRequest { egress_id: String }

#[derive(Deserialize)]
struct PublishEpisodeRequest {
    title: String,
    video_url: String,
    guest: Option<String>,
    date: Option<String>,
    detail: Option<String>,
    poster: Option<String>,
    feature: Option<bool>,
}

#[derive(Deserialize)]
struct TokenRequest {
    room_name: String,
    participant_name: String,
    role: String,
    invite_token: Option<String>,
}

#[derive(Serialize)]
struct RecordingResponse { egress_id: String, status: String }

#[derive(Serialize)]
struct TokenResponse { server_url: String, participant_token: String }

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct VideoGrant {
    room_join: bool,
    room: String,
    can_publish: bool,
    can_subscribe: bool,
    can_publish_data: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RecordGrant { room_record: bool }

#[derive(Serialize)]
struct RecordClaims { iss: String, sub: String, nbf: u64, exp: u64, video: RecordGrant }

#[derive(Serialize)]
struct Claims {
    iss: String,
    sub: String,
    name: String,
    nbf: u64,
    exp: u64,
    video: VideoGrant,
}

#[derive(Serialize)]
struct ErrorBody { error: String }

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}
fn fail(status: StatusCode, message: &str) -> Response {
    (status, Json(ErrorBody { error: message.to_string() })).into_response()
}
fn valid_room(room: &str) -> bool {
    !room.is_empty() && room.len() <= 64 && room.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
fn host_authorized(headers: &HeaderMap, cfg: &Config) -> bool {
    headers.get("x-studio-key").and_then(|v| v.to_str().ok()).is_some_and(|v| constant_time_eq(v.as_bytes(), cfg.host_key.as_bytes()))
}
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() { return false; }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b) { diff |= x ^ y; }
    diff == 0
}
fn make_invite(room: &str, expiry: u64, secret: &[u8]) -> String {
    let payload = URL_SAFE_NO_PAD.encode(format!("{room}|{expiry}"));
    let mut mac = HmacSha256::new_from_slice(secret).expect("HMAC accepts any key size");
    mac.update(payload.as_bytes());
    format!("{payload}.{}", URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes()))
}
fn check_invite(token: &str, room: &str, secret: &[u8]) -> bool {
    let Some((payload, signature)) = token.split_once('.') else { return false };
    let Ok(sig) = URL_SAFE_NO_PAD.decode(signature) else { return false };
    let Ok(decoded) = URL_SAFE_NO_PAD.decode(payload) else { return false };
    let Ok(text) = String::from_utf8(decoded) else { return false };
    let Some((invite_room, expiry)) = text.rsplit_once('|') else { return false };
    let Ok(expiry) = expiry.parse::<u64>() else { return false };
    if invite_room != room || expiry < now() { return false; }
    let Ok(mut mac) = HmacSha256::new_from_slice(secret) else { return false };
    mac.update(payload.as_bytes());
    mac.verify_slice(&sig).is_ok()
}

async fn health() -> &'static str { "ok" }

fn public_https_url(value: &str) -> bool {
    value.starts_with("https://") && value.len() <= 2048 && !value.chars().any(char::is_whitespace)
}

async fn publish_episode(
    State(cfg): State<Arc<Config>>,
    headers: HeaderMap,
    Json(body): Json<PublishEpisodeRequest>,
) -> Response {
    if !host_authorized(&headers, &cfg) {
        return fail(StatusCode::UNAUTHORIZED, "Host authentication failed.");
    }
    let title = body.title.trim();
    if title.is_empty() || title.chars().count() > 120 || !public_https_url(&body.video_url) {
        return fail(StatusCode::BAD_REQUEST, "A title (1–120 characters) and public HTTPS video URL are required.");
    }
    if body.guest.as_deref().is_some_and(|v| v.chars().count() > 120)
        || body.date.as_deref().is_some_and(|v| v.chars().count() > 40)
        || body.detail.as_deref().is_some_and(|v| v.chars().count() > 240)
        || body.poster.as_deref().is_some_and(|v| !public_https_url(v))
    {
        return fail(StatusCode::BAD_REQUEST, "Episode metadata is too long or contains an invalid poster URL.");
    }
    let (Some(token), Some(repository)) = (&cfg.publish_token, &cfg.publish_repository) else {
        return fail(StatusCode::SERVICE_UNAVAILABLE, "Episode publishing is not configured on this server.");
    };
    let api = format!("https://api.github.com/repos/{repository}/contents/quditalk/media.json");
    let client = Client::new();
    let base = client.get(&api)
        .bearer_auth(token)
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", "QudiTalk-Publisher")
        .send().await;
    let current = match base {
        Ok(response) if response.status().is_success() => match response.json::<serde_json::Value>().await {
            Ok(value) => value,
            Err(_) => return fail(StatusCode::BAD_GATEWAY, "Could not read the episode manifest from GitHub."),
        },
        Ok(response) => return fail(StatusCode::BAD_GATEWAY, &format!("GitHub manifest read failed (HTTP {}).", response.status())),
        Err(_) => return fail(StatusCode::BAD_GATEWAY, "Could not reach GitHub to read the episode manifest."),
    };
    let Some(sha) = current.get("sha").and_then(|v| v.as_str()) else {
        return fail(StatusCode::BAD_GATEWAY, "GitHub did not return the manifest revision.");
    };
    let Some(encoded) = current.get("content").and_then(|v| v.as_str()) else {
        return fail(StatusCode::BAD_GATEWAY, "GitHub did not return the manifest content.");
    };
    let compact = encoded.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    let decoded = match STANDARD.decode(compact) {
        Ok(bytes) => bytes,
        Err(_) => return fail(StatusCode::BAD_GATEWAY, "The stored episode manifest is not valid base64."),
    };
    let mut manifest: serde_json::Value = match serde_json::from_slice(&decoded) {
        Ok(value) => value,
        Err(_) => return fail(StatusCode::BAD_GATEWAY, "The stored episode manifest is not valid JSON."),
    };
    if !manifest.get("episodes").is_some_and(|v| v.is_array()) {
        manifest["episodes"] = serde_json::json!([]);
    }
    let video_url = body.video_url.trim().to_string();
    let episode = serde_json::json!({
        "title": title,
        "video_url": video_url,
        "guest": body.guest.unwrap_or_default().trim(),
        "date": body.date.unwrap_or_default().trim(),
        "detail": body.detail.unwrap_or_default().trim(),
        "poster": body.poster.unwrap_or_default().trim(),
    });
    let episodes = manifest["episodes"].as_array_mut().expect("episodes array was initialized");
    if episodes.iter().any(|item| item.get("video_url").and_then(|v| v.as_str()) == Some(video_url.as_str())) {
        return fail(StatusCode::CONFLICT, "This video URL is already in the episode archive.");
    }
    episodes.insert(0, episode.clone());
    if body.feature.unwrap_or(false) {
        manifest["featured"] = episode.clone();
    }
    let content = match serde_json::to_vec_pretty(&manifest) {
        Ok(bytes) => STANDARD.encode(bytes),
        Err(_) => return fail(StatusCode::INTERNAL_SERVER_ERROR, "Could not encode the updated episode manifest."),
    };
    let update = client.put(&api)
        .bearer_auth(token)
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", "QudiTalk-Publisher")
        .json(&serde_json::json!({
            "message": format!("Publish QudiTalk episode: {title}"),
            "content": content,
            "sha": sha,
            "branch": cfg.publish_branch.clone(),
        }))
        .send().await;
    match update {
        Ok(response) if response.status().is_success() => {
            let result = response.json::<serde_json::Value>().await.unwrap_or_default();
            let commit_url = result.pointer("/commit/html_url").and_then(|v| v.as_str()).unwrap_or("");
            (StatusCode::CREATED, Json(serde_json::json!({ "status": "published", "episode": episode, "commit_url": commit_url }))).into_response()
        }
        Ok(response) => fail(StatusCode::BAD_GATEWAY, &format!("GitHub rejected the episode publication (HTTP {}).", response.status())),
        Err(_) => fail(StatusCode::BAD_GATEWAY, "Could not reach GitHub to publish the episode."),
    }
}

async fn create_invite(
    State(cfg): State<Arc<Config>>,
    headers: HeaderMap,
    Json(body): Json<InviteRequest>,
) -> Response {
    if !host_authorized(&headers, &cfg) { return fail(StatusCode::UNAUTHORIZED, "Host authentication failed."); }
    if !valid_room(&body.room_name) { return fail(StatusCode::BAD_REQUEST, "Invalid room name."); }
    let expires_at = now() + 60 * 60 * 24;
    let invite_token = make_invite(&body.room_name, expires_at, &cfg.invite_secret);
    (StatusCode::CREATED, Json(InviteResponse { invite_token, expires_at })).into_response()
}

fn livekit_http_url(url: &str) -> String {
    url.replacen("wss://", "https://", 1).replacen("ws://", "http://", 1).trim_end_matches('/').to_string()
}
fn recording_admin_token(cfg: &Config) -> Result<String, jsonwebtoken::errors::Error> {
    let issued = now();
    let claims = RecordClaims {
        iss: cfg.livekit_key.clone(),
        sub: "quditalk-recorder".to_string(),
        nbf: issued.saturating_sub(5),
        exp: issued + 60,
        video: RecordGrant { room_record: true },
    };
    encode(&Header::new(Algorithm::HS256), &claims, &EncodingKey::from_secret(cfg.livekit_secret.as_bytes()))
}
async fn start_recording(State(cfg): State<Arc<Config>>, headers: HeaderMap, Json(body): Json<RecordingRequest>) -> Response {
    if !host_authorized(&headers, &cfg) { return fail(StatusCode::UNAUTHORIZED, "Host authentication failed."); }
    if !body.consent_confirmed { return fail(StatusCode::BAD_REQUEST, "Recording consent must be confirmed."); }
    if !valid_room(&body.room_name) { return fail(StatusCode::BAD_REQUEST, "Invalid room name."); }
    if cfg.recording_bucket.is_empty() || cfg.recording_access_key.is_empty() || cfg.recording_secret.is_empty() {
        return fail(StatusCode::SERVICE_UNAVAILABLE, "Recording storage is not configured on this server.");
    }
    let token = match recording_admin_token(&cfg) { Ok(t) => t, Err(_) => return fail(StatusCode::INTERNAL_SERVER_ERROR, "Could not authorize recording request.") };
    let s3 = serde_json::json!({
        "endpoint": cfg.recording_endpoint,
        "region": cfg.recording_region,
        "bucket": cfg.recording_bucket,
        "access_key": cfg.recording_access_key,
        "secret": cfg.recording_secret,
        "force_path_style": !cfg.recording_endpoint.is_empty()
    });
    let request = serde_json::json!({
        "room_name": body.room_name,
        "template": { "layout": "speaker" },
        "outputs": [
            {
                "file": {
                    "filepath": "quditalk/{room_name}/{time}.mp4",
                    "file_type": "MP4"
                }
            },
            {
                "segments": {
                    "filename_prefix": "quditalk/{room_name}/live",
                    "playlist_name": "archive.m3u8",
                    "live_playlist_name": "live.m3u8",
                    "segment_duration": 2
                }
            }
        ],
        "storage": { "s3": s3 }
    });
    let url = format!("{}/twirp/livekit.Egress/StartEgress", cfg.livekit_api_url.trim_end_matches('/'));
    let result = Client::new().post(url).bearer_auth(token).json(&request).send().await;
    match result {
        Ok(response) if response.status().is_success() => {
            let value: serde_json::Value = match response.json().await { Ok(v) => v, Err(_) => return fail(StatusCode::BAD_GATEWAY, "Recording service returned invalid JSON.") };
            let egress_id = value.get("egress_id").and_then(|v| v.as_str()).unwrap_or("").to_string();
            if egress_id.is_empty() { return fail(StatusCode::BAD_GATEWAY, "Recording service did not return an egress ID."); }
            (StatusCode::CREATED, Json(RecordingResponse { egress_id, status: "starting".to_string() })).into_response()
        }
        Ok(response) => fail(StatusCode::BAD_GATEWAY, &format!("Recording service rejected the request (HTTP {}).", response.status())),
        Err(_) => fail(StatusCode::BAD_GATEWAY, "Could not reach the LiveKit recording service."),
    }
}
async fn stop_recording(State(cfg): State<Arc<Config>>, headers: HeaderMap, Json(body): Json<StopRecordingRequest>) -> Response {
    if !host_authorized(&headers, &cfg) { return fail(StatusCode::UNAUTHORIZED, "Host authentication failed."); }
    if body.egress_id.trim().is_empty() || body.egress_id.len() > 128 { return fail(StatusCode::BAD_REQUEST, "Invalid recording ID."); }
    let token = match recording_admin_token(&cfg) { Ok(t) => t, Err(_) => return fail(StatusCode::INTERNAL_SERVER_ERROR, "Could not authorize recording request.") };
    let url = format!("{}/twirp/livekit.Egress/StopEgress", cfg.livekit_api_url.trim_end_matches('/'));
    match Client::new().post(url).bearer_auth(token).json(&serde_json::json!({"egress_id":body.egress_id})).send().await {
        Ok(response) if response.status().is_success() => (StatusCode::OK, Json(serde_json::json!({"status":"stopping"}))).into_response(),
        Ok(response) => fail(StatusCode::BAD_GATEWAY, &format!("Recording service rejected stop request (HTTP {}).", response.status())),
        Err(_) => fail(StatusCode::BAD_GATEWAY, "Could not reach the LiveKit recording service."),
    }
}

async fn create_token(
    State(cfg): State<Arc<Config>>,
    headers: HeaderMap,
    Json(body): Json<TokenRequest>,
) -> Response {
    if !valid_room(&body.room_name) { return fail(StatusCode::BAD_REQUEST, "Invalid room name."); }
    if body.participant_name.trim().is_empty() || body.participant_name.len() > 48 {
        return fail(StatusCode::BAD_REQUEST, "A display name of 1–48 characters is required.");
    }
    match body.role.as_str() {
        "host" if !host_authorized(&headers, &cfg) => return fail(StatusCode::UNAUTHORIZED, "Host authentication failed."),
        "guest" if !body.invite_token.as_deref().is_some_and(|t| check_invite(t, &body.room_name, &cfg.invite_secret)) => {
            return fail(StatusCode::FORBIDDEN, "Guest invitation is invalid or expired.");
        }
        "host" | "guest" => {}
        _ => return fail(StatusCode::BAD_REQUEST, "Role must be host or guest."),
    }

    let issued = now();
    let claims = Claims {
        iss: cfg.livekit_key.clone(),
        sub: Uuid::new_v4().to_string(),
        name: body.participant_name.trim().to_string(),
        nbf: issued.saturating_sub(5),
        exp: issued + 10 * 60,
        video: VideoGrant {
            room_join: true,
            room: body.room_name,
            can_publish: true,
            can_subscribe: true,
            can_publish_data: true,
        },
    };
    let mut header = Header::new(Algorithm::HS256);
    header.typ = Some("JWT".to_string());
    match encode(&header, &claims, &EncodingKey::from_secret(cfg.livekit_secret.as_bytes())) {
        Ok(participant_token) => (StatusCode::CREATED, Json(TokenResponse {
            server_url: cfg.livekit_url.clone(),
            participant_token,
        })).into_response(),
        Err(_) => fail(StatusCode::INTERNAL_SERVER_ERROR, "Could not issue a room token."),
    }
}

#[tokio::main]
async fn main() {
    let cfg = Arc::new(Config {
        livekit_url: env::var("LIVEKIT_URL").expect("LIVEKIT_URL is required"),
        livekit_api_url: env::var("LIVEKIT_API_URL").unwrap_or_else(|_| livekit_http_url(&env::var("LIVEKIT_URL").expect("LIVEKIT_URL is required"))),
        livekit_key: env::var("LIVEKIT_API_KEY").expect("LIVEKIT_API_KEY is required"),
        livekit_secret: env::var("LIVEKIT_API_SECRET").expect("LIVEKIT_API_SECRET is required"),
        host_key: env::var("QUDITALK_STUDIO_KEY").expect("QUDITALK_STUDIO_KEY is required"),
        invite_secret: env::var("QUDITALK_INVITE_SECRET").expect("QUDITALK_INVITE_SECRET is required").into_bytes(),
        allowed_origin: env::var("QUDITALK_ALLOWED_ORIGIN").unwrap_or_else(|_| "https://kigheart.github.io".to_string()),
        recording_endpoint: env::var("RECORDING_S3_ENDPOINT").unwrap_or_default(),
        recording_region: env::var("RECORDING_S3_REGION").unwrap_or_default(),
        recording_bucket: env::var("RECORDING_S3_BUCKET").unwrap_or_default(),
        recording_access_key: env::var("RECORDING_S3_ACCESS_KEY").unwrap_or_default(),
        recording_secret: env::var("RECORDING_S3_SECRET").unwrap_or_default(),
        publish_token: env::var("QUDITALK_PUBLISH_GITHUB_TOKEN").ok(),
        publish_repository: env::var("QUDITALK_PUBLISH_REPOSITORY").ok(),
        publish_branch: env::var("QUDITALK_PUBLISH_BRANCH").unwrap_or_else(|_| "main".to_string()),
    });
    let cors = CorsLayer::new()
        .allow_origin(cfg.allowed_origin.parse::<axum::http::HeaderValue>().expect("invalid QUDITALK_ALLOWED_ORIGIN"))
        .allow_methods([Method::GET, Method::POST, Method::OPTIONS])
        .allow_headers([header::CONTENT_TYPE, header::AUTHORIZATION, "x-studio-key".parse().unwrap()]);
    let app = Router::new()
        .route("/health", get(health))
        .route("/api/invite", post(create_invite))
        .route("/api/token", post(create_token))
        .route("/api/recording/start", post(start_recording))
        .route("/api/recording/stop", post(stop_recording))
        .route("/api/episodes/publish", post(publish_episode))
        .with_state(cfg)
        .layer(cors);
    let address = env::var("QUDITALK_BIND").unwrap_or_else(|_| "0.0.0.0:8080".to_string());
    let listener = tokio::net::TcpListener::bind(&address).await.expect("bind failed");
    println!("QudiTalk token service listening on {address}");
    axum::serve(listener, app).await.expect("server failed");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn published_media_urls_must_be_public_https() {
        assert!(public_https_url("https://media.example.org/episode.mp4"));
        assert!(!public_https_url("http://media.example.org/episode.mp4"));
        assert!(!public_https_url("https://media example.org/episode.mp4"));
        assert!(!public_https_url("file:///private/episode.mp4"));
    }

    #[test]
    fn room_names_are_strict_and_bounded() {
        assert!(valid_room("quditalk-episode-01"));
        assert!(valid_room("room_2027"));
        assert!(!valid_room(""));
        assert!(!valid_room("../private"));
        assert!(!valid_room("room name"));
        assert!(!valid_room(&"a".repeat(65)));
    }

    #[test]
    fn host_key_comparison_requires_exact_match() {
        assert!(constant_time_eq(b"studio-secret", b"studio-secret"));
        assert!(!constant_time_eq(b"studio-secret", b"studio-secret2"));
        assert!(!constant_time_eq(b"secret", b""));
    }

    #[test]
    fn guest_invites_are_room_bound_signed_and_expiring() {
        let secret = b"test-only-invite-secret";
        let expiry = now() + 60;
        let invite = make_invite("room-a", expiry, secret);
        assert!(check_invite(&invite, "room-a", secret));
        assert!(!check_invite(&invite, "room-b", secret));
        assert!(!check_invite(&invite, "room-a", b"wrong-secret"));
        let expired = make_invite("room-a", now().saturating_sub(1), secret);
        assert!(!check_invite(&expired, "room-a", secret));
        assert!(!check_invite("not-a-token", "room-a", secret));
    }
}
