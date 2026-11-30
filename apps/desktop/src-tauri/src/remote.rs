//! Telefondan bağlanma (Seçenek A, 0.4.0): yerel ağda HTTP servisi. Aynı arayüz (`dist/`) telefonda açılır; komutlar
//! `/api/cmd/<ad>` üzerinden aynı Tauri komut fonksiyonlarına gider, olaylar `/api/events` (SSE), dosyalar `/api/file`.
//! Güvenlik: QR yalnızca adresi taşır. Telefon `/api/pair/start` der, bilgisayar ekranında 6 haneli kod belirir
//! (`remote-pair` olayı), telefon kodu `/api/pair/complete` ile gönderir; doğruysa cihaza özel uzun anahtar üretilir
//! (`meta.remote_devices`, Ayarlar'dan çıkarılabilir). Kod 2 dk geçerli, 5 yanlış denemede düşer. Her istek
//! `Authorization: Bearer <cihaz anahtarı>` ya da `?token=`. Masaüstüne özgü ve yıkıcı komutlar uzaktan kapalı.
//! Şifreleme yok: yalnızca güvenilen Wi-Fi'de; dışarıdan erişim için Tailscale/WireGuard (Seçenek B).

use crate::state::AppState;
use serde::Serialize;
use std::time::{Duration, Instant};
use tauri::Emitter;

/// Eşleşmiş telefon.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteDevice {
    pub id: String,
    pub name: String,
    pub token: String,
    pub created_at: i64,
    pub last_seen: i64,
}

const DEVICES_KEY: &str = "remote_devices";

pub fn load_devices(idx: &dizin_index::Index) -> Vec<RemoteDevice> {
    let mut v: Vec<RemoteDevice> = idx.get_meta(DEVICES_KEY).ok().flatten().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    // Geliştirme/test: sabit cihaz anahtarı
    if let Ok(t) = std::env::var("DIZIN_REMOTE_TOKEN")
        && !t.is_empty()
    {
        v.push(RemoteDevice { id: "dev".into(), name: "Geliştirme".into(), token: t, created_at: 0, last_seen: 0 });
    }
    v
}

pub fn save_devices(idx: &dizin_index::Index, devices: &[RemoteDevice]) -> anyhow::Result<()> {
    let keep: Vec<&RemoteDevice> = devices.iter().filter(|d| d.id != "dev").collect();
    idx.set_meta(DEVICES_KEY, &serde_json::to_string(&keep)?)
}

/// Süren eşleşme.
pub struct Pairing {
    pub code: String,
    pub name: String,
    pub started: Instant,
    pub attempts: u8,
}

const PAIR_TTL: Duration = Duration::from_secs(120);
const PAIR_MAX_ATTEMPTS: u8 = 5;

impl Pairing {
    pub fn expired(&self) -> bool {
        self.started.elapsed() > PAIR_TTL || self.attempts >= PAIR_MAX_ATTEMPTS
    }
    pub fn remaining_secs(&self) -> u64 {
        PAIR_TTL.saturating_sub(self.started.elapsed()).as_secs()
    }
}

