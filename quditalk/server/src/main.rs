use axum::{extract::State, http::{header, HeaderMap, Method, StatusCode}, response::IntoResponse, routing::{get, post}, Json, Router};
use chrono::Utc;
use jsonwebtoken::{decode, encode, Algorithm, DecodingKey, EncodingKey, Header, Validation};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{env, sync::Arc, time::Duration};
use tower_http::{cors::{Any, CorsLayer}, trace::TraceLayer};
use uuid::Uuid;

#[derive(Clone)]
struct App { cfg: Arc<Config>, http: Client }
struct Config {
    origin: String, studio_key: String, invite_secret: String,
    livekit_url: String, livekit_key: String, livekit_secret: String,
    bucket: String, region: String, s3_endpoint: String, s3_access: String, s3_secret: String,
}
impl Config {
    fn from_env() -> Result<Self, String> {
        let get = |k: &str| env::var(k).map_err(|_| format!("Missing required environment variable {k}"));
        Ok(Self {
            origin: get("QUDITALK_ORIGIN")?, studio_key: get("QUDITALK_STUDIO_KEY")?,
            invite_secret: get("QUDITALK_INVITE_SECRET")?, livekit_url: get("LIVEKIT_URL")?,
            livekit_key: get("LIVEKIT_API_KEY")?, livekit_secret: get("LIVEKIT_API_SECRET")?,
            bucket: env::var("MEDIA_BUCKET").unwrap_or_default(), region: env::var("MEDIA_REGION").unwrap_or_default(),
            s3_endpoint: env::var("MEDIA_S3_ENDPOINT").unwrap_or_default(),
            s3_access: env::var("MEDIA_S3_ACCESS_KEY").unwrap_or_default(),
            s3_secret: env::var("MEDIA_S3_SECRET_KEY").unwrap_or_default(),
        })
    }
}
#[derive(Serialize, Deserialize)]
struct InviteClaims { room: String, role: String, exp: usize, iat: usize }
#[derive(Serialize)]
struct LkClaims<'a> { iss: &'a str, sub: &'a str, name: &'a str, nbf: usize, exp: usize, video: Value }
#[derive(Deserialize)]
struct TokenRequest { room_name: String, participant_name: String, role: String, invite_token: Option<String> }
#[derive(Deserialize)]
struct InviteRequest { room_name: String }
#[derive(Deserialize)]
struct RecordStart { room_name: String, consent_confirmed: bool }
#[derive(Deserialize)]
struct RecordStop { egress_id: String }

