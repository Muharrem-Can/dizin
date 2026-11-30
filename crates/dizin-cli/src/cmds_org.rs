//! Faz 4 komutları: `dupes` (yinelenenler), `undo` (geri alma günlüğü).

use anyhow::{Result, bail};
use dizin_index::Index;
use std::io::Write;
use std::path::Path;
use std::time::Instant;

fn human(b: u64) -> String {
    const K: f64 = 1024.0;
    let b = b as f64;
    if b >= K * K * K { format!("{:.1} GB", b / (K * K * K)) } else if b >= K * K { format!("{:.1} MB", b / (K * K)) } else if b >= K { format!("{:.0} KB", b / K) } else { format!("{b} B") }
}

#[derive(clap::Args, Debug, Clone)]
pub struct DupesArgs {
    /// Yalnızca bu kök (id); varsayılan tümü
    #[arg(long)]
    pub root_id: Option<i64>,
    /// Sürüm ailelerini de bul (embedding gerekir)
    #[arg(long)]
    pub near: bool,
    #[arg(long, default_value_t = 0.96)]
    pub cos_min: f32,
    #[arg(long, default_value_t = 0.8)]
    pub name_min: f64,
    #[arg(long, default_value_t = 20)]
    pub limit: usize,
    #[arg(long)]
    pub json: bool,
}

pub fn dupes(db: &Path, a: &DupesArgs) -> Result<()> {
    let idx = Index::open(db)?;
    let t = Instant::now();
    let mut last = Instant::now();
    let mut groups = dizin_pipeline::find_exact(&idx, a.root_id, |d, tot| {
        if last.elapsed().as_millis() > 500 {
            eprint!("\r  hash {d}/{tot}   ");
            let _ = std::io::stderr().flush();
            last = Instant::now();
        }
    })?;
    let exact_ms = t.elapsed().as_millis();
    let exact_n = groups.len();
    let mut near_ms = 0;
    if a.near {
        let t2 = Instant::now();
        let near = dizin_pipeline::find_near_docs(&idx, a.root_id, a.cos_min, a.name_min, |d, tot| {
            if last.elapsed().as_millis() > 500 {
                eprint!("\r  benzerlik {d}/{tot}   ");
                let _ = std::io::stderr().flush();
                last = Instant::now();
            }
        })?;
        near_ms = t2.elapsed().as_millis();
        groups.extend(near);
    }
    eprint!("\r");
    if a.json {
        println!("{}", serde_json::to_string_pretty(&groups)?);
        return Ok(());
    }
    let wasted: u64 = groups.iter().map(|g| g.wasted_bytes).sum();
    for (i, g) in groups.iter().take(a.limit).enumerate() {
        println!("{:>2}. [{}] {} · kazanç {}", i + 1, g.kind, g.reason, human(g.wasted_bytes));
        for f in &g.files {
            println!("     {} · {} · {}", f.abs_path().display(), human(f.size), chrono::DateTime::from_timestamp_millis(f.mtime_ms).map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default());
        }
    }
    eprintln!("{} grup ({} birebir, {} sürüm) · toplam kazanılabilir {} · birebir {} ms · benzerlik {} ms", groups.len(), exact_n, groups.len() - exact_n, human(wasted), exact_ms, near_ms);
    Ok(())
}

#[derive(clap::Args, Debug, Clone)]
pub struct UndoArgs {
    /// Geri alınacak batch id (boşsa liste)
    pub batch_id: Option<String>,
    #[arg(long, default_value_t = 20)]
    pub limit: usize,
}

