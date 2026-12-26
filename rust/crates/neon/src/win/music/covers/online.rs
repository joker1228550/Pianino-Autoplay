//! The network panel owns an independent preview. Only Choose transfers
//! it to the editor draft. Only the editor's Apply may write the profile.
use super::{
    Button, Candidate, Editor, GetKeyState, Handle, Image, Layout, Panel, Picture, Results, Source,
    Target, Work, clipboard, document, failed, invalidate,
};
use crate::{releases::Decision, win::ime};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Field(usize),
    Submit,
    Direct,
    SourcePage,
    Row(usize),
    Prev,
    Next,
    Cancel,
    Choose,
}
use Action::*;

pub struct Online {
    pub(super) owner: u64,
    pub(super) revision: u64,
    pub direct: bool,
    pub from_page: bool,
    pub fields: [String; 3],
    pub focus: Action,
    pub select_all: bool,
    pub page: usize,
    pub selected: Option<usize>,
    pub result: Option<Results>,
    preview: Option<Candidate>,
    surrogate: Option<u16>,
    pub(super) composing: bool,
}

impl Online {
    pub(super) fn new(direct: bool, title: &str) -> Self {
        Self {
            owner: super::next_owner(),
            revision: 0,
            direct,
            from_page: false,
            fields: [
                if direct {
                    String::new()
                } else {
                    title.to_owned()
                },
                String::new(),
                String::new(),
            ],
            focus: Field(0),
            select_all: !direct,
            page: 0,
            selected: None,
            result: None,
            preview: None,
            surrogate: None,
            composing: false,
        }
    }
    pub fn image(&self) -> Option<&Image> {
        self.preview.as_ref()?.image.as_ref()
    }
    pub fn origin(&self) -> Option<&str> {
        self.preview.as_ref()?.origin.as_deref()
    }
    pub(super) fn count(&self) -> usize {
        self.result.as_ref().map_or(0, |r| r.candidates.len())
    }
    fn clear_results(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.result = None;
        self.selected = None;
        self.preview = None;
        self.page = 0;
    }
    fn field(&mut self, i: usize) {
        self.focus = Field(i);
        self.surrogate = None;
        self.select_all = !self.fields[i].is_empty();
    }
    fn navigate(&mut self, back: bool) {
        let mut actions = vec![Field(0)];
        if !self.direct {
            actions.extend([Field(1), Field(2)]);
        }
        actions.push(Submit);
        if self.direct {
            actions.extend([Direct, SourcePage]);
        }
        actions.extend((self.page * 4..(self.page * 4 + 4).min(self.count())).map(Row));
        if self.page > 0 {
            actions.push(Prev);
        }
        if self.page * 4 + 4 < self.count() {
            actions.push(Next);
        }
        actions.push(Cancel);
        if self.preview.is_some() {
            actions.push(Choose);
        }
        let i = actions.iter().position(|a| *a == self.focus).unwrap_or(0);
        let len = actions.len();
        self.focus = actions[(i + if back { len - 1 } else { 1 }) % len];
        self.select_all = false;
        if let Field(i) = self.focus {
            self.field(i);
        }
    }
    fn text(&mut self, value: &str, backspace: bool) -> Result<bool, String> {
        let Field(i) = self.focus else {
            return Ok(false);
        };
        let field = &mut self.fields[i];
        let mut next = if self.select_all {
            String::new()
        } else {
            field.clone()
        };
        if backspace {
            next.pop();
        } else {
            if value.is_empty() {
                return Ok(false);
            }
            if value.chars().any(char::is_control) {
                return Err("Введите текст в одну строку.".into());
            }
            next.push_str(value);
        }
        let limit = if self.direct { 8192 } else { 256 };
        if next.encode_utf16().count() > limit {
            return Err(format!(
                "Слишком длинное поле. Допускается до {limit} знаков."
            ));
        }
        self.select_all = false;
        self.surrogate = None;
        if next == *field {
            return Ok(false);
        }
        *field = next;
        self.clear_results();
        Ok(true)
    }
    fn unit(&mut self, u: u16) -> Option<char> {
        let prev = self.surrogate.take();
        match u {
            0xd800..=0xdbff => {
                self.surrogate = Some(u);
                None
            }
            0xdc00..=0xdfff => char::decode_utf16([prev?, u]).next()?.ok(),
            _ => char::from_u32(u32::from(u)).filter(|c| !c.is_control()),
        }
    }
}
pub(super) fn metric(k: usize, editor: Option<&Editor>) -> isize {
    let panel = editor.and_then(|e| e.online.as_ref());
    match k {
        304 => panel.map_or(0, |v| {
            if v.from_page {
                3
            } else if v.direct {
                2
            } else {
                1
            }
        }),
        305 => panel.map_or(0, |v| v.count() as isize),
        306 => panel.and_then(Online::image).is_some() as isize,
        307 => panel.and_then(|v| v.selected).map_or(0, |i| i as isize + 1),
        308 => editor.and_then(Editor::origin).map_or(0, |s| {
            if s.starts_with("MusicBrainz · ") {
                1
            } else if s.starts_with("Страница · ") || s.starts_with("Изображение страницы · ")
            {
                3
            } else if s == crate::bundle::covers::ARCHIVE_ORIGIN {
                4
            } else {
                2
            }
        }),
        309 => panel
            .and_then(|v| v.result.as_ref())
            .is_some_and(|r| matches!(r.decision, Decision::Confirm(_))) as isize,
        _ => -1,
    }
}
pub(super) fn start(p: &mut Panel, ci: bool, a: Action) -> Result<(), String> {
    if !super::accessibility::online_enabled(p, a) {
        return Ok(());
    }
    let e = p.art.editor.as_mut().unwrap();
    let v = e.online.as_mut().unwrap();
    p.error = false;
    p.message.clear();
    v.select_all = false;
    v.surrogate = None;
    match a {
        Cancel => {
            e.stage = e.stage.wrapping_add(1);
            e.focus = if v.direct {
                Button::Link
            } else {
                Button::Search
            };
            e.online = None;
            e.loading = false;
            p.art.cancel();
        }
        Choose => {
            if e.loading {
                return Ok(());
            }
            if let Some(preview) = v.preview.take() {
                e.draft = preview;
                e.stage = e.stage.wrapping_add(1);
                e.dirty = true;
                e.online = None;
                e.focus = Button::Apply;
            }
        }
        Field(i) => v.field(i),
        Direct | SourcePage => {
            let next = a == SourcePage;
            if v.from_page != next {
                v.from_page = next;
                v.clear_results();
                v.fields[0].clear();
                v.field(0);
                e.loading = false;
                p.art.cancel();
            }
        }
        Prev | Next => {
            v.revision = v.revision.wrapping_add(1);
            let end = v.count().saturating_sub(1) / 4;
            v.page = if a == Prev {
                v.page.saturating_sub(1)
            } else {
                (v.page + 1).min(end)
            };
            if v.count() != 0 {
                v.focus = Row(v.page * 4);
            }
        }
        Submit => {
            v.clear_results();
            v.focus = Submit;
            let source = Source::editor(ci)?;
            let job = if v.direct {
                let link = v.fields[0].trim().to_owned();
                Work::Fetch(
                    source,
                    if v.from_page {
                        Picture::Page(link)
                    } else {
                        Picture::Direct(link)
                    },
                )
            } else {
                let target = Target {
                    id: e.song.id,
                    digest: e.song.digest,
                };
                Work::Lookup(source, target, v.fields.clone())
            };
            p.art.request(job);
        }
        Row(index) => {
            let Some(item) = v.result.as_ref().and_then(|r| r.candidates.get(index)) else {
                return Ok(());
            };
            v.preview = None;
            v.revision = v.revision.wrapping_add(1);
            v.selected = Some(index);
            v.focus = Row(index);
            v.page = index / 4;
            let job = Work::Fetch(
                Source::editor(ci)?,
                Picture::Release(Box::new(item.clone())),
            );
            p.art.request(job);
        }
    }
    Ok(())
}

