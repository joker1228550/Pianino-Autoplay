//! Optional publication after the input owner has confirmed cleanup. Store
//! failures never change the returned score, output receipt or outcome.
use crate::{
    acapella::{game_performance::payload::Summary, input::game_supervisor::performance::Finished},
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
    Saved(Receipt),
    Failed(String),
}

pub(crate) fn publish(
    result: &Finished,
    summary: Summary,
    destination: Option<&Destination>,
) -> Publication {
    if !result.program_clean() || !result.lease_clean() || result.storage_error() {
        return Publication::Unavailable;
    }
    let publication = (|| {
        let Some(mut detail) = result.review()? else {
            return Ok(None);
        };
        if detail.context
            != (Context {
                source_digest: summary.source_digest,
                project_digest: summary.project_digest,
                input_digest: summary.input_digest,
            })
            || crate::review_archive::plan_identity(&detail.snapshot.plan)?
                != summary.review_plan_digest
            || detail.snapshot.score != result.progress().score()
            || detail.snapshot.outcome != result.outcome()
        {
            return Err("Игровой разбор относится к другой партии.");
        }
        let destination =
            destination.ok_or("Папка истории недоступна; игровой разбор не сохранён.")?;
        if !destination.root.is_absolute() {
            return Err("Папка истории недоступна; игровой разбор не сохранён.");
        }
        detail.title = destination.title.clone();
        detail.validate()?;
        Store::open(destination.root.join("AttemptReviews"))?
            .save(&detail)
            .map(Some)
    })();
    match publication {
        Ok(Some(receipt)) => Publication::Saved(receipt),
        Ok(None) => Publication::Unavailable,
        Err(error) => Publication::Failed(error.into()),
    }
}
