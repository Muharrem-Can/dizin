//! `dizin` CLI — Faz 0 doğrulama araçları. Pipeline'ı UI olmadan çalıştırır ve ölçer.

mod bench;
mod cmds;
mod cmds_ai;
mod cmds_org;
mod common;
mod doctor;
mod sample;

use anyhow::Result;
use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "dizin", version, about = "Dizin — yerel AI destekli dosya yöneticisi (CLI)")]
struct Cli {
    #[command(flatten)]
    common: common::Common,
    /// İndeks veritabanı (varsayılan: <app_data>/index.db)
    #[arg(long, global = true, env = "DIZIN_DB")]
    db: Option<PathBuf>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Klasörü tara ve indeksle (metadata + içerik çıkarma; AI yok)
    Index(cmds::IndexArgs),
    /// İndekste ara (FTS5 + kural tabanlı filtreler)
    Search(cmds::SearchArgs),
    /// Klasörü canlı izle ve indeksi güncel tut
    Watch(cmds::WatchArgs),
    /// İndeks istatistikleri
    Stats,
    /// Modeller ve PDFium: durum, indirme
    Models(cmds_ai::ModelsArgs),
    /// Hibrit arama kalitesi ölçümü (fixture sorguları; FTS / vektör / RRF)
    Eval(cmds_ai::EvalArgs),
    /// Yinelenen dosyalar (birebir kopyalar; --near ile sürüm aileleri)
    Dupes(cmds_org::DupesArgs),
    /// Uygulanan işlem batch'lerini listele / geri al
    Undo(cmds_org::UndoArgs),
    /// Düzenle: kapsamı kümele, adlandır, öneri üret; --plan ile taşıma planı, --apply ile uygula
    Organize(cmds_org::OrganizeArgs),
    /// Binary, modeller ve sidecar sağlık kontrolü; embed + chat dumanı testi
    Doctor {
        /// Model dosyalarının SHA-256'sını da doğrula (yavaş)
        #[arg(long)]
        verify_hash: bool,
    },
    /// Bir klasörden temsili örneklem seç ve listele
    Sample {
        folder: PathBuf,
        #[arg(long, default_value_t = 200)]
        limit: usize,
        #[arg(long, default_value_t = 42)]
        seed: u64,
        /// Alt klasör derinliği (1 = yalnızca klasörün kendisi)
        #[arg(long, default_value_t = 1)]
        max_depth: usize,
    },
    /// Türkçe kalite ve performans testi (spec Faz 0)
    Bench(bench::BenchArgs),
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::from_default_env()).with_target(false).init();
    let cli = Cli::parse();
    let db = cmds::db_path(cli.db.as_deref());
    match cli.cmd {
        Cmd::Index(args) => cmds::index(&db, &args).await,
        Cmd::Search(args) => cmds::search(&db, &args).await,
        Cmd::Watch(args) => cmds::watch(&db, &args).await,
        Cmd::Stats => cmds::stats(&db),
        Cmd::Models(args) => cmds_ai::models(&args).await,
        Cmd::Eval(args) => cmds_ai::eval(&db, &args).await,
        Cmd::Dupes(args) => cmds_org::dupes(&db, &args),
        Cmd::Undo(args) => cmds_org::undo(&db, &args),
        Cmd::Organize(args) => cmds_org::organize(&db, &args).await,
        Cmd::Doctor { verify_hash } => doctor::run(&cli.common, verify_hash).await,
        Cmd::Sample { folder, limit, seed, max_depth } => {
            let files = sample::sample_folder(&common::expand_tilde(&folder), limit, seed, &[], max_depth)?;
            for f in &files {
                println!("{:>10}  {}", f.size, f.rel);
            }
            eprintln!("{} dosya", files.len());
            Ok(())
        }
        Cmd::Bench(args) => bench::run(&cli.common, &args).await,
    }
}
