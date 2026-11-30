//! Sohbet: soru → hibrit arama (kaynaklar) → yerel LLM akışlı yanıt, kaynak numaralı. Model dosya sistemine dokunmaz;
//! yalnızca bulunan alıntılara dayanır. Özet modu: tek dosyanın çıkarılmış metni (≤ 4.000 karakter).
//! Akış: `chat-token { request_id, delta }` olayları; `chat_cancel(request_id)` keser.

use crate::commands::{CmdResult, Hit, err};
use crate::state::AppState;
use dizin_ai::ChatMessage;
use dizin_core::text::{tr_fold, truncate_chars};
use dizin_index::SearchOptions;
use dizin_search::HybridWeights;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use tauri::{AppHandle, Emitter, State};

/// Bağlam bütçesi: sidecar `parallel = 2` olduğundan Qwen3.5-2B'nin 8.192'lik bağlamı slot başına 4.096 token.
/// Türkçe metin bu tokenizer'da ~1,8 karakter/token (0.2.0'da 6×900 karakter kaynak + geçmiş 4.429 token'a çıkıp
/// "exceeds the available context size" verdi). Bütçe: prompt ≤ ~3.100 token ≈ 5.600 karakter, yanıt için 700 token kalır.
const CTX_PER_SLOT_TOKENS: usize = 4096;
const OUT_TOKENS: u32 = 700;
const CHARS_PER_TOKEN: f32 = 1.8;
const SOURCES: usize = 5;
const SOURCE_CHARS: usize = 650;
const SUMMARY_CHARS: usize = 3600;
const HISTORY_TURNS: usize = 4;
const HISTORY_USER_CHARS: usize = 200;
const HISTORY_ASSISTANT_CHARS: usize = 320;
const QUESTION_CHARS: usize = 400;

/// Prompt karakter bütçesi (sistem + geçmiş + kaynaklar + soru).
fn prompt_budget_chars() -> usize {
    ((CTX_PER_SLOT_TOKENS - OUT_TOKENS as usize - 120) as f32 * CHARS_PER_TOKEN) as usize
}

fn est_tokens(messages: &[ChatMessage]) -> usize {
    let chars: usize = messages.iter().map(|m| m.content.chars().count() + 8).sum();
    (chars as f32 / CHARS_PER_TOKEN) as usize
}
/// Uzun belge: en çok 12 bölüm × 3.000 karakter (~12 sayfa); bölüm başına ~2 sn.
const LONG_CHUNK_CHARS: usize = 2600;
const LONG_MAX_CHUNKS: usize = 12;

#[derive(Debug, Clone, Deserialize)]
pub struct ChatTurn {
    pub role: String, // user | assistant
    pub text: String,
}

#[derive(Serialize)]
pub struct ChatAnswer {
    pub answer: String,
    pub sources: Vec<Hit>,
    pub mode: String, // answer | summary | no_ai
    pub ms: u128,
    /// Mesajların yazıldığı konu (yeni açıldıysa yeni kimlik)
    pub thread_id: i64,
    /// Uzun belgede okunan bölüm sayısı (0 = kısa yol)
    pub chunks: usize,
}