fn six_digit_code() -> String {
    use rand::Rng;
    format!("{:06}", rand::thread_rng().gen_range(0..1_000_000u32))
}
use axum::{
    Router,
    body::Body,
    extract::{Path as AxPath, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{
        IntoResponse, Response,
        sse::{Event, KeepAlive, Sse},
    },
    routing::{get, post},
};
use futures::StreamExt;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use tauri::{AppHandle, Manager};

pub struct RemoteHandle {
    pub port: u16,
    /// QR'a gömülü gizli parça: portu bulan biri eşleşme bile başlatamasın (ekranda kod belirmesin). Servis her
    /// başladığında yenilenir; yalnızca `pair/start` ve `pair/complete` ister.
    pub qr_secret: String,
    shutdown: tokio::sync::oneshot::Sender<()>,
}

impl RemoteHandle {
    pub fn stop(self) {
        let _ = self.shutdown.send(());
    }
}

/// Uzaktan izin verilmeyen komutlar (masaüstü diyalogları / yıkıcı / ayar).
const DESKTOP_ONLY: &[&str] = &[
    "add_root",
    "remove_root",
    "set_settings",
    "db_cleanup",
    "models_download",
    "open_file",
    "reveal_file",
    "dupes_trash",
    "pause_indexing",
    "resume_indexing",
    "remote_revoke_device",
    "ai_restart",
];

#[derive(Clone)]
struct Ctx {
    app: AppHandle,
}

/// Yerel ağ IPv4 adresleri (loopback ve sanal arabirimler hariç).
pub fn lan_ips() -> Vec<String> {
    local_ip_address::list_afinet_netifas()
        .map(|v| {
            v.into_iter()
                .filter_map(|(name, ip)| match ip {
                    IpAddr::V4(a) if !a.is_loopback() && !a.is_link_local() && !name.starts_with("utun") && !name.starts_with("bridge") => Some(a.to_string()),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Servisi başlatır; port doluysa rastgele boş port.
pub async fn start(app: AppHandle, port: u16) -> anyhow::Result<RemoteHandle> {
    let ctx = Ctx { app: app.clone() };
    let router = Router::new()
        .route("/api/pair/start", post(pair_start))
        .route("/api/pair/complete", post(pair_complete))
        .route("/api/cmd/{name}", post(cmd))
        .route("/api/events", get(events))
        .route("/api/file", get(file))
        .route("/api/upload", post(upload))
        .route("/api/ping", get(|| async { "dizin" }))
        .route("/", get(asset_index))
        .route("/{*path}", get(asset))
        .with_state(ctx);
    let listener = match tokio::net::TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], port))).await {
        Ok(l) => l,
        Err(_) => tokio::net::TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], 0))).await?,
    };
    let port = listener.local_addr()?.port();
    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    tauri::async_runtime::spawn(async move {
        let _ = axum::serve(listener, router)
            .with_graceful_shutdown(async move {
                let _ = rx.await;
            })
            .await;
    });
    tracing::info!("telefon servisi açık: port {port}");
    let qr_secret: String = dizin_models::sidecar::random_key().chars().take(16).collect();
    Ok(RemoteHandle { port, qr_secret, shutdown: tx })
}

/// QR gizli parçası doğru mu? Servis kapalıysa hiçbir eşleşme kabul edilmez.
fn qr_ok(app: &AppHandle, qr: &str) -> bool {
    let st = app.state::<AppState>();
    let Ok(g) = st.remote.lock() else { return false };
    g.as_ref().is_some_and(|h| !qr.is_empty() && h.qr_secret == qr)
}

/// Cihaz anahtarı eşleşmiş cihazlardan birine ait mi?
fn authorized(ctx: &Ctx, headers: &HeaderMap, q: &HashMap<String, String>) -> bool {
    let bearer = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer ")).map(str::trim);
    let Some(tok) = bearer.or(q.get("token").map(String::as_str)) else { return false };
    if tok.is_empty() {
        return false;
    }
    let st = ctx.app.state::<AppState>();
    let Ok(idx) = st.reader.lock() else { return false };
    load_devices(&idx).iter().any(|d| d.token == tok)
}

fn json_err(status: StatusCode, msg: impl Into<String>) -> Response {
    (status, axum::Json(json!({ "error": msg.into() }))).into_response()
}

// ---------- eşleşme ----------

#[derive(Deserialize)]
struct PairStartBody {
    #[serde(default)]
    name: String,
    /// QR'daki gizli parça (`#pair=`)
    #[serde(default)]
    qr: String,
}

/// Telefon eşleşme ister: QR parçası doğruysa yeni 6 haneli kod üretilir ve bilgisayar ekranına düşer.
/// 10 sn içinde tekrar istenirse aynı kod. Yanlış/eksik QR parçası: 403, ekranda hiçbir şey belirmez.
async fn pair_start(State(ctx): State<Ctx>, body: String) -> Response {
    let st = ctx.app.state::<AppState>();
    let parsed = serde_json::from_str::<PairStartBody>(&body).unwrap_or(PairStartBody { name: String::new(), qr: String::new() });
    if !qr_ok(&ctx.app, &parsed.qr) {
        return json_err(StatusCode::FORBIDDEN, "QR kodu geçersiz; bilgisayardaki QR'ı yeniden okut");
    }
    let name = parsed.name;
    let name: String = name.chars().filter(|c| !c.is_control()).take(40).collect();
    let name = if name.trim().is_empty() { "Telefon".to_string() } else { name.trim().to_string() };
    let Ok(mut guard) = st.pairing.lock() else { return json_err(StatusCode::INTERNAL_SERVER_ERROR, "kilit") };
    let reuse = guard.as_ref().is_some_and(|p| !p.expired() && p.started.elapsed() < Duration::from_secs(10) && p.name == name);
    if !reuse {
        *guard = Some(Pairing { code: six_digit_code(), name: name.clone(), started: Instant::now(), attempts: 0 });
    }
    let p = guard.as_ref().expect("pairing");
    let expires_in = p.remaining_secs();
    let _ = ctx.app.emit("remote-pair", json!({ "code": p.code, "name": p.name, "expires_in": expires_in }));
    tracing::info!("telefon eşleşme isteği: {name}");
    axum::Json(json!({ "ok": true, "expires_in": expires_in, "name": name })).into_response()
}

