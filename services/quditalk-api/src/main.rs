use axum::{
    extract::State,
    http::{HeaderMap, Method, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use hmac::{Hmac, Mac};
use jsonwebtoken::{encode, Algorithm, EncodingKey, Header};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::{env, sync::Arc, time::{SystemTime, UNIX_EPOCH}};
use tower_http::cors::CorsLayer;
use uuid::Uuid;

type HmacSha256 = Hmac<Sha256>;

#[derive(Clone)]
struct Config {
    livekit_url: String,
    livekit_key: String,
    livekit_secret: String,
    host_key: String,
    invite_secret: Vec<u8>,
    allowed_origin: String,
}

#[derive(Deserialize)]
struct InviteRequest { room_name: String }

#[derive(Serialize)]
struct InviteResponse { invite_token: String, expires_at: u64 }

#[derive(Deserialize)]
struct TokenRequest {
    room_name: String,
    participant_name: String,
    role: String,
    invite_token: Option<String>,
}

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
        livekit_key: env::var("LIVEKIT_API_KEY").expect("LIVEKIT_API_KEY is required"),
        livekit_secret: env::var("LIVEKIT_API_SECRET").expect("LIVEKIT_API_SECRET is required"),
        host_key: env::var("QUDITALK_STUDIO_KEY").expect("QUDITALK_STUDIO_KEY is required"),
        invite_secret: env::var("QUDITALK_INVITE_SECRET").expect("QUDITALK_INVITE_SECRET is required").into_bytes(),
        allowed_origin: env::var("QUDITALK_ALLOWED_ORIGIN").unwrap_or_else(|_| "https://kigheart.github.io".to_string()),
    });
    let cors = CorsLayer::new()
        .allow_origin(cfg.allowed_origin.parse().expect("invalid QUDITALK_ALLOWED_ORIGIN"))
        .allow_methods([Method::GET, Method::POST, Method::OPTIONS])
        .allow_headers([header::CONTENT_TYPE, header::AUTHORIZATION, "x-studio-key".parse().unwrap()]);
    let app = Router::new()
        .route("/health", get(health))
        .route("/api/invite", post(create_invite))
        .route("/api/token", post(create_token))
        .with_state(cfg)
        .layer(cors);
    let address = env::var("QUDITALK_BIND").unwrap_or_else(|_| "0.0.0.0:8080".to_string());
    let listener = tokio::net::TcpListener::bind(&address).await.expect("bind failed");
    println!("QudiTalk token service listening on {address}");
    axum::serve(listener, app).await.expect("server failed");
}
