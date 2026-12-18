//! WordPress search results from the same `music_sheet` endpoint as 3.18.7.
//! An empty JSON array is a real empty result; it never triggers HTML scraping.
use super::html;
use crate::catalog::{Failure, Item, Page, Query, SourceId};
use pianino_midi::legacy::JsonReader;
use std::collections::HashSet;

pub(super) fn parse(query: &Query, json: &str) -> Result<Page, Failure> {
    let mut reader = JsonReader::new(json);
    let mut page = Page::new(query);
    let mut seen = HashSet::new();
    let mut count = 0usize;
    let mut limit = false;
    reader
        .array(|row| {
            count += 1;
            if count > 100 {
                limit = true;
                return Err("Слишком много результатов поиска.");
            }
            let mut url = None;
            let mut title = None;
            row.object(&[], |value, name| {
                match name {
                    "url" => {
                        if !value.null() {
                            let text = value.string()?;
                            if text.len() > 4096 {
                                return Err("Слишком длинная ссылка.");
                            }
                            url = Some(text.into_owned());
                        }
                    }
                    "title" => {
                        if !value.null() {
                            let text = value.string()?;
                            if text.len() > 8192 {
                                return Err("Слишком длинное название.");
                            }
                            title = Some(text.into_owned());
                        }
                    }
                    _ => value.skip(0)?,
                }
                Ok(())
            })?;
            let Some(url) = url else {
                page.unreadable += 1;
                return Ok(());
            };
            let title = html::plain(title.as_deref().unwrap_or(&url), 512);
            match Item::new(SourceId::VirtualPiano, &url, &title) {
                Ok(item) if seen.insert(item.id.clone()) => page.items.push(item),
                Ok(_) => {}
                Err(_) => page.unreadable += 1,
            }
            Ok(())
        })
        .and_then(|_| reader.finish())
        .map_err(|_| {
            if limit {
                Failure::TooLarge
            } else {
                Failure::ChangedMarkup
            }
        })?;
    if count > 0 && page.items.is_empty() && page.unreadable > 0 {
        return Err(Failure::ChangedMarkup);
    }
    // The original integration requests a single, bounded 100-row response.
    // We do not manufacture pagination from the number of returned rows.
    page.has_more = false;
    Ok(page)
}