#[derive(Deserialize)]
struct PairCompleteBody {
    code: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    qr: String,
}

/// Telefon kodu gönderir: doğruysa cihaz kaydı + anahtar döner; yanlışsa deneme sayılır (5'te kod düşer).
async fn pair_complete(State(ctx): State<Ctx>, body: String) -> Response {
    let st = ctx.app.state::<AppState>();
    let Ok(b) = serde_json::from_str::<PairCompleteBody>(&body) else { return json_err(StatusCode::BAD_REQUEST, "kod gerekli") };
    if !qr_ok(&ctx.app, &b.qr) {
        return json_err(StatusCode::FORBIDDEN, "QR kodu geçersiz; bilgisayardaki QR'ı yeniden okut");
    }
    let code: String = b.code.chars().filter(|c| c.is_ascii_digit()).collect();
    let result = {
        let Ok(mut guard) = st.pairing.lock() else { return json_err(StatusCode::INTERNAL_SERVER_ERROR, "kilit") };
        match guard.as_mut() {
            None => Err((StatusCode::GONE, "eşleşme başlatılmadı; sayfayı yenile".to_string())),
            Some(p) if p.started.elapsed() > PAIR_TTL => {
                *guard = None;
                Err((StatusCode::GONE, "kodun süresi doldu; sayfayı yenile".to_string()))
            }
            Some(p) if p.code == code => {
                let name = if b.name.trim().is_empty() { p.name.clone() } else { b.name.trim().chars().take(40).collect() };
                *guard = None;
                Ok(name)
            }
            Some(p) => {
                p.attempts += 1;
                let left = PAIR_MAX_ATTEMPTS.saturating_sub(p.attempts);
                if left == 0 {
                    *guard = None;
                    Err((StatusCode::UNAUTHORIZED, "5 yanlış deneme; sayfayı yenileyip yeni kod al".to_string()))
                } else {
                    Err((StatusCode::UNAUTHORIZED, format!("kod yanlış ({left} deneme kaldı)")))
                }
            }
        }
    };
    match result {
        Err((s, m)) => json_err(s, m),
        Ok(name) => {
            let token = dizin_models::sidecar::random_key();
            let id = dizin_models::sidecar::random_key().chars().take(12).collect::<String>();
            let now = dizin_index::now_ms();
            let dev = RemoteDevice { id: id.clone(), name: name.clone(), token: token.clone(), created_at: now, last_seen: now };
            {
                let Ok(idx) = st.reader.lock() else { return json_err(StatusCode::INTERNAL_SERVER_ERROR, "kilit") };
                let mut devices = load_devices(&idx);
                devices.push(dev);
                if let Err(e) = save_devices(&idx, &devices) {
                    return json_err(StatusCode::INTERNAL_SERVER_ERROR, format!("kayıt: {e:#}"));
                }
            }
            let _ = ctx.app.emit("remote-devices-changed", ());
            tracing::info!("telefon eşleşti: {name}");
            axum::Json(json!({ "token": token, "device_id": id, "name": name })).into_response()
        }
    }
}

// ---------- komut dispatch ----------

async fn cmd(State(ctx): State<Ctx>, AxPath(name): AxPath<String>, headers: HeaderMap, Query(q): Query<HashMap<String, String>>, body: String) -> Response {
    if !authorized(&ctx, &headers, &q) {
        return json_err(StatusCode::UNAUTHORIZED, "eşleşme anahtarı geçersiz");
    }
    if DESKTOP_ONLY.contains(&name.as_str()) {
        return json_err(StatusCode::FORBIDDEN, "bu işlem yalnızca bilgisayarda yapılabilir");
    }
    let args: Value = if body.trim().is_empty() {
        json!({})
    } else {
        match serde_json::from_str(&body) {
            Ok(v) => v,
            Err(e) => return json_err(StatusCode::BAD_REQUEST, format!("JSON: {e}")),
        }
    };
    match dispatch(&ctx.app, &name, args).await {
        Ok(v) => axum::Json(v).into_response(),
        Err((st, e)) => json_err(st, e),
    }
}