fn clean(s: &str, max: usize) -> bool { !s.trim().is_empty() && s.len() <= max && !s.chars().any(char::is_control) }
fn host_ok(headers: &HeaderMap, cfg: &Config) -> bool {
    headers.get("x-studio-key").and_then(|v| v.to_str().ok()).is_some_and(|v| v == cfg.studio_key)
}
fn issue_token(cfg: &Config, identity: &str, name: &str, room: &str, room_record: bool) -> Result<String, String> {
    let now = Utc::now().timestamp() as usize;
    let mut video = json!({"roomJoin":true,"room":room,"canPublish":true,"canSubscribe":true,"canPublishData":true});
    if room_record { video["roomRecord"] = json!(true); }
    let claims = LkClaims { iss:&cfg.livekit_key, sub:identity, name, nbf:now.saturating_sub(5), exp:now+3600, video };
    encode(&Header::new(Algorithm::HS256), &claims, &EncodingKey::from_secret(cfg.livekit_secret.as_bytes())).map_err(|e|e.to_string())
}
async fn health() -> &'static str { "QudiTalk Studio API" }
async fn invite(State(app):State<App>, headers:HeaderMap, Json(body):Json<InviteRequest>) -> impl IntoResponse {
    if !host_ok(&headers,&app.cfg) { return (StatusCode::UNAUTHORIZED,Json(json!({"error":"Host authentication failed"}))); }
    if !clean(&body.room_name,64) { return (StatusCode::BAD_REQUEST,Json(json!({"error":"Invalid room name"}))); }
    let now=Utc::now().timestamp() as usize;
    let claims=InviteClaims{room:body.room_name,role:"guest".into(),iat:now,exp:now+86400};
    match encode(&Header::new(Algorithm::HS256),&claims,&EncodingKey::from_secret(app.cfg.invite_secret.as_bytes())) {
        Ok(invite_token)=>(StatusCode::OK,Json(json!({"invite_token":invite_token,"expires_in":86400}))),
        Err(_)=>(StatusCode::INTERNAL_SERVER_ERROR,Json(json!({"error":"Could not create invitation"})))
    }
}
async fn token(State(app):State<App>, headers:HeaderMap, Json(body):Json<TokenRequest>) -> impl IntoResponse {
    if !clean(&body.room_name,64)||!clean(&body.participant_name,48) { return (StatusCode::BAD_REQUEST,Json(json!({"error":"Invalid room or participant name"}))); }
    let role=body.role.as_str();
    if role=="host" {
        if !host_ok(&headers,&app.cfg) { return (StatusCode::UNAUTHORIZED,Json(json!({"error":"Host authentication failed"}))); }
    } else if role=="guest" {
        let Some(raw)=body.invite_token.as_deref() else { return (StatusCode::UNAUTHORIZED,Json(json!({"error":"A signed guest invitation is required"}))); };
        let mut validation=Validation::new(Algorithm::HS256);
        validation.validate_exp=true;
        let claims=decode::<InviteClaims>(raw,&DecodingKey::from_secret(app.cfg.invite_secret.as_bytes()),&validation);
        match claims {
            Ok(c) if c.claims.role=="guest" && c.claims.room==body.room_name => {},
            _ => return (StatusCode::UNAUTHORIZED,Json(json!({"error":"Guest invitation is invalid, expired or for another room"})))
        }
    } else { return (StatusCode::BAD_REQUEST,Json(json!({"error":"Role must be host or guest"}))); }
    let identity=Uuid::new_v4().to_string();
    match issue_token(&app.cfg,&identity,&body.participant_name,&body.room_name,false) {
        Ok(participant_token)=>(StatusCode::OK,Json(json!({"server_url":app.cfg.livekit_url,"participant_token":participant_token}))),
        Err(_)=>(StatusCode::INTERNAL_SERVER_ERROR,Json(json!({"error":"Could not issue room token"})))
    }
}
fn egress_token(cfg:&Config)->Result<String,String>{
    let now=Utc::now().timestamp() as usize;
    let claims=LkClaims{iss:&cfg.livekit_key,sub:"quditalk-egress-api",name:"QudiTalk Egress API",nbf:now.saturating_sub(5),exp:now+300,video:json!({"roomRecord":true})};
    encode(&Header::new(Algorithm::HS256),&claims,&EncodingKey::from_secret(cfg.livekit_secret.as_bytes())).map_err(|e|e.to_string())
}
async fn egress_call(app:&App,method:&str,payload:Value)->Result<Value,String>{
    let url=format!("{}/twirp/livekit.Egress/{}",app.cfg.livekit_url.trim_end_matches('/'),method);
    let jwt=egress_token(&app.cfg)?;
    let response=app.http.post(url).bearer_auth(jwt).json(&payload).send().await.map_err(|e|e.to_string())?;
    let status=response.status();let body=response.json::<Value>().await.unwrap_or_else(|_|json!({}));
    if !status.is_success(){return Err(body.to_string())} Ok(body)
}
async fn start_recording(State(app):State<App>,headers:HeaderMap,Json(body):Json<RecordStart>)->impl IntoResponse{
    if !host_ok(&headers,&app.cfg){return (StatusCode::UNAUTHORIZED,Json(json!({"error":"Host authentication failed"})));}
    if !body.consent_confirmed{return (StatusCode::BAD_REQUEST,Json(json!({"error":"Recording consent must be confirmed"})));}
    if !clean(&body.room_name,64){return (StatusCode::BAD_REQUEST,Json(json!({"error":"Invalid room name"})));}
    if app.cfg.bucket.is_empty()||app.cfg.s3_access.is_empty()||app.cfg.s3_secret.is_empty(){return (StatusCode::SERVICE_UNAVAILABLE,Json(json!({"error":"Recording storage is not configured"})));}
    let prefix=format!("quditalk/{}/{}",body.room_name,Utc::now().format("%Y%m%dT%H%M%SZ"));
    let mut s3=json!({"access_key":app.cfg.s3_access,"secret":app.cfg.s3_secret,"bucket":app.cfg.bucket,"region":app.cfg.region});
    if !app.cfg.s3_endpoint.is_empty(){s3["endpoint"]=json!(app.cfg.s3_endpoint);}
    let payload=json!({"room_name":body.room_name,"template":{"layout":"grid"},"preset":"H264_720P_30","outputs":[{"file":{"filepath":format!("{prefix}.mp4")}},{"segments":{"filename_prefix":prefix,"playlist_name":"index.m3u8","live_playlist_name":"live.m3u8","segment_duration":4}}],"storage":{"s3":s3}});
    match egress_call(&app,"StartEgress",payload).await{
        Ok(data)=>(StatusCode::OK,Json(json!({"egress_id":data.get("egress_id").and_then(Value::as_str).unwrap_or(""),"status":data.get("status").unwrap_or(&Value::Null)}))),
        Err(e)=>(StatusCode::BAD_GATEWAY,Json(json!({"error":format!("Egress start failed: {e}")})))
    }
}
async fn stop_recording(State(app):State<App>,headers:HeaderMap,Json(body):Json<RecordStop>)->impl IntoResponse{
    if !host_ok(&headers,&app.cfg){return (StatusCode::UNAUTHORIZED,Json(json!({"error":"Host authentication failed"})));}
    if !clean(&body.egress_id,128){return (StatusCode::BAD_REQUEST,Json(json!({"error":"Invalid egress id"})));}
    match egress_call(&app,"StopEgress",json!({"egress_id":body.egress_id})).await{
        Ok(data)=>(StatusCode::OK,Json(data)),
        Err(e)=>(StatusCode::BAD_GATEWAY,Json(json!({"error":format!("Egress stop failed: {e}")})))
    }
}
#[tokio::main]
async fn main(){
    tracing_subscriber::fmt().with_env_filter(env::var("RUST_LOG").unwrap_or_else(|_|"info".into())).init();
    let cfg=Config::from_env().expect("QudiTalk API configuration is incomplete");
    let origin=cfg.origin.parse().expect("QUDITALK_ORIGIN must be a valid origin");
    let cors=CorsLayer::new().allow_origin(origin).allow_methods([Method::GET,Method::POST,Method::OPTIONS]).allow_headers([header::CONTENT_TYPE,header::ACCEPT,header::HeaderName::from_static("x-studio-key")]);
    let app=App{cfg:Arc::new(cfg),http:Client::builder().timeout(Duration::from_secs(30)).build().expect("HTTP client")};
    let router=Router::new().route("/health",get(health)).route("/api/invite",post(invite)).route("/api/token",post(token)).route("/api/recording/start",post(start_recording)).route("/api/recording/stop",post(stop_recording)).with_state(app).layer(cors).layer(TraceLayer::new_for_http());
    let addr=env::var("BIND_ADDR").unwrap_or_else(|_|"0.0.0.0:8080".into());
    let listener=tokio::net::TcpListener::bind(&addr).await.expect("bind API listener");
    tracing::info!("QudiTalk Studio API listening on {addr}");
    axum::serve(listener,router).await.expect("serve API");
}