pub fn undo(db: &Path, a: &UndoArgs) -> Result<()> {
    let idx = Index::open(db)?;
    match &a.batch_id {
        None => {
            let batches = dizin_actions::list_batches(&idx, a.limit)?;
            if batches.is_empty() {
                println!("geri alınacak işlem yok");
                return Ok(());
            }
            for b in batches {
                let kinds = b.kinds.iter().map(|(k, n)| format!("{k} {n}")).collect::<Vec<_>>().join(", ");
                println!("{}  {}  {} işlem ({}){}  örn: {}", b.batch_id, chrono::DateTime::from_timestamp_millis(b.applied_at).map(|d| d.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default(), b.count, kinds, if b.undone > 0 { format!(" · {} geri alındı", b.undone) } else { String::new() }, b.sample.join(", "));
            }
            Ok(())
        }
        Some(id) => {
            if !dizin_actions::batch_exists(&idx, id)? {
                bail!("batch yok: {id}");
            }
            let rep = dizin_actions::undo(&idx, id)?;
            println!("{} işlem geri alındı", rep.applied);
            for (p, why) in rep.skipped {
                println!("  atlandı: {} — {why}", p.display());
            }
            Ok(())
        }
    }
}

// ---------- organize ----------

#[derive(clap::Args, Debug, Clone)]
pub struct OrganizeArgs {
    /// Kök id (varsayılan ilk kök)
    #[arg(long)]
    pub root_id: Option<i64>,
    /// Köke göre alt klasör kapsamı (boş = kökün tamamı)
    #[arg(long, default_value = "")]
    pub prefix: String,
    #[arg(long)]
    pub min_cluster_size: Option<usize>,
    /// LLM adlandırma yerine şablon (Ultralite davranışı)
    #[arg(long)]
    pub template_names: bool,
    #[arg(long)]
    pub profile: Option<String>,
    #[arg(long)]
    pub log: Option<std::path::PathBuf>,
    /// Seçilen kümeler için taşıma planını göster (id listesi, virgülle); dosya TAŞINMAZ
    #[arg(long, value_delimiter = ',')]
    pub plan: Vec<i64>,
    /// Planı uygula (yalnızca --plan ile; geri alınabilir)
    #[arg(long)]
    pub apply: bool,
    #[arg(long)]
    pub json: bool,
}

pub async fn organize(db: &Path, a: &OrganizeArgs) -> Result<()> {
    let idx = Index::open(db)?;
    if !a.plan.is_empty() {
        let plan = dizin_pipeline::organize::plan(&idx, &a.plan.iter().map(|id| (*id, None)).collect::<Vec<_>>())?;
        println!("plan {} · {} taşıma · {} atlandı", plan.batch_id, plan.moves(), plan.skipped.len());
        for act in &plan.actions {
            match act.kind {
                dizin_actions::ActionKind::Mkdir => println!("  mkdir  {}", act.src.display()),
                _ => println!("  {:<6} {} → {}", act.kind.as_str(), act.src.display(), act.dst.as_ref().map(|d| d.display().to_string()).unwrap_or_default()),
            }
        }
        for (p, why) in &plan.skipped {
            println!("  atla   {} — {why}", p.display());
        }
        if a.apply {
            let rep = dizin_pipeline::organize::apply(&idx, &plan, &a.plan)?;
            println!("uygulandı: {} işlem · {} atlandı · geri almak için: dizin undo {}", rep.applied, rep.skipped.len(), rep.batch_id);
        }
        return Ok(());
    }
    let root_id = match a.root_id {
        Some(r) => r,
        None => idx.roots()?.first().map(|r| r.id).ok_or_else(|| anyhow::anyhow!("kök yok"))?,
    };
    let mm = crate::cmds_ai::manager();
    let profile = crate::cmds_ai::resolve_profile(&mm, a.profile.as_deref())?;
    let session = if a.template_names || profile == dizin_core::Profile::Klasik || !mm.all_present(profile) {
        None
    } else {
        Some(dizin_pipeline::AiSession::start_or_attach(&mm, profile, a.log.clone()).await?)
    };
    let t = Instant::now();
    let params = dizin_pipeline::OrganizeParams { min_cluster_size: a.min_cluster_size, ..Default::default() };
    let mut last = Instant::now();
    let props = dizin_pipeline::organize::propose(&idx, session.as_ref().map(|s| &s.client), root_id, &a.prefix, &params, |phase, d, tot| {
        if last.elapsed().as_millis() > 300 {
            eprint!("\r  {phase} {d}/{tot}   ");
            let _ = std::io::stderr().flush();
            last = Instant::now();
        }
    })
    .await?;
    eprint!("\r");
    if let Some(s) = session {
        s.close().await;
    }
    if a.json {
        println!("{}", serde_json::to_string_pretty(&props)?);
        return Ok(());
    }
    for p in &props {
        let target = if p.noise { String::new() } else { format!("  → {}", p.suggested_folder) };
        println!("#{:<4} {:>4} dosya  {}{}", p.cluster_id, p.size, p.name, target);
        println!("       {} · baskın: {} (%{:.0}) · {}{} · ad: {}", p.reason, p.dominant_category.as_deref().unwrap_or("-"), p.dominant_share * 100.0, p.year_min.map(|y| y.to_string()).unwrap_or_default(), p.year_max.filter(|y| Some(*y) != p.year_min).map(|y| format!("–{y}")).unwrap_or_default(), p.named_by);
        println!("       örn: {}", p.reps.iter().take(4).map(|f| f.name.chars().take(38).collect::<String>()).collect::<Vec<_>>().join(" · "));
    }
    let clustered: usize = props.iter().filter(|p| !p.noise).map(|p| p.size).sum();
    let noise: usize = props.iter().filter(|p| p.noise).map(|p| p.size).sum();
    eprintln!("{} küme · {} dosya kümelendi · {} 'Diğer' · {} ms", props.iter().filter(|p| !p.noise).count(), clustered, noise, t.elapsed().as_millis());
    Ok(())
}