pub(super) fn found(hwnd: Handle, p: &mut Panel, ci: bool, results: Results) {
    let Some(e) = p.art.editor.as_mut() else {
        return;
    };
    let Some(v) = e.online.as_mut() else {
        return;
    };
    e.loading = false;
    v.revision = v.revision.wrapping_add(1);
    let auto = results.decision == Decision::Automatic;
    if !results.candidates.is_empty() {
        v.focus = Row(0);
    }
    v.result = Some(results);
    if auto && let Err(err) = start(p, ci, Row(0)) {
        failed(hwnd, p, err);
    }
    invalidate(hwnd);
}

pub(super) fn downloaded(hwnd: Handle, p: &mut Panel, c: Candidate) {
    if let Some(e) = p.art.editor.as_mut()
        && let Some(v) = e.online.as_mut()
    {
        e.loading = false;
        v.revision = v.revision.wrapping_add(1);
        v.preview = Some(c);
        v.focus = Choose;
        p.notice("", false);
        invalidate(hwnd);
    }
}
fn apply_text(p: &mut Panel, text: &str, backspace: bool) -> Result<(), String> {
    let e = p.art.editor.as_mut().unwrap();
    if e.online.as_mut().unwrap().text(text, backspace)? {
        e.loading = false;
        p.art.cancel();
    }
    p.notice("", false);
    Ok(())
}

