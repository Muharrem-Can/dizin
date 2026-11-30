use crate::common::{Common, mb, today};
use anyhow::{Result, bail};
use dizin_ai::{FileCtx, label_file, parse_query};
use dizin_models::sidecar::llama_rss_bytes;
use dizin_models::{Manifest, verify};
use std::time::Instant;

pub async fn run(common: &Common, verify_hash: bool) -> Result<()> {
    let manifest = Manifest::embedded();
    println!("Dizin doctor");
    println!("  host triple      : {}", dizin_models::host_triple());
    println!("  llama-server tag : {}", manifest.llama_server.tag);
    let bin = common.binary();
    println!("  llama-server     : {} {}", bin.display(), if bin.is_file() { "✓" } else { "✗ YOK" });
    let md = common.models_dir();
    println!("  models dir       : {}", md.display());
    let mut all_ok = true;
    for m in &manifest.models {
        let st = verify(&md, m, verify_hash)?;
        let needed = m.id == common.embed_model || m.id == common.chat_model;
        if needed && !st.is_ok() {
            all_ok = false;
        }
        println!("  model {:<22} {:?}{}", m.id, st, if needed { "  (gerekli)" } else { "" });
    }
    if !bin.is_file() {
        bail!("llama-server yok; scripts/fetch-llama-server.sh çalıştırın veya --llama-server verin");
    }
    if !all_ok {
        bail!("gerekli modeller eksik/bozuk");
    }

    let (sc, client, ready) = common.start(&manifest).await?;
    println!("  sidecar hazır    : {} ms (port {}, pid {:?})", ready.as_millis(), sc.port, sc.pid());
    println!("  RSS (boş router) : {} MB", mb(llama_rss_bytes()));
    println!("  /v1/models       : {:?}", client.models().await?);

    let t = Instant::now();
    let v = client.embed_query("merhaba dünya").await?;
    let cold = t.elapsed();
    let t = Instant::now();
    let _ = client.embed_query("kira sözleşmesi").await?;
    let warm = t.elapsed();
    println!("  embed            : dim {} · ilk {} ms (model yükleme dahil) · sıcak {} ms", v.len(), cold.as_millis(), warm.as_millis());
    println!("  RSS (embed)      : {} MB", mb(llama_rss_bytes()));

    let ctx = FileCtx {
        name: "kira_sozlesmesi_v3_final.pdf",
        folder: "~/Downloads",
        excerpt: "KİRA SÖZLEŞMESİ  Kiraya veren: Ahmet Yılmaz  Kiracı: Ayşe Demir  Kiralanan: İstanbul Kadıköy  Aylık kira bedeli: 25.000 TL  Sözleşme başlangıç tarihi: 01.03.2025 ...",
    };
    let t = Instant::now();
    let (l, s) = label_file(&client, &ctx).await?;
    println!("  label (soğuk)    : {} ms → {} ({:.2}) \"{}\" · {}+{} token", t.elapsed().as_millis(), l.category, l.confidence, l.title, s.prompt_tokens, s.completion_tokens);

    let ctx2 = FileCtx {
        name: "document (3).pdf",
        folder: "~/Downloads",
        excerpt: "e-ARŞİV FATURA  Sayın Muhasebe Departmanı  Fatura No: ABC2026000123  Tarih: 12.08.2026  Toplam: 1.250,00 TL  KDV %20 ...",
    };
    let (l2, s2) = label_file(&client, &ctx2).await?;
    println!("  label (sıcak)    : {} ms → {} ({:.2}) \"{}\" · {}+{} token", s2.latency_ms, l2.category, l2.confidence, l2.title, s2.prompt_tokens, s2.completion_tokens);

    let (q, s3) = parse_query(&client, "geçen ay muhasebeye gönderdiğim fatura pdf", &today()).await?;
    println!("  parse_query      : {} ms → {}", s3.latency_ms, serde_json::to_string(&q)?);
    println!("  RSS (embed+chat) : {} MB", mb(llama_rss_bytes()));

    sc.stop().await;
    println!("  sidecar durduruldu · kalan RSS {} MB", mb(llama_rss_bytes()));
    Ok(())
}