#[derive(Clone, Serialize)]
pub struct ChatProgress {
    pub request_id: u64,
    pub step: usize,
    pub total: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChatToken {
    pub request_id: u64,
    pub delta: String,
}

/// Son iptal edilen istek kimliği (tek sohbet penceresi; eşzamanlı istek yok).
static CANCELLED: AtomicU64 = AtomicU64::new(0);

const SYSTEM: &str = "Sen Dizin'in yerel dosya asistanısın. Kullanıcının bilgisayarındaki dosyalardan alınmış KAYNAKLAR verilir. \
Yalnızca bu kaynaklara dayanarak Türkçe, kısa ve net yanıt ver. Her bilgiyi hangi kaynaktan aldığını köşeli parantezle belirt, örn. [1] veya [2][3]. \
Kaynaklarda olmayan bilgiyi uydurma; bulamazsan 'Bu bilgiyi dosyalarda bulamadım' de ve en yakın dosyaları söyle. \
Dosya adlarını aynen yaz. Markdown başlık, kalın (**) veya tablo kullanma; gerekirse '-' ile kısa madde işaretleri kullan.";

const SYSTEM_SUMMARY: &str = "Sen Dizin'in yerel dosya asistanısın. Verilen belge metnini Türkçe özetle: önce bir cümlelik ne olduğu, sonra 3–6 madde \
ana noktalar (tarih, taraf, tutar, karar gibi somut bilgiler). Metinde olmayan şeyi ekleme. Markdown başlık veya kalın (**) kullanma; maddeler '-' ile.";

#[tauri::command(rename_all = "snake_case")]
pub fn chat_cancel(request_id: u64) -> CmdResult<()> {
    CANCELLED.store(request_id, Ordering::Relaxed);
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn chat_ask(app: AppHandle, state: State<'_, AppState>, request_id: u64, question: String, history: Vec<ChatTurn>, file_id: Option<i64>, thread_id: Option<i64>) -> CmdResult<ChatAnswer> {
    let t0 = std::time::Instant::now();
    let question = question.trim().to_string();
    if question.is_empty() && file_id.is_none() {
        return Err("soru boş".into());
    }
    if !state.ai.available() {
        return Ok(ChatAnswer { answer: String::new(), sources: vec![], mode: "no_ai".into(), ms: 0, thread_id: thread_id.unwrap_or(0), chunks: 0 });
    }
    let client = state.ai.client().await.map_err(err)?;
    let cancelled = || CANCELLED.load(Ordering::Relaxed) == request_id;

    // ---- Uzun belge yolu: özet ya da belgeye soru, metin uzunsa bölüm bölüm ----
    if let Some(fid) = file_id {
        let (name, abs, short_len, page_count) = {
            let idx = state.reader.lock().map_err(err)?;
            let file = idx.get_file(fid).map_err(err)?.ok_or("dosya yok")?;
            let (_, text) = idx.get_content(fid).map_err(err)?.unwrap_or((None, None));
            let pc: Option<i64> = idx.conn().query_row("SELECT page_count FROM content WHERE file_id = ?1", [fid], |r| r.get(0)).ok().flatten();
            (file.name.clone(), file.abs_path(), text.map(|t| t.chars().count()).unwrap_or(0), pc.unwrap_or(0))
        };
        let is_long = short_len >= SUMMARY_CHARS - 200 || page_count > 6;
        if is_long {
            let full = tokio::task::spawn_blocking(move || dizin_extract::extract_long(&abs, LONG_CHUNK_CHARS * LONG_MAX_CHUNKS)).await.map_err(err)?;
            let text = full.text;
            if text.chars().count() > SUMMARY_CHARS {
                let chunks: Vec<String> = chunk_text(&text, LONG_CHUNK_CHARS).into_iter().take(LONG_MAX_CHUNKS).collect();
                let total = chunks.len();
                let mut notes: Vec<String> = Vec::with_capacity(total);
                let quiet = AtomicBool::new(false);
                for (i, chunk) in chunks.iter().enumerate() {
                    if cancelled() {
                        break;
                    }
                    let _ = app.emit("chat-progress", ChatProgress { request_id, step: i + 1, total });
                    let user = if question.is_empty() {
                        format!("Belge: {name} — bölüm {}/{total}\n\n{chunk}\n\nBu bölümün ana noktalarını 2–4 kısa maddeyle yaz (tarih, taraf, tutar, karar gibi somut bilgiler). Bölümde olmayan şeyi ekleme.", i + 1)
                    } else {
                        format!("Belge: {name} — bölüm {}/{total}\n\n{chunk}\n\nSORU: {question}\nBu bölümde soruyla ilgili bilgi varsa 1–3 maddeyle aynen aktar; yoksa yalnızca 'ilgili bilgi yok' yaz.", i + 1)
                    };
                    let msgs = vec![ChatMessage { role: "system".into(), content: SYSTEM_SUMMARY.into() }, ChatMessage { role: "user".into(), content: user }];
                    let note = client.chat_stream(&msgs, 220, 0.2, &quiet, |_| {}).await.map_err(err)?;
                    notes.push(format!("[bölüm {}] {}", i + 1, note.trim()));
                }
                let joined = notes.join("\n");
                let user = if question.is_empty() {
                    format!("Belge: {name} ({total} bölüm okundu). Bölüm notları:\n{joined}\n\nBu notlardan belgenin bütününü özetle: önce bir cümle ne olduğu, sonra 4–8 madde ana noktalar. Bölüm numarası verme.")
                } else {
                    format!("Belge: {name} ({total} bölüm okundu). Bölüm notları:\n{joined}\n\nSORU: {question}\nNotlara dayanarak yanıtla; notlarda yoksa 'Belgede bu bilgiyi bulamadım' de.")
                };
                let messages = vec![ChatMessage { role: "system".into(), content: SYSTEM_SUMMARY.into() }, ChatMessage { role: "user".into(), content: user }];
                let answer = stream_answer(&app, &client, request_id, &messages).await?;
                let tid = persist(&state, thread_id, &question, &name, &answer, None, Some(fid))?;
                return Ok(ChatAnswer { answer, sources: vec![], mode: "summary".into(), ms: t0.elapsed().as_millis(), thread_id: tid, chunks: total });
            }
        }
    }

    // ---- Kaynaklar ----
    let (messages, sources, mode) = if let Some(fid) = file_id {
        // Özet modu: tek dosya
        let (name, text) = {
            let idx = state.reader.lock().map_err(err)?;
            let file = idx.get_file(fid).map_err(err)?.ok_or("dosya yok")?;
            let (title, text) = idx.get_content(fid).map_err(err)?.unwrap_or((None, None));
            let text = text.unwrap_or_default();
            let head = title.filter(|t| !t.trim().is_empty()).map(|t| format!("{t}\n")).unwrap_or_default();
            (file.name.clone(), format!("{head}{}", truncate_chars(&text, SUMMARY_CHARS)))
        };
        if text.trim().is_empty() {
            return Ok(ChatAnswer { answer: "Bu dosyanın metni çıkarılamamış (görsel, şifreli PDF ya da desteklenmeyen tür); özetleyemiyorum.".into(), sources: vec![], mode: "summary".into(), ms: t0.elapsed().as_millis(), thread_id: thread_id.unwrap_or(0), chunks: 0 });
        }
        let ask = if question.is_empty() { format!("Belge: {name}\n\n{text}") } else { format!("Belge: {name}\n\n{text}\n\nSoru: {question}") };
        (vec![ChatMessage { role: "system".into(), content: SYSTEM_SUMMARY.into() }, ChatMessage { role: "user".into(), content: ask }], vec![], "summary")
    } else if let Some(intent) = detect_intent(&question) {
        // İşlem modu (0.3.0): "haziran faturalarının toplamı ne?", "kaç fatura var", "listele" → belirleyici hesap.
        // Küçük model toplama yapamaz; her belgeden JSON şema ile olgu çıkarılır (bir kez, önbellek), hesap Rust'ta.
        let (answer, sources) = run_operation(&app, &state, &client, request_id, &question, intent).await?;
        let tid = persist(&state, thread_id, &question, &question, &answer, if sources.is_empty() { None } else { serde_json::to_string(&sources).ok() }.as_deref(), None)?;
        return Ok(ChatAnswer { answer, sources, mode: "answer".into(), ms: t0.elapsed().as_millis(), thread_id: tid, chunks: 0 });
    } else {
        // Soru modu: hibrit arama → kaynaklar
        let today = chrono::Local::now().date_naive();
        let parsed = dizin_search::parse_query(&question, today);
        let qv = if parsed.text.trim().is_empty() { None } else { client.embed_query(&parsed.text).await.ok() };
        let hits: Vec<Hit> = {
            let idx = state.reader.lock().map_err(err)?;
            let mut filters = parsed.filters.clone();
            filters.categories = parsed.category_hints.iter().filter(|c| idx.labels_count(c).unwrap_or(0) > 0).cloned().collect();
            let text = if parsed.text.trim().is_empty() { question.clone() } else { parsed.text.clone() };
            let opts = SearchOptions { prefix_last: false, or_fallback: true };
            dizin_search::search_hybrid(&idx, &text, qv.as_deref(), &filters, SOURCES, &HybridWeights::default(), &opts)
                .map_err(err)?
                .into_iter()
                .map(|h| crate::commands::hit_from(&idx, h))
                .collect()
        };
        let block = build_block(&state, &hits)?;
        let question_short = truncate_chars(&question, QUESTION_CHARS).to_string();
        let mut history_msgs: Vec<ChatMessage> = history
            .iter()
            .rev()
            .take(HISTORY_TURNS)
            .rev()
            .map(|turn| {
                let assistant = turn.role == "assistant";
                let text = strip_markdown(&turn.text);
                ChatMessage { role: if assistant { "assistant" } else { "user" }.into(), content: truncate_chars(&text, if assistant { HISTORY_ASSISTANT_CHARS } else { HISTORY_USER_CHARS }).to_string() }
            })
            .collect();
        // Bütçeye sığdır: önce kaynaklar sondan düşer, sonra geçmiş
        let mut hits = hits;
        let mut block = block;
        let budget = prompt_budget_chars();
        let mut total = SYSTEM.chars().count() + history_msgs.iter().map(|m| m.content.chars().count()).sum::<usize>() + block.chars().count() + question_short.chars().count() + 40;
        while total > budget && (hits.len() > 2 || !history_msgs.is_empty()) {
            if hits.len() > 2 {
                hits.pop();
                block = build_block(&state, &hits)?;
            } else {
                history_msgs.clear();
            }
            total = SYSTEM.chars().count() + history_msgs.iter().map(|m| m.content.chars().count()).sum::<usize>() + block.chars().count() + question_short.chars().count() + 40;
        }
        let mut messages = vec![ChatMessage { role: "system".into(), content: SYSTEM.into() }];
        messages.extend(history_msgs);
        let user = if hits.is_empty() {
            format!("KAYNAKLAR: (arama sonuç vermedi)\n\nSORU: {question_short}")
        } else {
            format!("KAYNAKLAR:\n{block}SORU: {question_short}")
        };
        messages.push(ChatMessage { role: "user".into(), content: user });
        tracing::debug!("sohbet prompt ≈ {} token, {} kaynak", est_tokens(&messages), hits.len());
        (messages, hits, "answer")
    };

    // ---- Akışlı yanıt + geçmişe yaz ----
    let answer = stream_answer(&app, &client, request_id, &messages).await?;
    let user_text = if let Some(fid) = file_id {
        let idx = state.reader.lock().map_err(err)?;
        let name = idx.get_file(fid).ok().flatten().map(|f| f.name).unwrap_or_default();
        if question.is_empty() { format!("Özetle: {name}") } else { format!("{question} ({name})") }
    } else {
        question.clone()
    };
    let sources_json = if sources.is_empty() { None } else { serde_json::to_string(&sources).ok() };
    let tid = persist(&state, thread_id, &user_text, &user_text, &answer, sources_json.as_deref(), file_id)?;
    Ok(ChatAnswer { answer, sources, mode: mode.into(), ms: t0.elapsed().as_millis(), thread_id: tid, chunks: 0 })
}

/// Kaynak bloğu: "[n] ad — klasör — başlık\n alıntı".
fn build_block(state: &State<'_, AppState>, hits: &[Hit]) -> CmdResult<String> {
    let idx = state.reader.lock().map_err(err)?;
    let mut block = String::new();
    for (i, h) in hits.iter().enumerate() {
        let (title, text) = idx.get_content(h.file.id).ok().flatten().unwrap_or((None, None));
        let folder = h.file.rel_path.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_default();
        let excerpt = text.as_deref().map(|t| truncate_chars(t, SOURCE_CHARS).to_string()).or_else(|| h.snippet.clone()).unwrap_or_default();
        block.push_str(&format!("[{}] {}{}{}\n{}\n\n", i + 1, h.file.name, if folder.is_empty() { String::new() } else { format!(" — {folder}") }, title.filter(|t| !t.trim().is_empty() && t != &h.file.name).map(|t| format!(" — {t}")).unwrap_or_default(), excerpt.replace('\n', " ")));
    }
    Ok(block)
}

/// Geçmişe girerken markdown süsleri ve kaynak numaraları düşer (token tasarrufu).
fn strip_markdown(t: &str) -> String {
    t.replace("**", "").replace("\n- ", "\n").replace("\n\n", "\n")
}

/// Akışlı yanıt: her delta `chat-token`; `chat_cancel` gelirse kesilir. Bağlam aşımında (tahmin tutmadıysa) bir kez
/// geçmişsiz ve yarı kaynakla yeniden denenir.
async fn stream_answer(app: &AppHandle, client: &dizin_ai::AiClient, request_id: u64, messages: &[ChatMessage]) -> CmdResult<String> {
    let cancel = AtomicBool::new(false);
    let app2 = app.clone();
    let run = |msgs: Vec<ChatMessage>| {
        let app3 = app2.clone();
        let cancel = &cancel;
        async move {
            client
                .chat_stream(&msgs, OUT_TOKENS, 0.3, cancel, |delta| {
                    if CANCELLED.load(Ordering::Relaxed) == request_id {
                        cancel.store(true, Ordering::Relaxed);
                        return;
                    }
                    let _ = app3.emit("chat-token", ChatToken { request_id, delta: delta.to_string() });
                })
                .await
        }
    };
    match run(messages.to_vec()).await {
        Ok(a) => Ok(a),
        Err(e) if format!("{e:#}").contains("exceed") => {
            tracing::warn!("sohbet bağlam aşımı, kısaltılarak yeniden deneniyor: {}", truncate_chars(&format!("{e:#}"), 160));
            // Sistem + son kullanıcı mesajı (kaynak bloğu yarıya)
            let system = messages.first().cloned();
            let last = messages.last().cloned();
            let mut msgs = Vec::new();
            if let Some(sy) = system {
                msgs.push(sy);
            }
            if let Some(mut u) = last {
                let n = u.content.chars().count();
                if n > 2500 {
                    let (head, tail) = (truncate_chars(&u.content, 1400).to_string(), u.content.rsplit("SORU:").next().map(|q| format!("\nSORU:{q}")).unwrap_or_default());
                    u.content = format!("{head}\n…\n{tail}");
                }
                msgs.push(u);
            }
            run(msgs).await.map_err(err)
        }
        Err(e) => Err(err(e)),
    }
}

/// Konu yoksa açar (başlık = kullanıcı metninin başı), kullanıcı + asistan mesajlarını yazar; konu kimliği döner.
fn persist(state: &State<'_, AppState>, thread_id: Option<i64>, title_src: &str, user_text: &str, answer: &str, sources_json: Option<&str>, file_id: Option<i64>) -> CmdResult<i64> {
    let idx = state.reader.lock().map_err(err)?;
    let tid = match thread_id {
        Some(t) => t,
        None => idx.chat_thread_create(if title_src.trim().is_empty() { "Sohbet" } else { title_src }).map_err(err)?,
    };
    idx.chat_message_add(tid, "user", user_text, None, file_id).map_err(err)?;
    if !answer.trim().is_empty() {
        idx.chat_message_add(tid, "assistant", answer, sources_json, file_id).map_err(err)?;
    }
    Ok(tid)
}

/// Metni karakter sınırında, paragraf/satır sonlarını gözeterek böler.
fn chunk_text(text: &str, max: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for para in text.split(['\n', '\u{c}']) {
        let p = para.trim();
        if p.is_empty() {
            continue;
        }
        if cur.chars().count() + p.chars().count() + 1 > max && !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
        if p.chars().count() > max {
            // Çok uzun tek paragraf: karakter sınırından böl
            let chars: Vec<char> = p.chars().collect();
            for piece in chars.chunks(max) {
                out.push(piece.iter().collect());
            }
            continue;
        }
        if !cur.is_empty() {
            cur.push('\n');
        }
        cur.push_str(p);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

#[tauri::command(rename_all = "snake_case")]
pub fn chat_threads(state: State<'_, AppState>) -> CmdResult<Vec<dizin_index::ChatThread>> {
    state.reader.lock().map_err(err)?.chat_threads(50).map_err(err)
}

#[tauri::command(rename_all = "snake_case")]
pub fn chat_thread_messages(state: State<'_, AppState>, thread_id: i64) -> CmdResult<Vec<dizin_index::ChatMessageRow>> {
    state.reader.lock().map_err(err)?.chat_messages(thread_id).map_err(err)
}

#[tauri::command(rename_all = "snake_case")]
pub fn chat_thread_delete(state: State<'_, AppState>, thread_id: i64) -> CmdResult<()> {
    state.reader.lock().map_err(err)?.chat_thread_delete(thread_id).map_err(err)
}

// ---------- İşlem modu ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Intent {
    Sum,
    Count,
    List,
    Max,
    Min,
}

/// Kural tabanlı niyet: toplam / sayı / liste / en büyük / en küçük. Eşleşmezse soru modu.
fn detect_intent(q: &str) -> Option<Intent> {
    let f = tr_fold(q);
    let has = |pats: &[&str]| pats.iter().any(|p| f.contains(p));
    if has(&["en buyuk", "en yuksek", "en pahali", "en cok tutan", "en fazla"]) {
        return Some(Intent::Max);
    }
    if has(&["en kucuk", "en dusuk", "en ucuz", "en az tutan"]) {
        return Some(Intent::Min);
    }
    if has(&["toplam", "topla", "ne kadar tuttu", "ne kadar odedim", "ne kadar odendi", "kac tl", "kac lira", "tutari ne", "harcadim", "harcama"]) {
        return Some(Intent::Sum);
    }
    if has(&["kac tane", "kac adet", "kac dosya", "kac fatura", "kac belge", "sayisi", "kac dekont"]) {
        return Some(Intent::Count);
    }
    if has(&["listele", "hangileri", "hangi dosyalar", "neler var", "goster", "sirala", "dok"]) {
        return Some(Intent::List);
    }
    None
}

fn is_invoice_question(q: &str) -> bool {
    let f = tr_fold(q);
    ["fatura", "dekont", "makbuz", "odeme", "harcama", "gider", "abonelik"].iter().any(|w| f.contains(w))
}

/// Türkçe para biçimi: 1234.5 → "1.234,50 TL".
fn fmt_money(v: f64, cur: &str) -> String {
    let neg = v < 0.0;
    let v = v.abs();
    let whole = v.trunc() as i64;
    let frac = ((v - v.trunc()) * 100.0).round() as i64;
    let mut digits = whole.to_string();
    let mut out = String::new();
    while digits.len() > 3 {
        let tail = digits.split_off(digits.len() - 3);
        out = format!(".{tail}{out}");
    }
    format!("{}{digits}{out},{frac:02} {}", if neg { "-" } else { "" }, if cur.is_empty() { "TL" } else { cur })
}

fn ms_to_date(ms: i64) -> Option<chrono::NaiveDate> {
    use chrono::TimeZone;
    chrono::Local.timestamp_millis_opt(ms).single().map(|d| d.date_naive())
}

struct InvoiceRow {
    hit: Hit,
    facts: dizin_ai::InvoiceFacts,
    date: Option<chrono::NaiveDate>,
}

/// Belirleyici işlem: aday belgeler → (önbellekli) LLM olgu çıkarımı → tarih süzgeci → hesap → metin.
async fn run_operation(app: &AppHandle, state: &State<'_, AppState>, client: &dizin_ai::AiClient, request_id: u64, question: &str, intent: Intent) -> CmdResult<(String, Vec<Hit>)> {
    let today = chrono::Local::now().date_naive();
    let parsed = dizin_search::parse_query(question, today);
    let range = (parsed.filters.modified_after_ms.and_then(ms_to_date), parsed.filters.modified_before_ms.and_then(ms_to_date));
    let range_label = parsed.chips.iter().find(|c| c.kind == dizin_search::ChipKind::Category || c.kind == dizin_search::ChipKind::Date).map(|_| parsed.chips.iter().filter(|c| c.kind == dizin_search::ChipKind::Date).map(|c| c.label.clone()).collect::<Vec<_>>().join(" ")).unwrap_or_default();
    let invoice_mode = is_invoice_question(question) || parsed.category_hints.iter().any(|c| c == "fatura_dekont");

    // Aday dosyalar: fatura modunda tarih süzgeci belge tarihine göre SONRA uygulanır (dosya tarihi ≠ fatura tarihi)
    let mut filters = parsed.filters.clone();
    if invoice_mode {
        filters.modified_after_ms = None;
        filters.modified_before_ms = None;
    }
    let text = if invoice_mode { String::new() } else if parsed.text.trim().is_empty() { question.to_string() } else { parsed.text.clone() };
    let mut hits: Vec<Hit> = {
        let idx = state.reader.lock().map_err(err)?;
        let has_labels = idx.labels_count("fatura_dekont").unwrap_or(0) > 0;
        if invoice_mode && has_labels {
            filters.categories = vec!["fatura_dekont".into()];
        } else if invoice_mode {
            filters.categories.clear();
        } else {
            filters.categories = parsed.category_hints.iter().filter(|c| idx.labels_count(c).unwrap_or(0) > 0).cloned().collect();
        }
        let opts = SearchOptions { prefix_last: false, or_fallback: true };
        let q = if invoice_mode && filters.categories.is_empty() { "fatura".to_string() } else { text.clone() };
        dizin_search::search_hybrid(&idx, &q, None, &filters, 60, &HybridWeights::default(), &opts).map_err(err)?.into_iter().map(|h| crate::commands::hit_from(&idx, h)).collect()
    };

    if !invoice_mode {
        // Liste / sayı: arama sonuçları (tarih süzgeci dosya tarihine göre zaten uygulandı)
        hits.truncate(30);
        let n = hits.len();
        let mut lines = Vec::new();
        for (i, h) in hits.iter().enumerate() {
            let d = ms_to_date(h.file.mtime_ms).map(|d| d.format("%d.%m.%Y").to_string()).unwrap_or_default();
            lines.push(format!("- [{}] {} — {}", i + 1, h.file.name, d));
        }
        let answer = match intent {
            Intent::Count => format!("{n} dosya buldum{}.\n{}", if range_label.is_empty() { String::new() } else { format!(" ({range_label})") }, lines.join("\n")),
            _ => if n == 0 { "Bu ölçütlere uyan dosya bulamadım.".to_string() } else { format!("{n} dosya:\n{}", lines.join("\n")) },
        };
        return Ok((answer, hits));
    }

    // Fatura modu: olgular (önbellek → LLM)
    hits.truncate(40);
    let total_n = hits.len();
    let mut rows: Vec<InvoiceRow> = Vec::new();
    for (i, h) in hits.into_iter().enumerate() {
        if CANCELLED.load(Ordering::Relaxed) == request_id {
            break;
        }
        let cached = { state.reader.lock().map_err(err)?.get_fact(h.file.id, "invoice").map_err(err)? };
        let facts: dizin_ai::InvoiceFacts = match cached.and_then(|j| serde_json::from_str(&j).ok()) {
            Some(f) => f,
            None => {
                let _ = app.emit("chat-progress", ChatProgress { request_id, step: i + 1, total: total_n });
                let text = { state.reader.lock().map_err(err)?.get_content(h.file.id).map_err(err)?.and_then(|(_, t)| t).unwrap_or_default() };
                if text.trim().is_empty() {
                    continue;
                }
                match dizin_ai::extract_invoice(client, &h.file.name, &text).await {
                    Ok((f, _)) => {
                        if let Ok(j) = serde_json::to_string(&f) {
                            let _ = state.reader.lock().map_err(err)?.set_fact(h.file.id, "invoice", &j);
                        }
                        f
                    }
                    Err(e) => {
                        tracing::warn!("fatura olgusu çıkarılamadı {}: {e:#}", h.file.name);
                        continue;
                    }
                }
            }
        };
        if !facts.is_invoice {
            continue;
        }
        let date = facts.date.as_deref().and_then(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").ok()).or_else(|| ms_to_date(h.file.mtime_ms));
        // Tarih süzgeci: belge tarihi (yoksa dosya tarihi)
        if let Some(d) = date {
            if let Some(a) = range.0 && d < a { continue; }
            if let Some(b) = range.1 && d >= b { continue; }
        }
        rows.push(InvoiceRow { hit: h, facts, date });
    }
    if rows.is_empty() {
        return Ok((format!("Bu ölçütlere uyan fatura bulamadım{}.", if range_label.is_empty() { String::new() } else { format!(" ({range_label})") }), vec![]));
    }
    rows.sort_by_key(|r| std::cmp::Reverse(r.date));
    let sources: Vec<Hit> = rows.iter().map(|r| r.hit.clone()).collect();
    let line = |i: usize, r: &InvoiceRow| {
        let d = r.date.map(|d| d.format("%d.%m.%Y").to_string()).unwrap_or_else(|| "tarih yok".into());
        let v = r.facts.vendor.clone().unwrap_or_else(|| r.hit.file.name.clone());
        let amt = r.facts.total.map(|t| fmt_money(t, r.facts.currency.as_deref().unwrap_or("TL"))).unwrap_or_else(|| "tutar bulunamadı".into());
        format!("- [{}] {v} — {d} — {amt}", i + 1)
    };
    let head = if range_label.is_empty() { "Faturalar".to_string() } else { format!("{range_label} faturaları") };
    let lines: Vec<String> = rows.iter().enumerate().map(|(i, r)| line(i, r)).collect();
    let with_total: Vec<&InvoiceRow> = rows.iter().filter(|r| r.facts.total.is_some()).collect();
    let missing = rows.len() - with_total.len();
    let answer = match intent {
        Intent::Sum => {
            // Para birimine göre topla
            let mut sums: Vec<(String, f64, usize)> = Vec::new();
            for r in &with_total {
                let cur = r.facts.currency.clone().unwrap_or_else(|| "TL".into()).to_uppercase();
                match sums.iter_mut().find(|(c, _, _)| *c == cur) {
                    Some(e) => { e.1 += r.facts.total.unwrap_or(0.0); e.2 += 1; }
                    None => sums.push((cur, r.facts.total.unwrap_or(0.0), 1)),
                }
            }
            let sum_txt = sums.iter().map(|(c, v, n)| format!("{} ({n} fatura)", fmt_money(*v, c))).collect::<Vec<_>>().join(" + ");
            format!("{head} ({} belge):\n{}\n\nToplam: {sum_txt}{}", rows.len(), lines.join("\n"), if missing > 0 { format!("\n{missing} belgede tutar okunamadı; toplam bunları içermiyor.") } else { String::new() })
        }
        Intent::Count => format!("{head}: {} belge.\n{}", rows.len(), lines.join("\n")),
        Intent::Max | Intent::Min => {
            let pick = if intent == Intent::Max { with_total.iter().max_by(|a, b| a.facts.total.partial_cmp(&b.facts.total).unwrap_or(std::cmp::Ordering::Equal)) } else { with_total.iter().min_by(|a, b| a.facts.total.partial_cmp(&b.facts.total).unwrap_or(std::cmp::Ordering::Equal)) };
            match pick {
                Some(r) => {
                    let i = rows.iter().position(|x| x.hit.file.id == r.hit.file.id).unwrap_or(0);
                    format!("{}: {}\n\n{head} ({} belge):\n{}", if intent == Intent::Max { "En yüksek tutar" } else { "En düşük tutar" }, line(i, r).trim_start_matches("- "), rows.len(), lines.join("\n"))
                }
                None => format!("{head}: {} belge var ama hiçbirinde tutar okunamadı.\n{}", rows.len(), lines.join("\n")),
            }
        }
        Intent::List => format!("{head} ({} belge):\n{}", rows.len(), lines.join("\n")),
    };
    Ok((answer, sources))
}