pub(super) fn set_value(p: &mut Panel, index: usize, value: &str) -> Result<(), String> {
    let v = p
        .art
        .editor
        .as_mut()
        .and_then(|e| e.online.as_mut())
        .ok_or("Поле поиска обложки закрыто.")?;
    let limit = if v.direct { 8192 } else { 256 };
    if index >= if v.direct { 1 } else { 3 }
        || value.chars().any(char::is_control)
        || value.encode_utf16().count() > limit
    {
        return Err("Введите допустимый текст в одну строку.".into());
    }
    v.field(index);
    // ValuePattern replaces the complete field, including an empty value.
    if v.fields[index] != value {
        v.fields[index] = value.into();
        v.select_all = false;
        v.surrogate = None;
        v.clear_results();
        p.art.editor.as_mut().unwrap().loading = false;
        p.art.cancel();
    }
    p.notice("", false);
    Ok(())
}
fn modifier(key: i32) -> bool {
    // SAFETY: only query keyboard state for the owning window's thread.
    unsafe { GetKeyState(key) < 0 }
}
fn paste(hwnd: Handle, p: &mut Panel, ci: bool) -> Result<(), String> {
    if ci {
        return Err("Системный буфер отключён на стенде.".into());
    }
    let text = clipboard::paste(hwnd)?;
    apply_text(p, text.trim(), false)
}

pub(super) fn route(
    hwnd: Handle,
    p: &mut Panel,
    ci: bool,
    l: &Layout,
    msg: u32,
    wp: usize,
    lp: isize,
) -> bool {
    let v = p.art.editor.as_mut().unwrap().online.as_mut().unwrap();
    let mut error = None;
    let action = match msg {
        0x10 => return false,
        0x233 => {
            let _ = document::music_drop(wp);
            return true;
        }
        ime::START => {
            v.composing = true;
            v.surrogate = None;
            return false;
        }
        ime::END | ime::LAYOUT_CHANGED => {
            v.composing = false;
            v.surrogate = None;
            return false;
        }
        ime::UPDATE if lp & ime::RESULT != 0 => {
            error = match ime::result(hwnd) {
                Ok(text) => apply_text(p, &text, false).err(),
                Err(e) => Some(e.to_owned()),
            };
            ime::remaining(hwnd, wp, lp);
            None
        }
        0x100 | 0x102 | 0x201 if v.composing => return true,
        0x201 => l.online_hit(v, lp as i16 as i32, (lp >> 16) as i16 as i32),
        0x20a if v.count() > 4 => Some(if (wp >> 16) as i16 > 0 { Prev } else { Next }),
        0x100 if lp & (1 << 30) == 0 || matches!(wp, 8 | 0x26 | 0x28) => match wp {
            27 => Some(Cancel),
            13 => Some(if matches!(v.focus, Field(_)) {
                Submit
            } else {
                v.focus
            }),
            32 if !matches!(v.focus, Field(_)) => Some(v.focus),
            9 => {
                v.navigate(modifier(16));
                None
            }
            0x21 => Some(Prev),
            0x22 => Some(Next),
            0x26 | 0x28 if v.count() > 0 => {
                let last = v.count() - 1;
                let index = if let Row(i) = v.focus {
                    i
                } else {
                    v.selected.unwrap_or(0)
                };
                let i = if wp == 0x26 {
                    index.saturating_sub(1)
                } else {
                    (index + 1).min(last)
                };
                v.focus = Row(i);
                v.page = i / 4;
                v.select_all = false;
                None
            }
            0x41 if modifier(17) && matches!(v.focus, Field(_)) => {
                v.select_all = true;
                None
            }
            0x56 if modifier(17) && matches!(v.focus, Field(_)) => {
                error = paste(hwnd, p, ci).err();
                None
            }
            8 | 0x2e if matches!(v.focus, Field(_)) => {
                error = apply_text(p, "", true).err();
                None
            }
            _ => None,
        },
        0x102 | ime::CHARACTER => {
            if matches!(v.focus, Field(_))
                && let Some(ch) = v.unit(wp as u16)
            {
                error = apply_text(p, &ch.to_string(), false).err();
            }
            None
        }
        0x100..=0x105 | 0x200..=0x20e => return true,
        _ => return false,
    };
    if let Some(a) = action {
        error = start(p, ci, a).err();
    }
    if let Some(err) = error {
        p.notice(err, true);
    }
    invalidate(hwnd);
    true
}
