//! llama-server OpenAI-uyumlu istemci.

use anyhow::{Context, Result, bail};
use dizin_core::text::truncate_chars;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

#[derive(Clone)]
pub struct AiClient {
    http: reqwest::Client,
    base_url: String,
    api_key: String,
    pub embed_model: String,
    pub chat_model: String,
    /// MRL kesme boyutu (Lite 256, Plus 768).
    pub embed_dim: usize,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ChatStats {
    pub latency_ms: u128,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
}

/// Belge embedding girdisi (spec §6.5): ad | klasörün son 2 seviyesi | başlık | içeriğin ilk ~1.500 karakteri.
pub struct DocInput<'a> {
    pub name: &'a str,
    pub folder: &'a str,
    pub title: Option<&'a str>,
    pub excerpt: &'a str,
}

/// Faz 0 kararı: ubatch 512 ile ≈450 token; Türkçe ≈1,4 karakter/token → 600 karakter. Uzun belgeler için §6.5 iki parçalı ortalama Faz 2'de.
pub const EXCERPT_CHARS: usize = 600;

/// İki parçalı girdi: `head` metnin başı, `middle` metnin ortasından bir parça (yoksa None).
pub struct DocChunks<'a> {
    pub name: &'a str,
    pub folder: &'a str,
    pub title: Option<&'a str>,
    pub head: &'a str,
    pub middle: Option<&'a str>,
}

/// Metni (baş, orta) parçalara böler: baş = ilk `chunk_chars`; orta = metin 2×chunk'tan uzunsa ortadan `chunk_chars`.
pub fn split_chunks(text: &str, chunk_chars: usize) -> (&str, Option<&str>) {
    let total = text.chars().count();
    let head = truncate_chars(text, chunk_chars);
    if total <= chunk_chars * 2 {
        return (head, None);
    }
    let start = (total - chunk_chars) / 2;
    let byte_start = text.char_indices().nth(start).map(|(b, _)| b).unwrap_or(0);
    let middle = truncate_chars(&text[byte_start..], chunk_chars);
    (head, Some(middle))
}

/// İki normalize vektörün ortalaması, yeniden L2 normalize.
pub fn average_normalize(a: &[f32], b: &[f32]) -> Vec<f32> {
    let n = a.len().min(b.len());
    let v: Vec<f32> = (0..n).map(|i| (a[i] + b[i]) / 2.0).collect();
    truncate_normalize(v, n)
}

impl AiClient {
    pub fn new(base_url: impl Into<String>, api_key: impl Into<String>, embed_model: impl Into<String>, chat_model: impl Into<String>, embed_dim: usize) -> Result<Self> {
        let http = reqwest::Client::builder().timeout(Duration::from_secs(180)).build()?;
        Ok(Self { http, base_url: base_url.into(), api_key: api_key.into(), embed_model: embed_model.into(), chat_model: chat_model.into(), embed_dim })
    }

    async fn post_json(&self, path: &str, body: &Value) -> Result<Value> {
        let url = format!("{}{}", self.base_url, path);
        let resp = self.http.post(&url).bearer_auth(&self.api_key).json(body).send().await.with_context(|| format!("POST {url}"))?;
        let status = resp.status();
        let text = resp.text().await?;
        if !status.is_success() {
            bail!("HTTP {status} {path}: {}", truncate_chars(&text, 400));
        }
        serde_json::from_str(&text).with_context(|| format!("{path} JSON çözülemedi: {}", truncate_chars(&text, 200)))
    }

    pub async fn models(&self) -> Result<Vec<String>> {
        let url = format!("{}/v1/models", self.base_url);
        let v: Value = self.http.get(&url).bearer_auth(&self.api_key).send().await?.error_for_status()?.json().await?;
        Ok(v["data"].as_array().map(|a| a.iter().filter_map(|m| m["id"].as_str().map(String::from)).collect()).unwrap_or_default())
    }

    /// EmbeddingGemma belge prefix'i: `title: {başlık|none} | text: {içerik}`.
    pub fn document_text(d: &DocInput<'_>) -> String {
        let title = d.title.filter(|t| !t.trim().is_empty()).unwrap_or("none");
        let excerpt = truncate_chars(d.excerpt, EXCERPT_CHARS);
        format!("title: {} | text: {} | {} | {}", d.name, d.folder, title, excerpt)
    }

    /// EmbeddingGemma sorgu prefix'i.
    pub fn query_text(q: &str) -> String {
        format!("task: search result | query: {q}")
    }