fn arg<T: serde::de::DeserializeOwned>(args: &Value, key: &str) -> Result<T, (StatusCode, String)> {
    serde_json::from_value(args.get(key).cloned().unwrap_or(Value::Null)).map_err(|e| (StatusCode::BAD_REQUEST, format!("{key}: {e}")))
}

fn ok<T: serde::Serialize>(r: Result<T, String>) -> Result<Value, (StatusCode, String)> {
    r.map(|v| serde_json::to_value(v).unwrap_or(Value::Null)).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}

/// Ad → aynı Tauri komut fonksiyonu. Yeni komut eklenince buraya da eklenir (aksi hâlde 404).
async fn dispatch(app: &AppHandle, name: &str, a: Value) -> Result<Value, (StatusCode, String)> {
    use crate::{commands as c, commands_chat as ch, commands_org as o};
    let st = app.state::<AppState>();
    Ok(match name {
        "get_app_state" => ok(c::get_app_state(app.clone(), st))?,
        "rescan" => ok(c::rescan(st, arg(&a, "root_id")?))?,
        "search" => ok(c::search(st, arg(&a, "query")?, arg(&a, "opts")?).await)?,
        "get_preview" => ok(c::get_preview(st, arg(&a, "file_id")?))?,
        "list_folder" => ok(c::list_folder(st, arg(&a, "root_id")?, arg(&a, "prefix")?))?,
        "label_counts" => ok(c::label_counts(st))?,
        "get_settings" => ok(c::get_settings(st))?,
        "models_status" => ok(c::models_status(st))?,
        "set_user_label" => ok(c::set_user_label(st, arg(&a, "file_id")?, arg(&a, "category")?))?,
        "chat_ask" => ok(ch::chat_ask(app.clone(), st, arg(&a, "request_id")?, arg(&a, "question")?, arg(&a, "history")?, arg(&a, "file_id")?, arg(&a, "thread_id")?).await)?,
        "chat_cancel" => ok(ch::chat_cancel(arg(&a, "request_id")?))?,
        "chat_threads" => ok(ch::chat_threads(st))?,
        "chat_thread_messages" => ok(ch::chat_thread_messages(st, arg(&a, "thread_id")?))?,
        "chat_thread_delete" => ok(ch::chat_thread_delete(st, arg(&a, "thread_id")?))?,
        "organize_propose" => ok(o::organize_propose(app.clone(), st, arg(&a, "root_id")?, arg(&a, "prefix")?, arg(&a, "min_cluster_size")?).await)?,
        "organize_plan" => ok(o::organize_plan(st, arg(&a, "selections")?))?,
        "organize_apply" => ok(o::organize_apply(app.clone(), st, arg(&a, "selections")?))?,
        "clusters_list" => ok(o::clusters_list(st, arg(&a, "root_id")?, arg(&a, "cluster_state")?))?,
        "cluster_update" => ok(o::cluster_update(st, arg(&a, "cluster_id")?, arg(&a, "name")?, arg(&a, "suggested_folder")?))?,
        "cluster_set_state" => ok(o::cluster_set_state(st, arg(&a, "cluster_id")?, arg(&a, "cluster_state")?))?,
        "cluster_remove_member" => ok(o::cluster_remove_member(st, arg(&a, "cluster_id")?, arg(&a, "file_id")?))?,
        "cluster_members" => ok(o::cluster_members(st, arg(&a, "cluster_id")?))?,
        "dupes_find" => ok(o::dupes_find(app.clone(), st, arg(&a, "root_id")?, arg(&a, "near")?).await)?,
        "undo_list" => ok(o::undo_list(st, arg(&a, "limit")?))?,
        "undo_apply" => ok(o::undo_apply(app.clone(), st, arg(&a, "batch_id")?))?,
        "remote_status" => ok(c::remote_status(st))?,
        _ => return Err((StatusCode::NOT_FOUND, format!("bilinmeyen komut: {name}"))),
    })
}

// ---------- olaylar (SSE) ----------

