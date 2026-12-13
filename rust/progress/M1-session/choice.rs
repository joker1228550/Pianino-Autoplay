//! A captured Continue row and "restore latest" have different identities.
//! This model only prepares a document. The caller owns the actual transition.
use crate::{
    library::{Id, Library, Song},
    notes::Book,
};
use pianino_preview::RATE;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
    pub id: Id,
    pub digest: [u8; 32],
    pub frame: u64,
}

pub struct Ready {
    pub song: Song,
    pub book: Book,
    pub frame: u64,
}

#[derive(Clone, Copy)]
pub enum Request {
    Latest,
    Displayed(Choice),
}

impl Request {
    pub fn resolve(self, latest: Option<Choice>) -> Option<Choice> {
        match self {
            Self::Displayed(shown) => Some(shown),
            Self::Latest => latest,
        }
    }
}

impl Choice {
    pub fn prepare(
        self,
        library: &Library,
        read: impl FnOnce(&Path) -> Result<(Book, [u8; 32]), String>,
    ) -> Result<Ready, String> {
        // A relocation is allowed. Re-read the path belonging to the original
        // ID, and verify the digest of the exact bytes used by the reader.
        let song = library
            .songs()
            .iter()
            .find(|s| s.id == self.id && s.digest == self.digest)
            .ok_or("Сохранённая запись недоступна или изменилась.")?;
        let (book, digest) = read(&song.path)?;
        if digest != self.digest {
            return Err("Содержимое композиции изменилось после сохранения сеанса.".into());
        }
        let duration = book.project.song().duration_us;
        if u128::from(self.frame) * 1_000_000 > u128::from(duration) * u128::from(RATE) {
            return Err("Сохранённая позиция находится за концом композиции.".into());
        }
        Ok(Ready {
            song: song.clone(),
            book,
            frame: self.frame,
        })
    }
}
