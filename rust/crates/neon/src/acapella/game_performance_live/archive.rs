//! Optional publication after the input owner has confirmed cleanup. Store
//! failures never change the returned score, output receipt or outcome.
use crate::{
    acapella::{
        game_performance::payload::{ReviewContract, Summary},
        input::game_supervisor::performance::Finished,
    },
    review_archive::{Context, Receipt, Store},
};
use std::path::PathBuf;

pub struct Destination {
    pub root: PathBuf,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Publication {
    Unavailable,
    Saved {
        receipt: Receipt,
        /// Identity of the actual final per-phrase plan, retained once by
        /// the worker. UI navigation never decodes an archive on its timer.
        plan_digest: [u8; 32],
    },
    Failed(String),
}

pub(crate) fn publish(
    result: &Finished,
    summary: Summary,
    contract: &ReviewContract,
    destination: Option<&Destination>,
) -> Publication {
    if !result.program_clean() || !result.lease_clean() || result.storage_error() {
        return Publication::Unavailable;
    }
    let publication = (|| {
        if contract.summary() != summary {
            return Err("Игровой разбор относится к другой подготовке.");
        }
        let Some(mut detail) = result.review()? else {
            return Ok(None);
        };
        if detail.context
            != (Context {
                source_digest: summary.source_digest,
                project_digest: summary.project_digest,
                input_digest: summary.input_digest,
            })
            || detail.snapshot.score != result.progress().score()
            || detail.snapshot.outcome != result.outcome()
        {
            return Err("Игровой разбор относится к другой партии.");
        }
        contract.validate_review_plan(&detail.snapshot.plan)?;
        let plan_digest = crate::review_archive::plan_identity(&detail.snapshot.plan)?;
        let destination =
            destination.ok_or("Папка истории недоступна; игровой разбор не сохранён.")?;
        if !destination.root.is_absolute() {
            return Err("Папка истории недоступна; игровой разбор не сохранён.");
        }
        detail.title = destination.title.clone();
        detail.validate()?;
        Store::open(destination.root.join("AttemptReviews"))?
            .save(&detail)
            .map(|receipt| Some((receipt, plan_digest)))
    })();
    match publication {
        Ok(Some((receipt, plan_digest))) => Publication::Saved {
            receipt,
            plan_digest,
        },
        Ok(None) => Publication::Unavailable,
        Err(error) => Publication::Failed(error.into()),
    }
}
