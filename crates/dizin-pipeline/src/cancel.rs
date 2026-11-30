//! İptal bayrağı: uzun işler (tarama, çıkarma, embedding, etiket) adım aralarında bakar; bayrak kalkınca
//! kaldığı yerde [`Cancelled`] hatasıyla döner. Kiralanmış ama işlenmemiş işler kuyruğa geri bırakılır,
//! o ana kadar yazılanlar korunur (kısmi tarama commit edilir, `mark_unseen_deleted` çalışmaz).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Debug, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    pub fn reset(&self) {
        self.0.store(false, Ordering::SeqCst);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
    /// Ham bayrak (ör. `ScanOptions::cancel`).
    pub fn flag(&self) -> Arc<AtomicBool> {
        self.0.clone()
    }
    /// Bayrak kalkmışsa `Err(Cancelled)`.
    pub fn check(&self) -> anyhow::Result<()> {
        if self.is_cancelled() { Err(Cancelled.into()) } else { Ok(()) }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cancelled;

impl std::fmt::Display for Cancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("iptal edildi")
    }
}
impl std::error::Error for Cancelled {}

/// Hata zincirinin herhangi bir halkası iptal mi? (`context()` ile sarılmış olsa da yakalar)
pub fn was_cancelled(err: &anyhow::Error) -> bool {
    err.chain().any(|e| e.downcast_ref::<Cancelled>().is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Context;

    #[test]
    fn check_and_detect() {
        let c = Cancel::new();
        assert!(c.check().is_ok());
        c.cancel();
        let e = c.check().unwrap_err();
        assert!(was_cancelled(&e));
        let wrapped: anyhow::Result<()> = Err(e).context("tarama");
        assert!(was_cancelled(&wrapped.unwrap_err()));
        c.reset();
        assert!(c.check().is_ok());
        assert!(!was_cancelled(&anyhow::anyhow!("başka")));
    }
}