async fn events(State(ctx): State<Ctx>, headers: HeaderMap, Query(q): Query<HashMap<String, String>>) -> Response {
    if !authorized(&ctx, &headers, &q) {
        return json_err(StatusCode::UNAUTHORIZED, "eşleşme anahtarı geçersiz");
    }
    let rx = ctx.app.state::<AppState>().event_bus.subscribe();
    let stream = tokio_stream::wrappers::BroadcastStream::new(rx).filter_map(|r| async move {
        match r {
            Ok((event, payload)) => Some(Ok::<Event, std::convert::Infallible>(
                Event::default().data(json!({ "event": event, "payload": serde_json::from_str::<Value>(&payload).unwrap_or(Value::Null) }).to_string()),
            )),
            Err(_) => None, // gecikme: atlanan olaylar
        }
    });
    Sse::new(stream).keep_alive(KeepAlive::default()).into_response()
}

// ---------- dosyalar ----------

fn under_root(app: &AppHandle, p: &std::path::Path) -> bool {
    let st = app.state::<AppState>();
    let Ok(idx) = st.reader.lock() else { return false };
    let Ok(roots) = idx.roots() else { return false };
    let canon = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    roots.iter().any(|r| canon.starts_with(&r.path))
}

#[derive(Deserialize)]
struct FileQuery {
    path: String,
    #[serde(default)]
    download: Option<String>,
    #[serde(default)]
    token: Option<String>,
}

async fn file(State(ctx): State<Ctx>, headers: HeaderMap, Query(fq): Query<FileQuery>) -> Response {
    let mut q = HashMap::new();
    if let Some(t) = &fq.token {
        q.insert("token".to_string(), t.clone());
    }
    if !authorized(&ctx, &headers, &q) {
        return json_err(StatusCode::UNAUTHORIZED, "eşleşme anahtarı geçersiz");
    }
    let p = PathBuf::from(&fq.path);
    if !p.is_file() || !under_root(&ctx.app, &p) {
        return json_err(StatusCode::NOT_FOUND, "dosya yok ya da kök dışında");
    }
    let Ok(meta) = std::fs::metadata(&p) else { return json_err(StatusCode::NOT_FOUND, "dosya okunamadı") };
    if meta.len() > 512 * 1024 * 1024 {
        return json_err(StatusCode::PAYLOAD_TOO_LARGE, "dosya 512 MB'tan büyük");
    }
    let Ok(f) = tokio::fs::File::open(&p).await else { return json_err(StatusCode::NOT_FOUND, "dosya açılamadı") };
    let stream = tokio_stream::wrappers::ReceiverStream::new(spawn_reader(f));
    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "dosya".into());
    let mut resp = Response::builder().status(StatusCode::OK).header(header::CONTENT_TYPE, mime_of(&name)).header(header::CONTENT_LENGTH, meta.len());
    if fq.download.is_some() {
        resp = resp.header(header::CONTENT_DISPOSITION, format!("attachment; filename*=UTF-8''{}", urlencode(&name)));
    }
    resp.body(Body::from_stream(stream)).unwrap_or_else(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "yanıt"))
}

/// Dosyayı 256 KB parçalarla kanala okur (bellek dostu).
fn spawn_reader(mut f: tokio::fs::File) -> tokio::sync::mpsc::Receiver<Result<axum::body::Bytes, std::io::Error>> {
    use tokio::io::AsyncReadExt;
    let (tx, rx) = tokio::sync::mpsc::channel(4);
    tauri::async_runtime::spawn(async move {
        let mut buf = vec![0u8; 256 * 1024];
        loop {
            match f.read(&mut buf).await {
                Ok(0) => break,
                Ok(n) => {
                    if tx.send(Ok(axum::body::Bytes::copy_from_slice(&buf[..n]))).await.is_err() {
                        break;
                    }
                }
                Err(e) => {
                    let _ = tx.send(Err(e)).await;
                    break;
                }
            }
        }
    });
    rx
}

fn urlencode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b == b'.' || b == b'-' || b == b'_' { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn mime_of(name: &str) -> &'static str {
    match name.rsplit('.').next().map(|e| e.to_ascii_lowercase()).as_deref() {
        Some("pdf") => "application/pdf",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("svg") => "image/svg+xml",
        Some("heic") => "image/heic",
        Some("txt" | "md" | "csv") => "text/plain; charset=utf-8",
        Some("html") => "text/html; charset=utf-8",
        Some("json") => "application/json",
        Some("mp4") => "video/mp4",
        Some("mp3") => "audio/mpeg",
        Some("docx") => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        Some("xlsx") => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        Some("pptx") => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        _ => "application/octet-stream",
    }
}