    /// Ham girdi listesi → kesilmiş + L2 normalize vektörler (girdi sırasıyla).
    pub async fn embed_raw(&self, inputs: &[String]) -> Result<Vec<Vec<f32>>> {
        let body = json!({ "model": self.embed_model, "input": inputs });
        let v = self.post_json("/v1/embeddings", &body).await?;
        let mut rows: Vec<(usize, Vec<f32>)> = v["data"]
            .as_array()
            .context("embeddings yanıtında data yok")?
            .iter()
            .map(|d| {
                let idx = d["index"].as_u64().unwrap_or(0) as usize;
                let emb: Vec<f32> = d["embedding"].as_array().map(|a| a.iter().filter_map(|x| x.as_f64().map(|f| f as f32)).collect()).unwrap_or_default();
                (idx, emb)
            })
            .collect();
        rows.sort_by_key(|(i, _)| *i);
        if rows.len() != inputs.len() {
            bail!("embedding sayısı uyuşmuyor: {} istendi, {} geldi", inputs.len(), rows.len());
        }
        Ok(rows.into_iter().map(|(_, e)| truncate_normalize(e, self.embed_dim)).collect())
    }

    /// Belge embedding'i. Sunucu "input is too large" derse (Türkçe metin ~1,4 karakter/token; 1.500 karakter ubatch'i aşabilir)
    /// alıntı yarıya indirilip yeniden denenir; hiçbir belge embedding'siz kalmaz.
    pub async fn embed_documents(&self, docs: &[DocInput<'_>]) -> Result<Vec<Vec<f32>>> {
        let mut limit = EXCERPT_CHARS;
        loop {
            let inputs: Vec<String> = docs.iter().map(|d| Self::document_text_limited(d, limit)).collect();
            match self.embed_raw(&inputs).await {
                Ok(v) => return Ok(v),
                Err(e) if limit > 200 && format!("{e:#}").contains("too large") => {
                    tracing::warn!("embedding girdisi çok büyük, alıntı {limit} → {} karakter", limit / 2);
                    limit /= 2;
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// İki parçalı belge embedding'i (spec §6.5): baş parça + (varsa) orta parça tek istekte embed'lenir, dokümanın vektörü
    /// ikisinin ortalamasıdır (L2 normalize). Çağıran istek başına ≤ 8 belge vermeli (≤ 16 girdi, ubatch 512).
    pub async fn embed_docs_chunked(&self, docs: &[DocChunks<'_>]) -> Result<Vec<Vec<f32>>> {
        let mut limit = EXCERPT_CHARS;
        loop {
            let mut inputs: Vec<String> = Vec::with_capacity(docs.len() * 2);
            let mut mid_index: Vec<Option<usize>> = Vec::with_capacity(docs.len());
            for d in docs {
                inputs.push(Self::document_text_limited(&DocInput { name: d.name, folder: d.folder, title: d.title, excerpt: d.head }, limit));
                match d.middle {
                    Some(m) if !m.trim().is_empty() => {
                        mid_index.push(Some(inputs.len()));
                        inputs.push(Self::document_text_limited(&DocInput { name: d.name, folder: d.folder, title: d.title, excerpt: m }, limit));
                    }
                    _ => mid_index.push(None),
                }
            }
            match self.embed_raw(&inputs).await {
                Ok(vecs) => {
                    let mut out = Vec::with_capacity(docs.len());
                    let mut head_i = 0usize;
                    for mi in &mid_index {
                        let head = &vecs[head_i];
                        let v = match mi {
                            Some(m) => average_normalize(head, &vecs[*m]),
                            None => head.clone(),
                        };
                        out.push(v);
                        head_i += if mi.is_some() { 2 } else { 1 };
                    }
                    return Ok(out);
                }
                Err(e) if limit > 200 && format!("{e:#}").contains("too large") => {
                    tracing::warn!("embedding girdisi çok büyük, alıntı {limit} → {} karakter", limit / 2);
                    limit /= 2;
                }
                Err(e) => return Err(e),
            }
        }
    }

    fn document_text_limited(d: &DocInput<'_>, limit: usize) -> String {
        let title = d.title.filter(|t| !t.trim().is_empty()).unwrap_or("none");
        format!("title: {} | text: {} | {} | {}", d.name, d.folder, title, truncate_chars(d.excerpt, limit))
    }

    pub async fn embed_query(&self, q: &str) -> Result<Vec<f32>> {
        let mut v = self.embed_raw(&[Self::query_text(q)]).await?;
        Ok(v.remove(0))
    }

    /// JSON şema kısıtlı chat tamamlaması. Düşünme modu kapalı. Şema grammar'a çevrildiği için çıktı her zaman geçerli JSON'dur;
    /// yine de `T`'ye deserialize edilerek doğrulanır.
    pub async fn chat_json<T: DeserializeOwned>(&self, system: &str, user: &str, schema: Value, max_tokens: u32, temperature: f32) -> Result<(T, ChatStats)> {
        let body = json!({
            "model": self.chat_model,
            "messages": [
                { "role": "system", "content": system },
                { "role": "user", "content": user }
            ],
            "response_format": { "type": "json_schema", "json_schema": { "name": "out", "schema": schema } },
            "max_tokens": max_tokens,
            "temperature": temperature,
            "chat_template_kwargs": { "enable_thinking": false }
        });
        let start = Instant::now();
        let v = self.post_json("/v1/chat/completions", &body).await?;
        let latency_ms = start.elapsed().as_millis();
        let content = v["choices"][0]["message"]["content"].as_str().context("chat yanıtında content yok")?;
        let parsed: T = serde_json::from_str(content).with_context(|| format!("LLM JSON şemaya uymuyor: {}", truncate_chars(content, 300)))?;
        let stats = ChatStats {
            latency_ms,
            prompt_tokens: v["usage"]["prompt_tokens"].as_u64().unwrap_or(0),
            completion_tokens: v["usage"]["completion_tokens"].as_u64().unwrap_or(0),
        };
        Ok((parsed, stats))
    }
}

/// Sohbet mesajı (OpenAI biçimi): role = system | user | assistant.
#[derive(Debug, Clone, serde::Serialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

impl AiClient {
    /// Akışlı sohbet: `/v1/chat/completions` `stream: true` (SSE). Her delta `on_delta` ile verilir; tam metin döner.
    /// `cancel` `true` olunca istek kesilir ve o ana kadarki metin döner. Düşünme modu kapalı.
    pub async fn chat_stream(
        &self,
        messages: &[ChatMessage],
        max_tokens: u32,
        temperature: f32,
        cancel: &std::sync::atomic::AtomicBool,
        mut on_delta: impl FnMut(&str),
    ) -> Result<String> {
        let body = json!({
            "model": self.chat_model,
            "messages": messages,
            "max_tokens": max_tokens,
            "temperature": temperature,
            "stream": true,
            "chat_template_kwargs": { "enable_thinking": false }
        });
        let url = format!("{}/v1/chat/completions", self.base_url);
        let mut resp = self.http.post(&url).bearer_auth(&self.api_key).json(&body).send().await.with_context(|| format!("POST {url}"))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            bail!("HTTP {status} chat: {}", truncate_chars(&text, 300));
        }
        let mut out = String::new();
        let mut buf = String::new();
        while let Some(chunk) = resp.chunk().await? {
            if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                break;
            }
            buf.push_str(&String::from_utf8_lossy(&chunk));
            // SSE: satır satır; "data: {json}" / "data: [DONE]"
            while let Some(pos) = buf.find('\n') {
                let line = buf[..pos].trim().to_string();
                buf.drain(..=pos);
                let Some(data) = line.strip_prefix("data:") else { continue };
                let data = data.trim();
                if data == "[DONE]" {
                    return Ok(out);
                }
                if let Ok(v) = serde_json::from_str::<Value>(data)
                    && let Some(delta) = v["choices"][0]["delta"]["content"].as_str()
                    && !delta.is_empty()
                {
                    out.push_str(delta);
                    on_delta(delta);
                }
            }
        }
        Ok(out)
    }
}

/// Matryoshka kesme + L2 normalize.
pub fn truncate_normalize(mut v: Vec<f32>, dim: usize) -> Vec<f32> {
    if dim > 0 && v.len() > dim {
        v.truncate(dim);
    }
    let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        for x in &mut v {
            *x /= norm;
        }
    }
    v
}

pub fn cosine(a: &[f32], b: &[f32]) -> f32 {
    let n = a.len().min(b.len());
    let dot: f32 = a[..n].iter().zip(&b[..n]).map(|(x, y)| x * y).sum();
    let na: f32 = a[..n].iter().map(|x| x * x).sum::<f32>().sqrt();
    let nb: f32 = b[..n].iter().map(|x| x * x).sum::<f32>().sqrt();
    if na == 0.0 || nb == 0.0 { 0.0 } else { dot / (na * nb) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_and_truncate() {
        let v = truncate_normalize(vec![3.0, 4.0, 100.0], 2);
        assert_eq!(v.len(), 2);
        assert!((v[0] - 0.6).abs() < 1e-6 && (v[1] - 0.8).abs() < 1e-6);
        assert!((cosine(&v, &v) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn chunk_split_and_average() {
        let text: String = (0..2000).map(|i| char::from(b'a' + (i % 26) as u8)).collect();
        let (h, m) = split_chunks(&text, 600);
        assert_eq!(h.chars().count(), 600);
        assert_eq!(m.unwrap().chars().count(), 600);
        assert!(split_chunks("kısa metin", 600).1.is_none());
        let avg = average_normalize(&[1.0, 0.0], &[0.0, 1.0]);
        assert!((avg[0] - avg[1]).abs() < 1e-6 && (avg[0] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-3);
    }

    #[test]
    fn prefixes_follow_embeddinggemma_format() {
        assert!(AiClient::query_text("fatura").starts_with("task: search result | query: "));
        let d = DocInput { name: "a.pdf", folder: "x/y", title: None, excerpt: "içerik" };
        assert_eq!(AiClient::document_text(&d), "title: a.pdf | text: x/y | none | içerik");
    }
}
