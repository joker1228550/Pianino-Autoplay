//! Bind ordinary project preparation to its owner and exact public result.
//! No disk I/O, accepted-state flag, endpoint or live input is introduced.
use super::{Layout, Report, Review};
use pianino_midi::{Project, ProjectSnapshot, SongIdentity, project_file::Sha256};
use std::{collections::HashMap, sync::Arc};

const BAD: &str = "Не удалось привязать подготовленную партию к документу";

#[derive(Debug)]
pub(super) struct Prepared {
    project: ProjectSnapshot,
    layout: Layout,
    song: SongIdentity,
    report: Report,
    sources: [u8; 32],
}

impl Prepared {
    pub fn new(review: &Review, project: &Project, layout: &Layout) -> Result<Self, &'static str> {
        Ok(Self {
            project: project.snapshot(),
            layout: *layout,
            song: SongIdentity::new(&review.song)?,
            report: review.report.clone(),
            sources: source_identity(review)?,
        })
    }

    pub fn matches(&self, review: &Review, project: &Project, layout: &Layout) -> bool {
        self.project.matches(project)
            && self.layout == *layout
            && self.report == review.report
            && self.song.matches(&review.song)
            && source_identity(review).is_ok_and(|digest| digest == self.sources)
    }
}

fn source_identity(review: &Review) -> Result<[u8; 32], &'static str> {
    if review.sources.len() != review.song.notes.len()
        || review.generated.len() != review.song.notes.len()
        || review.sources.len() > pianino_midi::MAX_NOTES
    {
        return Err(BAD);
    }
    let mut hash = Sha256::new();
    hash.update(b"PN-REVIEW-SOURCES-1").map_err(|_| BAD)?;
    hash.update(&(review.sources.len() as u64).to_le_bytes())
        .map_err(|_| BAD)?;
    // Long authored holds can reuse a large source group for many generated
    // attacks. Hash each immutable Arc once, not the Cartesian expansion.
    // Pointer values are only in-call cache keys, never part of the identity.
    let mut groups = HashMap::<*const usize, [u8; 32]>::new();
    for (source, generated) in review.sources.iter().zip(&review.generated) {
        let key = Arc::as_ptr(source) as *const usize;
        let digest = match groups.get(&key) {
            Some(digest) => *digest,
            None => {
                if source.len() > pianino_midi::MAX_NOTES {
                    return Err(BAD);
                }
                let mut group = Sha256::new();
                group
                    .update(&(source.len() as u64).to_le_bytes())
                    .map_err(|_| BAD)?;
                for id in source.iter() {
                    group.update(&(*id as u64).to_le_bytes()).map_err(|_| BAD)?;
                }
                let digest = group.finish();
                groups.insert(key, digest);
                digest
            }
        };
        hash.update(&digest).map_err(|_| BAD)?;
        hash.update(&[u8::from(*generated)]).map_err(|_| BAD)?;
    }
    Ok(hash.finish())
}