// ---------- yükleme (telefondan belge / fotoğraf) ----------

#[derive(Deserialize)]
struct UploadQuery {
    name: String,
    #[serde(default)]
    token: Option<String>,
}

/// İlk kökün altına `Dizin Telefondan/` klasörüne yazar; izleyici indeksler (görselse OCR).
async fn upload(State(ctx): State<Ctx>, headers: HeaderMap, Query(uq): Query<UploadQuery>, body: axum::body::Bytes) -> Response {
    let mut q = HashMap::new();
    if let Some(t) = &uq.token {
        q.insert("token".to_string(), t.clone());
    }
    if !authorized(&ctx, &headers, &q) {
        return json_err(StatusCode::UNAUTHORIZED, "eşleşme anahtarı geçersiz");
    }
    if body.len() > 100 * 1024 * 1024 {
        return json_err(StatusCode::PAYLOAD_TOO_LARGE, "100 MB üstü");
    }
    let root = {
        let st = ctx.app.state::<AppState>();
        let Ok(idx) = st.reader.lock() else { return json_err(StatusCode::INTERNAL_SERVER_ERROR, "kilit") };
        idx.roots().ok().and_then(|r| r.into_iter().next()).map(|r| PathBuf::from(r.path))
    };
    let Some(root) = root else { return json_err(StatusCode::BAD_REQUEST, "önce bilgisayarda bir kök klasör ekle") };
    let safe: String = uq.name.chars().filter(|c| !matches!(c, '/' | '\\' | ':' | '\0')).collect::<String>().trim().to_string();
    if safe.is_empty() || safe.starts_with('.') {
        return json_err(StatusCode::BAD_REQUEST, "dosya adı geçersiz");
    }
    let dir = root.join("Dizin Telefondan");
    if let Err(e) = tokio::fs::create_dir_all(&dir).await {
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, format!("klasör: {e}"));
    }
    let mut target = dir.join(&safe);
    let mut n = 2;
    while target.exists() {
        let (stem, ext) = safe.rsplit_once('.').map(|(s, e)| (s.to_string(), format!(".{e}"))).unwrap_or((safe.clone(), String::new()));
        target = dir.join(format!("{stem} ({n}){ext}"));
        n += 1;
    }
    if let Err(e) = tokio::fs::write(&target, &body).await {
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, format!("yazma: {e}"));
    }
    axum::Json(json!({ "path": target.to_string_lossy(), "bytes": body.len() })).into_response()
}

// ---------- arayüz dosyaları ----------

async fn asset_index(State(ctx): State<Ctx>) -> Response {
    serve_asset(&ctx.app, "index.html").await
}

async fn asset(State(ctx): State<Ctx>, AxPath(path): AxPath<String>) -> Response {
    serve_asset(&ctx.app, &path).await
}

/// Paketlenmiş arayüz (`dist/`) Tauri'ye gömülüdür; geliştirmede (`tauri dev`) gömülü kopya bayat olabileceğinden önce
/// Vite sunucusuna (devUrl) vekâlet edilir.
async fn serve_asset(app: &AppHandle, path: &str) -> Response {
    let p = if path.is_empty() { "index.html".to_string() } else { path.trim_start_matches('/').to_string() };
    if !tauri::is_dev()
        && let Some(asset) = app.asset_resolver().get(format!("/{p}")).or_else(|| app.asset_resolver().get("/index.html".to_string()))
    {
        return ([(header::CONTENT_TYPE, asset.mime_type().to_string())], asset.bytes().to_vec()).into_response();
    }
    // Geliştirme: Vite
    if let Some(dev) = app.config().build.dev_url.as_ref() {
        let base = dev.as_str().trim_end_matches('/').to_string();
        if let Ok(r) = reqwest::get(format!("{base}/{p}")).await {
            let ct = r.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("text/html").to_string();
            let status = r.status();
            if let Ok(b) = r.bytes().await {
                if status.is_success() {
                    return ([(header::CONTENT_TYPE, ct)], b.to_vec()).into_response();
                }
                if let Ok(r2) = reqwest::get(format!("{base}/index.html")).await
                    && let Ok(b2) = r2.bytes().await
                {
                    return ([(header::CONTENT_TYPE, "text/html".to_string())], b2.to_vec()).into_response();
                }
            }
        }
    }
    StatusCode::NOT_FOUND.into_response()
}
