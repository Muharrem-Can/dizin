//! llama-server sidecar yaşam döngüsü (spec §6.3).
//! Router modunda başlatılır: `-m` verilmez, modeller `presets.ini` ile tanımlanır,
//! her model kendi alt sürecinde çalışır ve OpenAI-uyumlu API'de `model` alanıyla yönlendirilir.

use crate::manifest::{ModelSpec, Role};
use anyhow::{Context, Result, bail};
use rand::{Rng, distributions::Alphanumeric};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};
use tokio::process::{Child, Command};

#[derive(Debug, Clone)]
pub struct SidecarConfig {
    pub binary: PathBuf,
    pub models_dir: PathBuf,
    pub presets_path: PathBuf,
    pub models: Vec<ModelSpec>,
    pub max_models: u32,
    pub gpu_layers: u32,
    /// stdout/stderr'ın yazılacağı dosya; `None` ise çöpe.
    pub log_path: Option<PathBuf>,
    /// Paylaşımlı kütüphanelerin (dylib/so/dll) dizini. Geliştirmede binary'nin yanı; pakette rpath çözer, `None`.
    pub lib_dir: Option<PathBuf>,
}

pub struct Sidecar {
    child: Child,
    pub port: u16,
    pub api_key: String,
    pub started_at: Instant,
}

/// presets.ini üretir. Güncel format `version = 1` ister ve mutlak model yolu önerir.
pub fn render_presets(cfg: &SidecarConfig) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "version = 1");
    let _ = writeln!(s);
    let _ = writeln!(s, "[*]");
    let _ = writeln!(s, "n-gpu-layers = {}", cfg.gpu_layers);
    let _ = writeln!(s);
    for m in &cfg.models {
        let path = cfg.models_dir.join(&m.file);
        let _ = writeln!(s, "[{}]", m.id);
        let _ = writeln!(s, "model = {}", path.display());
        let _ = writeln!(s, "ctx-size = {}", m.ctx_size);
        match m.role {
            Role::Embedding => {
                // Pooled embedding'de tek dizinin token sayısı ubatch'i aşamaz. Varsayılan ubatch = ctx;
                // manifest `extra` ile küçültülebilir (RSS'i düşürür, en uzun belge ubatch'e sığmalı).
                let _ = writeln!(s, "embeddings = true");
                if !m.extra.contains_key("batch-size") {
                    let _ = writeln!(s, "batch-size = {}", m.ctx_size);
                }
                if !m.extra.contains_key("ubatch-size") {
                    let _ = writeln!(s, "ubatch-size = {}", m.ctx_size);
                }
            }
            Role::Chat => {
                let _ = writeln!(s, "parallel = 2");
                let _ = writeln!(s, "jinja = true");
                // Qwen3.5 düşünme modu kapalı; istek tarafında chat_template_kwargs ile de kapatılır.
                let _ = writeln!(s, "reasoning-budget = 0");
            }
        }
        for (k, v) in &m.extra {
            let _ = writeln!(s, "{k} = {v}");
        }
        let _ = writeln!(s);
    }
    s
}

pub fn write_presets(cfg: &SidecarConfig) -> Result<()> {
    if let Some(parent) = cfg.presets_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&cfg.presets_path, render_presets(cfg))?;
    Ok(())
}

pub fn free_port() -> Result<u16> {
    let l = std::net::TcpListener::bind(("127.0.0.1", 0))?;
    Ok(l.local_addr()?.port())
}

pub fn random_key() -> String {
    rand::thread_rng().sample_iter(&Alphanumeric).take(40).map(char::from).collect()
}

impl Sidecar {
    pub async fn spawn(cfg: &SidecarConfig) -> Result<Self> {
        if !cfg.binary.is_file() {
            bail!("llama-server bulunamadı: {}", cfg.binary.display());
        }
        write_presets(cfg)?;
        let port = free_port()?;
        let api_key = random_key();

        // Unix: bekçi kabuk sarmalayıcısı — ana süreç (uygulama/CLI) SIGKILL ile bile ölse llama-server kapanır.
        // 3 Eyl 2026 bulgusu: geliştirme yeniden derlemeleri 11 yetim llama-server (12 GB) bıraktı, makine takasa girdi.
        let mut cmd = if cfg!(unix) {
            let mut c = Command::new("/bin/sh");
            c.arg("-c").arg(WATCHDOG_SH).arg("dizin-sidecar-watchdog").arg(std::process::id().to_string()).arg(&cfg.binary);
            c
        } else {
            Command::new(&cfg.binary)
        };
        cmd.arg("--models-preset")
            .arg(&cfg.presets_path)
            .arg("--models-max")
            .arg(cfg.max_models.to_string())
            .arg("--host")
            .arg("127.0.0.1")
            .arg("--port")
            .arg(port.to_string())
            .arg("--api-key")
            .arg(&api_key)
            .arg("--no-webui")
            .stdin(Stdio::null())
            .kill_on_drop(true);

        if let Some(dir) = &cfg.lib_dir {
            if cfg!(target_os = "macos") {
                cmd.env("DYLD_LIBRARY_PATH", dir);
            } else if cfg!(target_os = "linux") {
                cmd.env("LD_LIBRARY_PATH", dir);
            } else if cfg!(target_os = "windows") {
                let path = std::env::var_os("PATH").unwrap_or_default();
                let mut joined = dir.as_os_str().to_os_string();
                joined.push(";");
                joined.push(path);
                cmd.env("PATH", joined);
            }
        }

        match &cfg.log_path {
            Some(p) => {
                if let Some(parent) = p.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                let f = std::fs::File::create(p)?;
                cmd.stdout(Stdio::from(f.try_clone()?)).stderr(Stdio::from(f));
            }
            None => {
                cmd.stdout(Stdio::null()).stderr(Stdio::null());
            }
        }

        let child = cmd.spawn().with_context(|| format!("llama-server başlatılamadı: {}", cfg.binary.display()))?;
        Ok(Self { child, port, api_key, started_at: Instant::now() })
    }

