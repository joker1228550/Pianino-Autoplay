//! An explicit result-to-history link. Titles, row order and the newest
//! archive never substitute for the saved receipt and frozen game context.
use super::{Detail, Receipt, Summary, attempt_review};
use attempt_review::Context;
use pianino_preview::practice::ReviewMode;

const CHANGED: &str = "Сохранённый игровой разбор недоступен или изменился. Обновите историю и выберите запись заново.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ReviewLink {
    receipt: Receipt,
    context: Context,
    plan: [u8; 32],
}

impl ReviewLink {
    pub fn game(receipt: Receipt, context: Context, plan: [u8; 32]) -> Result<Self, &'static str> {
        if receipt.id == 0
            || receipt.digest == [0; 32]
            || receipt.bytes == 0
            || receipt.bytes > attempt_review::MAX_BYTES as u64
            || [
                context.source_digest,
                context.project_digest,
                context.input_digest,
                plan,
            ]
            .contains(&[0; 32])
        {
            return Err(CHANGED);
        }
        Ok(Self {
            receipt,
            context,
            plan,
        })
    }

    /// The caller reads the current catalogue first. Missing, changed or
    /// duplicated identity leaves no selected fallback row.
    pub fn locate(&self, rows: &[Summary]) -> Result<usize, &'static str> {
        let mut found = rows.iter().enumerate().filter(|(_, row)| {
            row.receipt == self.receipt
                && row.context == self.context
                && row.mode == ReviewMode::GameFixed
                && row.plan_digest == self.plan
        });
        let (index, _) = found.next().ok_or(CHANGED)?;
        if found.next().is_some()
            || rows
                .iter()
                .filter(|row| row.receipt.id == self.receipt.id)
                .count()
                != 1
        {
            return Err(CHANGED);
        }
        Ok(index)
    }

    /// Recheck after the asynchronous exact-receipt read. The existing
    /// archive reader has already checked all stored bytes and their digest.
    pub fn accepts(&self, receipt: &Receipt, detail: &Detail) -> Result<(), &'static str> {
        if receipt != &self.receipt
            || detail.id != self.receipt.id
            || detail.context != self.context
            || detail.snapshot.plan.mode != ReviewMode::GameFixed
            || attempt_review::plan_identity(&detail.snapshot.plan)? != self.plan
        {
            return Err(CHANGED);
        }
        Ok(())
    }
}
