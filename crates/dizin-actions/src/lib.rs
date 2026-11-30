//! Action Engine (spec v0.2 §10.2): plan → (onay) → uygula → geri alma günlüğü.
//! Yalnızca taşı / yeniden adlandır / klasör oluştur / çöp kutusu. Hedef daima kökün altında, üzerine yazma yok,
//! uygulama öncesi yeniden doğrulama, geri alma ters sırayla. LLM bu crate'e hiç dokunmaz.

use anyhow::{Context, Result, bail};
use dizin_core::text::nfc;
use dizin_index::Index;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

/// Öneriye dahil edilmeyen / taşınmayan korumalı dizinler (spec §10.2: bir projeyi dağıtmak felaket olur).
pub const PROTECTED_DIRS: &[&str] = &[".git", ".svn", ".hg", "node_modules", "target", ".venv", "venv", "__pycache__"];
pub const PROTECTED_BUNDLE_EXTS: &[&str] = &["app", "bundle", "framework", "xcodeproj", "photoslibrary"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActionKind {
    Move,
    Rename,
    Mkdir,
    Trash,
}

impl ActionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ActionKind::Move => "move",
            ActionKind::Rename => "rename",
            ActionKind::Mkdir => "mkdir",
            ActionKind::Trash => "trash",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "move" => Some(Self::Move),
            "rename" => Some(Self::Rename),
            "mkdir" => Some(Self::Mkdir),
            "trash" => Some(Self::Trash),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlannedAction {
    pub kind: ActionKind,
    pub src: PathBuf,
    pub dst: Option<PathBuf>,
    /// Plan anındaki (boyut, mtime ms); uygulamada değiştiyse atlanır.
    pub expect: Option<(u64, i64)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Plan {
    pub batch_id: String,
    pub root: PathBuf,
    pub actions: Vec<PlannedAction>,
    pub skipped: Vec<(PathBuf, String)>,
}

impl Plan {
    pub fn moves(&self) -> usize {
        self.actions.iter().filter(|a| matches!(a.kind, ActionKind::Move | ActionKind::Rename)).count()
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ApplyReport {
    pub batch_id: String,
    /// Uygulanan tüm satırlar (mkdir dahil)
    pub applied: usize,
    /// Yalnızca taşıma / yeniden adlandırma / çöp
    pub moved: usize,
    pub skipped: Vec<(PathBuf, String)>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Batch {
    pub batch_id: String,
    pub applied_at: i64,
    pub count: usize,
    pub undone: usize,
    pub kinds: Vec<(String, usize)>,
    pub sample: Vec<String>,
}

fn new_batch_id() -> String {
    use rand::Rng;
    let suffix: String = rand::thread_rng().sample_iter(&rand::distributions::Alphanumeric).take(4).map(char::from).collect();
    format!("b{}-{}", dizin_index::now_ms(), suffix.to_lowercase())
}

fn file_meta(p: &Path) -> Option<(u64, i64)> {
    let m = std::fs::metadata(p).ok()?;
    let mtime = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as i64;
    Some((m.len(), mtime))
}

/// Yol kökün altında mı ve `..` içermiyor mu.
pub fn within_root(root: &Path, p: &Path) -> bool {
    if p.components().any(|c| matches!(c, Component::ParentDir)) {
        return false;
    }
    p.starts_with(root)
}

/// Korumalı dizin veya paket içinde mi (kökün kendisi hariç).
pub fn is_protected(root: &Path, p: &Path) -> bool {
    let Ok(rel) = p.strip_prefix(root) else { return true };
    rel.components().any(|c| {
        let s = c.as_os_str().to_string_lossy();
        PROTECTED_DIRS.contains(&s.as_ref()) || s.rsplit_once('.').map(|(_, e)| PROTECTED_BUNDLE_EXTS.contains(&e.to_ascii_lowercase().as_str())).unwrap_or(false)
    })
}

/// Ad çakışmasında `ad (2).uzantı`, `ad (3).uzantı`… (dosya sisteminde ve planda boş ilk ad).
fn unique_name(dir: &Path, name: &str, taken: &HashSet<PathBuf>) -> PathBuf {
    let candidate = dir.join(name);
    if !candidate.exists() && !taken.contains(&candidate) {
        return candidate;
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (name.to_string(), String::new()),
    };
    for n in 2..10_000 {
        let c = dir.join(format!("{stem} ({n}){ext}"));
        if !c.exists() && !taken.contains(&c) {
            return c;
        }
    }
    dir.join(format!("{stem} ({}){ext}", dizin_index::now_ms()))
}

/// Taşıma planı: her (mutlak kaynak dosya, köke göre hedef klasör) çifti için doğrulama + mkdir + move.
/// Kaynak yoksa/dosya değilse, kök dışındaysa, korumalıysa veya hedef kök dışına çıkıyorsa `skipped`'a düşer.
pub fn plan_moves(root: &Path, moves: &[(PathBuf, String)]) -> Plan {
    let root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let mut plan = Plan { batch_id: new_batch_id(), root: root.clone(), actions: Vec::new(), skipped: Vec::new() };
    let mut mkdirs: HashSet<PathBuf> = HashSet::new();
    let mut taken: HashSet<PathBuf> = HashSet::new();
    for (src, dst_dir_rel) in moves {
        let src = PathBuf::from(nfc(&src.to_string_lossy()));
        if !src.is_file() {
            plan.skipped.push((src, "dosya yok".into()));
            continue;
        }
        if !within_root(&root, &src) {
            plan.skipped.push((src, "kök dışında".into()));
            continue;
        }
        if is_protected(&root, &src) {
            plan.skipped.push((src, "korumalı dizin (.git/.app/node_modules…)".into()));
            continue;
        }
        let dst_dir = root.join(nfc(dst_dir_rel.trim_matches('/')));
        if !within_root(&root, &dst_dir) {
            plan.skipped.push((src, "hedef kök dışında".into()));
            continue;
        }
        if is_protected(&root, &dst_dir) {
            plan.skipped.push((src, "hedef korumalı dizin".into()));
            continue;
        }
        if src.parent() == Some(dst_dir.as_path()) {
            plan.skipped.push((src, "zaten hedef klasörde".into()));
            continue;
        }
        // Eksik ara dizinler için mkdir (köke kadar)
        let mut d = dst_dir.clone();
        let mut chain = Vec::new();
        while d != root && !d.exists() && !mkdirs.contains(&d) {
            chain.push(d.clone());
            match d.parent() {
                Some(p) => d = p.to_path_buf(),
                None => break,
            }
        }
        for d in chain.into_iter().rev() {
            mkdirs.insert(d.clone());
            plan.actions.push(PlannedAction { kind: ActionKind::Mkdir, src: d, dst: None, expect: None });
        }
        let name = src.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let dst = unique_name(&dst_dir, &name, &taken);
        taken.insert(dst.clone());
        plan.actions.push(PlannedAction { kind: ActionKind::Move, src: src.clone(), dst: Some(dst), expect: file_meta(&src) });
    }
    plan
}

/// Yeniden adlandırma planı (aynı klasörde ad değişikliği).
pub fn plan_renames(root: &Path, renames: &[(PathBuf, String)]) -> Plan {
    let root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let mut plan = Plan { batch_id: new_batch_id(), root: root.clone(), actions: Vec::new(), skipped: Vec::new() };
    let mut taken = HashSet::new();
    for (src, new_name) in renames {
        let src = PathBuf::from(nfc(&src.to_string_lossy()));
        if !src.is_file() || !within_root(&root, &src) || is_protected(&root, &src) {
            plan.skipped.push((src, "geçersiz kaynak".into()));
            continue;
        }
        let new_name = new_name.trim();
        if new_name.is_empty() || new_name.contains(['/', '\\']) || new_name == "." || new_name == ".." {
            plan.skipped.push((src, "geçersiz ad".into()));
            continue;
        }
        let dir = src.parent().unwrap_or(&root).to_path_buf();
        let dst = unique_name(&dir, &nfc(new_name), &taken);
        if dst == src {
            plan.skipped.push((src, "ad aynı".into()));
            continue;
        }
        taken.insert(dst.clone());
        plan.actions.push(PlannedAction { kind: ActionKind::Rename, src: src.clone(), dst: Some(dst), expect: file_meta(&src) });
    }
    plan
}

/// Çöp kutusu planı (kalıcı silme yok).
pub fn plan_trash(root: &Path, files: &[PathBuf]) -> Plan {
    let root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let mut plan = Plan { batch_id: new_batch_id(), root: root.clone(), actions: Vec::new(), skipped: Vec::new() };
    for f in files {
        let f = PathBuf::from(nfc(&f.to_string_lossy()));
        if !f.is_file() || !within_root(&root, &f) || is_protected(&root, &f) {
            plan.skipped.push((f, "geçersiz kaynak".into()));
            continue;
        }
        plan.actions.push(PlannedAction { kind: ActionKind::Trash, src: f.clone(), dst: None, expect: file_meta(&f) });
    }
    plan
}

fn record(idx: &Index, batch_id: &str, kind: ActionKind, src: &Path, dst: Option<&Path>) -> Result<()> {
    idx.conn().execute(
        "INSERT INTO actions(batch_id, kind, src, dst, applied_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![batch_id, kind.as_str(), src.to_string_lossy(), dst.map(|d| d.to_string_lossy().to_string()), dizin_index::now_ms()],
    )?;
    Ok(())
}

fn move_path(src: &Path, dst: &Path) -> Result<()> {
    if dst.exists() {
        bail!("hedef zaten var: {}", dst.display());
    }
    match std::fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(_) => {
            // Farklı bölüm: kopyala + sil
            std::fs::copy(src, dst).with_context(|| format!("kopyalama: {}", src.display()))?;
            std::fs::remove_file(src)?;
            Ok(())
        }
    }
}

/// İndeksteki kaydı yeni yola taşır (varsa); dosya kökün altında olmalı.
fn index_rename(idx: &Index, root: &Path, src: &Path, dst: &Path) {
    if let Ok(Some(f)) = idx.find_by_abs_path(src)
        && let Ok(rel) = dst.strip_prefix(root) {
            let rel = rel.to_string_lossy().replace('\\', "/");
            if let Err(e) = idx.rename_file(f.id, &rel) {
                tracing::warn!("indeks yeniden adlandırma: {e:#}");
            }
        }
}

/// Planı uygular: her satır önce yeniden doğrulanır (dosya hâlâ orada mı, boyut/mtime aynı mı); değiştiyse atlanır ve raporlanır.
/// Batch atomik değildir ama her uygulanan satır `actions`'a yazılır → geri alma daima tamdır.
pub fn apply(idx: &Index, plan: &Plan) -> Result<ApplyReport> {
    let mut rep = ApplyReport { batch_id: plan.batch_id.clone(), ..Default::default() };
    for a in &plan.actions {
        match a.kind {
            ActionKind::Mkdir => {
                if a.src.exists() {
                    continue;
                }
                match std::fs::create_dir_all(&a.src) {
                    Ok(()) => {
                        record(idx, &plan.batch_id, ActionKind::Mkdir, &a.src, None)?;
                        rep.applied += 1;
                    }
                    Err(e) => rep.skipped.push((a.src.clone(), format!("klasör oluşturulamadı: {e}"))),
                }
            }
            ActionKind::Move | ActionKind::Rename => {
                let Some(dst) = &a.dst else { continue };
                if !a.src.is_file() {
                    rep.skipped.push((a.src.clone(), "dosya artık yok".into()));
                    continue;
                }
                if let Some(exp) = a.expect
                    && file_meta(&a.src) != Some(exp) {
                        rep.skipped.push((a.src.clone(), "plan sonrası değişmiş".into()));
                        continue;
                    }
                if !within_root(&plan.root, dst) || dst.exists() {
                    rep.skipped.push((a.src.clone(), "hedef geçersiz veya dolu".into()));
                    continue;
                }
                match move_path(&a.src, dst) {
                    Ok(()) => {
                        record(idx, &plan.batch_id, a.kind, &a.src, Some(dst))?;
                        index_rename(idx, &plan.root, &a.src, dst);
                        rep.applied += 1;
                        rep.moved += 1;
                    }
                    Err(e) => rep.skipped.push((a.src.clone(), format!("{e:#}"))),
                }
            }
            ActionKind::Trash => {
                if !a.src.is_file() {
                    rep.skipped.push((a.src.clone(), "dosya artık yok".into()));
                    continue;
                }
                match trash::delete(&a.src) {
                    Ok(()) => {
                        record(idx, &plan.batch_id, ActionKind::Trash, &a.src, None)?;
                        if let Ok(Some(f)) = idx.find_by_abs_path(&a.src) {
                            let _ = idx.mark_deleted_by_path(f.root_id, &f.rel_path);
                        }
                        rep.applied += 1;
                        rep.moved += 1;
                    }
                    Err(e) => rep.skipped.push((a.src.clone(), format!("çöpe gönderilemedi: {e}"))),
                }
            }
        }
    }
    Ok(rep)
}

/// Batch'i ters sırayla geri alır. Taşıma/yeniden adlandırma geri döner (kaynakta başka dosya varsa atlanır),
/// boş kalan klasörler silinir, çöpe gönderilenler geri alınamaz (kullanıcıya çöp kutusundan geri yükleme söylenir).
pub fn undo(idx: &Index, batch_id: &str) -> Result<ApplyReport> {
    let rows: Vec<(i64, String, String, Option<String>)> = {
        let mut st = idx.conn().prepare("SELECT id, kind, src, dst FROM actions WHERE batch_id = ?1 AND undone_at IS NULL ORDER BY id DESC")?;
        let r = st.query_map([batch_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
        r.collect::<std::result::Result<Vec<_>, _>>()?
    };
    if rows.is_empty() {
        bail!("geri alınacak işlem yok: {batch_id}");
    }
    let root: Option<PathBuf> = idx.roots()?.into_iter().map(|r| PathBuf::from(r.path)).find(|r| Path::new(&rows[0].2).starts_with(r));
    let mut rep = ApplyReport { batch_id: batch_id.to_string(), ..Default::default() };
    for (id, kind, src, dst) in rows {
        let src = PathBuf::from(&src);
        let done = match ActionKind::parse(&kind) {
            Some(ActionKind::Move) | Some(ActionKind::Rename) => {
                let dst = PathBuf::from(dst.unwrap_or_default());
                if !dst.is_file() {
                    rep.skipped.push((dst.clone(), "taşınan dosya artık yok".into()));
                    false
                } else if src.exists() {
                    rep.skipped.push((dst.clone(), "kaynakta başka dosya var".into()));
                    false
                } else {
                    if let Some(parent) = src.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    match move_path(&dst, &src) {
                        Ok(()) => {
                            if let Some(root) = &root {
                                index_rename(idx, root, &dst, &src);
                            }
                            true
                        }
                        Err(e) => {
                            rep.skipped.push((dst.clone(), format!("{e:#}")));
                            false
                        }
                    }
                }
            }
            Some(ActionKind::Mkdir) => {
                // Yalnızca boşsa sil
                match std::fs::read_dir(&src).map(|mut d| d.next().is_none()) {
                    Ok(true) => std::fs::remove_dir(&src).is_ok(),
                    _ => {
                        rep.skipped.push((src.clone(), "klasör boş değil".into()));
                        false
                    }
                }
            }
            Some(ActionKind::Trash) => {
                rep.skipped.push((src.clone(), "çöp kutusundan elle geri yükleyin".into()));
                false
            }
            None => false,
        };
        if done {
            idx.conn().execute("UPDATE actions SET undone_at = ?1 WHERE id = ?2", params![dizin_index::now_ms(), id])?;
            rep.applied += 1;
            if kind != "mkdir" {
                rep.moved += 1;
            }
        }
    }
    Ok(rep)
}

/// Batch listesi (yeniden eskiye).
pub fn list_batches(idx: &Index, limit: usize) -> Result<Vec<Batch>> {
    let mut st = idx.conn().prepare(
        "SELECT batch_id, MIN(applied_at), COUNT(*), SUM(CASE WHEN undone_at IS NOT NULL THEN 1 ELSE 0 END) FROM actions GROUP BY batch_id ORDER BY 2 DESC LIMIT ?1",
    )?;
    let rows = st.query_map([limit as i64], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?)))?;
    let mut out = Vec::new();
    for row in rows {
        let (batch_id, applied_at, count, undone) = row?;
        let kinds: Vec<(String, usize)> = {
            let mut st = idx.conn().prepare("SELECT kind, COUNT(*) FROM actions WHERE batch_id = ?1 GROUP BY kind")?;
            st.query_map([&batch_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as usize)))?.collect::<std::result::Result<Vec<_>, _>>()?
        };
        let sample: Vec<String> = {
            let mut st = idx.conn().prepare("SELECT src FROM actions WHERE batch_id = ?1 AND kind <> 'mkdir' ORDER BY id LIMIT 3")?;
            st.query_map([&batch_id], |r| r.get::<_, String>(0))?.filter_map(|s| s.ok()).map(|s| Path::new(&s).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or(s)).collect()
        };
        out.push(Batch { batch_id, applied_at, count: count as usize, undone: undone as usize, kinds, sample });
    }
    Ok(out)
}

pub fn batch_exists(idx: &Index, batch_id: &str) -> Result<bool> {
    Ok(idx.conn().query_row("SELECT 1 FROM actions WHERE batch_id = ?1 LIMIT 1", [batch_id], |_| Ok(())).optional()?.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use dizin_index::{ContentInput, FileInput};

    fn setup() -> (tempfile::TempDir, Index, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let idx = Index::open_in_memory().unwrap();
        idx.add_root(&root).unwrap();
        (dir, idx, root)
    }

    fn mk(root: &Path, rel: &str, body: &str) -> PathBuf {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, body).unwrap();
        p
    }

    fn index_file(idx: &Index, root: &Path, rel: &str) -> i64 {
        let rid = idx.roots().unwrap()[0].id;
        let name = rel.rsplit('/').next().unwrap();
        let id = idx.upsert_file(rid, &FileInput { rel_path: rel, name, ext: Some("txt"), size: 1, mtime_ms: 1, ctime_ms: None, inode: None, kind: "document" }, 1).unwrap().id();
        idx.set_content(id, &ContentInput { text_excerpt: Some(format!("içerik {name}")), ..Default::default() }).unwrap();
        let _ = root;
        id
    }

    #[test]
    fn plan_apply_undo_roundtrip() {
        let (_d, idx, root) = setup();
        let a = mk(&root, "a.txt", "fatura a");
        let b = mk(&root, "b.txt", "fatura b");
        mk(&root, "Faturalar/2025/b.txt", "eski"); // çakışma
        let ida = index_file(&idx, &root, "a.txt");
        index_file(&idx, &root, "b.txt");
        let plan = plan_moves(&root, &[(a.clone(), "Faturalar/2025".into()), (b.clone(), "Faturalar/2025".into())]);
        assert_eq!(plan.moves(), 2);
        assert!(plan.skipped.is_empty());
        assert_eq!(plan.actions.iter().filter(|x| x.kind == ActionKind::Mkdir).count(), 0, "klasör zaten var");
        let rep = apply(&idx, &plan).unwrap();
        assert_eq!(rep.applied, 2, "{:?}", rep.skipped);
        assert!(root.join("Faturalar/2025/a.txt").is_file());
        assert!(root.join("Faturalar/2025/b (2).txt").is_file(), "çakışmada (2) eki");
        assert!(!a.exists());
        // İndeks güncellendi, içerik korundu
        let f = idx.get_file(ida).unwrap().unwrap();
        assert_eq!(f.rel_path, "Faturalar/2025/a.txt");
        assert!(idx.get_content(ida).unwrap().unwrap().1.is_some());
        // Geri al
        let batches = list_batches(&idx, 10).unwrap();
        assert_eq!(batches.len(), 1);
        let u = undo(&idx, &plan.batch_id).unwrap();
        assert_eq!(u.applied, 2, "{:?}", u.skipped);
        assert!(a.is_file() && b.is_file());
        assert_eq!(idx.get_file(ida).unwrap().unwrap().rel_path, "a.txt");
        assert_eq!(list_batches(&idx, 10).unwrap()[0].undone, 2);
        assert!(undo(&idx, &plan.batch_id).is_err(), "ikinci geri alma yok");
    }

    #[test]
    fn mkdir_chain_and_undo_removes_empty_dirs() {
        let (_d, idx, root) = setup();
        let a = mk(&root, "x.txt", "x");
        let plan = plan_moves(&root, &[(a.clone(), "Yeni/Alt/Klasör".into())]);
        assert_eq!(plan.actions.iter().filter(|x| x.kind == ActionKind::Mkdir).count(), 3);
        apply(&idx, &plan).unwrap();
        assert!(root.join("Yeni/Alt/Klasör/x.txt").is_file());
        let u = undo(&idx, &plan.batch_id).unwrap();
        assert_eq!(u.applied, 4);
        assert!(!root.join("Yeni").exists());
    }

    #[test]
    fn safety_rules() {
        let (_d, idx, root) = setup();
        let ok = mk(&root, "ok.txt", "1");
        let git = mk(&root, "proje/.git/config", "1");
        let app = mk(&root, "Foo.app/Contents/Info.plist", "1");
        let outside = tempfile::NamedTempFile::new().unwrap();
        let plan = plan_moves(&root, &[
            (ok.clone(), "../disari".into()),
            (git, "Belgeler".into()),
            (app, "Belgeler".into()),
            (outside.path().to_path_buf(), "Belgeler".into()),
            (ok.clone(), "".into()),
        ]);
        assert_eq!(plan.actions.len(), 0);
        assert_eq!(plan.skipped.len(), 5, "{:?}", plan.skipped);
        // Uygulama öncesi değişen dosya atlanır
        let plan = plan_moves(&root, &[(ok.clone(), "Belgeler".into())]);
        std::fs::write(&ok, "değişti — farklı boyut").unwrap();
        let rep = apply(&idx, &plan).unwrap();
        assert_eq!(rep.applied, 1, "yalnızca mkdir; {:?}", rep.skipped); // mkdir uygulandı, taşıma atlandı
        assert!(rep.skipped.iter().any(|(_, r)| r.contains("değişmiş")));
        assert!(ok.is_file());
    }

    #[test]
    fn rename_plan() {
        let (_d, idx, root) = setup();
        let a = mk(&root, "IMG_0001.txt", "1");
        mk(&root, "Kira Sözleşmesi.txt", "2");
        let plan = plan_renames(&root, &[(a.clone(), "Kira Sözleşmesi.txt".into()), (a.clone(), "sub/dir.txt".into())]);
        assert_eq!(plan.actions.len(), 1);
        assert_eq!(plan.skipped.len(), 1);
        let rep = apply(&idx, &plan).unwrap();
        assert_eq!(rep.applied, 1);
        assert!(root.join("Kira Sözleşmesi (2).txt").is_file());
    }
}