    pub fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    pub fn pid(&self) -> Option<u32> {
        self.child.id()
    }

    /// `/health` 200 dönene kadar bekler. Router modunda bu uç nokta modelleri yüklemez.
    pub async fn wait_ready(&mut self, timeout: Duration) -> Result<Duration> {
        let client = reqwest::Client::builder().timeout(Duration::from_millis(800)).build()?;
        let url = format!("{}/health", self.base_url());
        let start = Instant::now();
        loop {
            if let Some(status) = self.child.try_wait()? {
                bail!("llama-server hazır olmadan çıktı: {status}");
            }
            if let Ok(r) = client.get(&url).send().await
                && r.status().is_success() {
                    return Ok(start.elapsed());
                }
            if start.elapsed() > timeout {
                bail!("llama-server {timeout:?} içinde hazır olmadı");
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    /// Önce SIGTERM (router alt süreçlerini kapatsın), 3 sn sonra SIGKILL.
    pub async fn stop(mut self) {
        #[cfg(unix)]
        if let Some(pid) = self.child.id() {
            let _ = std::process::Command::new("kill").args(["-TERM", &pid.to_string()]).status();
            if tokio::time::timeout(Duration::from_secs(3), self.child.wait()).await.is_ok() {
                return;
            }
        }
        let _ = self.child.kill().await;
    }
}

/// Adında `llama-server` geçen tüm süreçlerin RSS toplamı (byte). macOS/Linux `ps` ile.
pub fn llama_rss_bytes() -> u64 {
    let out = match std::process::Command::new("ps").args(["-axo", "rss=,comm="]).output() {
        Ok(o) => o,
        Err(_) => return 0,
    };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| {
            let mut it = l.trim().splitn(2, ' ');
            let rss: u64 = it.next()?.trim().parse().ok()?;
            let comm = it.next()?.trim();
            comm.contains("llama-server").then_some(rss * 1024)
        })
        .sum()
}

/// Varsayılan sidecar konumu: `<app_data>/bin/llama-server-<triple>`.
pub fn default_binary_path(app_data: &Path) -> PathBuf {
    app_data.join("bin").join(crate::sidecar_file_name())
}

/// Bekçi: `$1` = ana süreç pid'i, gerisi komut. Alt süreci başlatır; ana süreç ya da alt süreç ölünce alt sürece
/// SIGTERM verir (router alt modellerini kapatır). Bize gelen TERM/INT de alt sürece iletilir.
const WATCHDOG_SH: &str = r#"
PARENT="$1"; shift
"$@" &
CHILD=$!
trap 'kill -TERM "$CHILD" 2>/dev/null' TERM INT HUP
while kill -0 "$PARENT" 2>/dev/null && kill -0 "$CHILD" 2>/dev/null; do sleep 1; done
kill -TERM "$CHILD" 2>/dev/null
wait "$CHILD" 2>/dev/null
"#;

/// Yetim sidecar'ları öldürür: `binary` yolundan çalışan, ebeveyni ölmüş (ppid = 1) llama-server'lar ve alt
/// süreçleri. `keep_pid` (ör. sidecar.json'daki canlı oturum) ve ağacı korunur. Öldürülen süreç sayısı döner.
/// Yalnızca Unix (`ps`); diğer platformlarda 0.
pub fn kill_orphans(binary: &std::path::Path, keep_pid: Option<u32>) -> usize {
    #[cfg(unix)]
    {
        use std::collections::HashSet;
        let Ok(out) = std::process::Command::new("ps").args(["-axo", "pid=,ppid=,comm="]).output() else { return 0 };
        let text = String::from_utf8_lossy(&out.stdout);
        let bin = binary.to_string_lossy();
        let bin_name = binary.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let mut procs: Vec<(u32, u32, String)> = Vec::new();
        for line in text.lines() {
            let mut it = line.split_whitespace();
            let (Some(pid), Some(ppid)) = (it.next().and_then(|p| p.parse().ok()), it.next().and_then(|p| p.parse().ok())) else { continue };
            let comm = it.collect::<Vec<_>>().join(" ");
            procs.push((pid, ppid, comm));
        }
        let ours = |c: &str| c == bin || (!bin_name.is_empty() && c.ends_with(&format!("/{bin_name}")));
        let mut kill: HashSet<u32> = procs.iter().filter(|(_, ppid, c)| *ppid == 1 && ours(c)).map(|(p, _, _)| *p).collect();
        if let Some(k) = keep_pid {
            kill.remove(&k);
        }
        // Alt süreçler (ppid zinciri)
        loop {
            let before = kill.len();
            for (pid, ppid, _) in &procs {
                if kill.contains(ppid) && Some(*pid) != keep_pid {
                    kill.insert(*pid);
                }
            }
            if kill.len() == before {
                break;
            }
        }
        let mut n = 0;
        for sig in ["-TERM", "-KILL"] {
            let alive: Vec<u32> = kill.iter().copied().filter(|p| std::process::Command::new("kill").args(["-0", &p.to_string()]).status().map(|s| s.success()).unwrap_or(false)).collect();
            if alive.is_empty() {
                break;
            }
            for p in &alive {
                if std::process::Command::new("kill").args([sig, &p.to_string()]).status().map(|s| s.success()).unwrap_or(false) {
                    n += 1;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(1500));
        }
        n
    }
    #[cfg(not(unix))]
    {
        let _ = (binary, keep_pid);
        0
    }
}
