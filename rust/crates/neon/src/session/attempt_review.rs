//! Selected P03 details, separate from PNLEARN1 and the fixed-local ranking.
//! Reads never reconstruct a Session. Publications are create-only; deletion
//! consumes the exact receipt the user reviewed, not a filename alone.
use pianino_midi::project_file::sha256;
use pianino_preview::{
    RATE,
    practice::{
        Grade, Level, MAX_REVIEW_EVENTS, MAX_REVIEW_NOTES, MAX_REVIEW_WINDOWS, Results,
        ReviewEvent, ReviewMode, ReviewOutcome, ReviewPhrase, ReviewPlan, ReviewSnapshot,
        ReviewTarget, ReviewWindow, Score,
    },
};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

const MAGIC: &[u8; 9] = b"PNREVIEW1";
const SIGNED_MAGIC: &[u8; 9] = b"PNREVIEW2";
const GAME_MAGIC: &[u8; 9] = b"PNREVIEW3";
const ADAPTIVE_GAME_MAGIC: &[u8; 9] = b"PNREVIEW4";
const PLAN_MAGIC: &[u8; 8] = b"PNRPLAN1";
pub const MAX_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_DETAILS: usize = 500;
pub const MAX_STORE_BYTES: u64 = 256 * 1024 * 1024;
const MAX_TITLE: usize = 4096;
const BAD: &str = "Подробности повреждены или имеют неизвестную версию.";
const CANCELLED: &str = "Чтение подробностей отменено.";

fn read_allowed(stop: &AtomicBool) -> Result<(), &'static str> {
    if stop.load(Ordering::Acquire) {
        Err(CANCELLED)
    } else {
        Ok(())
    }
}
const IO: &str = "Проверьте доступ к папке подробностей и свободное место.";
const BUSY: &str = "Подробности заняты другим окном. Повторите действие позже.";
const CHANGED: &str = "Подробности изменились. Откройте список заново.";
const LIMIT: &str = "Достигнут предел подробностей. Удалите выбранные старые записи отдельно.";
const PATH: &str = "Папка подробностей или её файл содержит ссылку либо перенаправление.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Context {
    pub source_digest: [u8; 32],
    pub project_digest: [u8; 32],
    pub input_digest: [u8; 32],
}

impl Context {
    pub fn matches(&self, current: &Self) -> bool {
        self == current
    }

    fn valid(&self) -> bool {
        [self.source_digest, self.project_digest, self.input_digest]
            .iter()
            .all(|digest| *digest != [0; 32])
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Detail {
    pub id: u128,
    pub created_ms: u64,
    pub title: String,
    pub context: Context,
    pub snapshot: ReviewSnapshot,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub id: u128,
    pub digest: [u8; 32],
    pub bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    pub receipt: Receipt,
    pub title: String,
    pub created_ms: u64,
    pub context: Context,
    pub outcome: ReviewOutcome,
    pub mode: ReviewMode,
    pub plan_digest: [u8; 32],
    pub event_count: usize,
    pub score: Score,
}

fn grade(value: Grade) -> u8 {
    match value {
        Grade::Perfect => 0,
        Grade::Great => 1,
        Grade::Good => 2,
        Grade::Miss => 3,
        Grade::Wrong => 4,
    }
}
fn outcome(value: ReviewOutcome) -> u8 {
    match value {
        ReviewOutcome::Completed => 1,
        ReviewOutcome::Interrupted => 2,
    }
}
fn mode(value: ReviewMode) -> u8 {
    match value {
        ReviewMode::Adaptive => 1,
        ReviewMode::Fixed => 2,
        ReviewMode::Fragment => 3,
        ReviewMode::GameFixed => 4,
        ReviewMode::GameAdaptive => 5,
    }
}

struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn bytes(&mut self, length: usize) -> Result<&'a [u8], &'static str> {
        let (data, rest) = self.0.split_at_checked(length).ok_or(BAD)?;
        self.0 = rest;
        Ok(data)
    }
    fn array<const N: usize>(&mut self) -> Result<[u8; N], &'static str> {
        self.bytes(N)?.try_into().map_err(|_| BAD)
    }
    fn u8(&mut self) -> Result<u8, &'static str> {
        Ok(self.array::<1>()?[0])
    }
    fn u16(&mut self) -> Result<u16, &'static str> {
        Ok(u16::from_le_bytes(self.array()?))
    }
    fn u32(&mut self) -> Result<u32, &'static str> {
        Ok(u32::from_le_bytes(self.array()?))
    }
    fn u64(&mut self) -> Result<u64, &'static str> {
        Ok(u64::from_le_bytes(self.array()?))
    }
    fn count(&mut self, max: usize, minimum_bytes: usize) -> Result<usize, &'static str> {
        let count = self.u32()? as usize;
        if count > max
            || count
                .checked_mul(minimum_bytes)
                .is_none_or(|n| n > self.0.len())
        {
            return Err(BAD);
        }
        Ok(count)
    }
    fn boolean(&mut self) -> Result<bool, &'static str> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(BAD),
        }
    }
    fn level(&mut self) -> Result<Level, &'static str> {
        Level::ALL.get(self.u8()? as usize).copied().ok_or(BAD)
    }
}

fn encode_plan(plan: &ReviewPlan) -> Vec<u8> {
    let mut raw = PLAN_MAGIC.to_vec();
    raw.extend(RATE.to_le_bytes());
    for value in [plan.source_duration, plan.range.start, plan.range.end] {
        raw.extend(value.to_le_bytes());
    }
    raw.extend([
        plan.speed,
        plan.ceiling as u8,
        plan.level as u8,
        mode(plan.mode),
    ]);
    raw.push(u8::from(plan.virtual_keys) | (u8::from(plan.hints) << 1));
    raw.extend(plan.offset_ms.to_bits().to_le_bytes());
    raw.extend(plan.timing_identity.to_le_bytes());
    raw.extend((plan.targets.len() as u32).to_le_bytes());
    for target in &plan.targets {
        raw.extend(target.id.to_le_bytes());
        raw.push(target.pitch);
        raw.extend(target.start.to_le_bytes());
        raw.extend(target.end.to_le_bytes());
        raw.push(u8::from(target.human));
    }
    raw.extend((plan.mapping.len() as u32).to_le_bytes());
    for index in &plan.mapping {
        raw.extend(index.to_le_bytes());
    }
    raw.extend((plan.windows.len() as u32).to_le_bytes());
    for window in &plan.windows {
        raw.extend(window.start.to_le_bytes());
        raw.extend(window.end.to_le_bytes());
        raw.extend(window.bar.unwrap_or(0).to_le_bytes());
    }
    raw.extend((plan.phrases.len() as u32).to_le_bytes());
    for phrase in &plan.phrases {
        raw.extend(phrase.start.to_le_bytes());
        raw.extend(phrase.end.to_le_bytes());
        raw.push(phrase.level as u8);
    }
    raw
}

/// Stable full plan identity, including every original owner, timing and
/// grading window. This hash is data binding, never an authority to play.
pub fn plan_identity(plan: &ReviewPlan) -> Result<[u8; 32], &'static str> {
    plan.validate()?;
    Ok(sha256(&encode_plan(plan)))
}

/// Canonical, immutable plan fixtures for the independent native reader.
/// This does not create a take, a score or execution evidence.
#[cfg(test)]
pub fn canonical_plan_bytes(plan: &ReviewPlan) -> Result<Vec<u8>, &'static str> {
    plan.validate()?;
    Ok(encode_plan(plan))
}

fn decode_plan(raw: &[u8]) -> Result<ReviewPlan, &'static str> {
    let mut r = Reader(raw);
    if r.bytes(PLAN_MAGIC.len())? != PLAN_MAGIC || r.u32()? != RATE {
        return Err(BAD);
    }
    let source_duration = r.u64()?;
    let range = r.u64()?..r.u64()?;
    let speed = r.u8()?;
    let ceiling = r.level()?;
    let level = r.level()?;
    let mode = match r.u8()? {
        1 => ReviewMode::Adaptive,
        2 => ReviewMode::Fixed,
        3 => ReviewMode::Fragment,
        4 => ReviewMode::GameFixed,
        5 => ReviewMode::GameAdaptive,
        _ => return Err(BAD),
    };
    let flags = r.u8()?;
    if flags & !3 != 0 {
        return Err(BAD);
    }
    let offset_ms = f64::from_bits(r.u64()?);
    let timing_identity = r.u64()?;
    let count = r.count(MAX_REVIEW_NOTES, 26)?;
    let mut targets = Vec::with_capacity(count);
    for _ in 0..count {
        targets.push(ReviewTarget {
            id: r.u64()?,
            pitch: r.u8()?,
            start: r.u64()?,
            end: r.u64()?,
            human: r.boolean()?,
        });
    }
    let count = r.count(MAX_REVIEW_NOTES, 4)?;
    let mut mapping = Vec::with_capacity(count);
    for _ in 0..count {
        mapping.push(r.u32()?);
    }
    let count = r.count(MAX_REVIEW_WINDOWS, 20)?;
    let mut windows = Vec::with_capacity(count);
    for _ in 0..count {
        let (start, end, bar) = (r.u64()?, r.u64()?, r.u32()?);
        windows.push(ReviewWindow {
            start,
            end,
            bar: (bar != 0).then_some(bar),
        });
    }
    let count = r.count(MAX_REVIEW_NOTES, 9)?;
    let mut phrases = Vec::with_capacity(count);
    for _ in 0..count {
        phrases.push(ReviewPhrase {
            start: r.u32()?,
            end: r.u32()?,
            level: r.level()?,
        });
    }
    if !r.0.is_empty() {
        return Err(BAD);
    }
    Ok(ReviewPlan {
        source_duration,
        range,
        speed,
        ceiling,
        level,
        mode,
        virtual_keys: flags & 1 != 0,
        hints: flags & 2 != 0,
        offset_ms,
        timing_identity,
        targets,
        mapping,
        windows,
        phrases,
    })
}

impl Detail {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.id == 0
            || self.created_ms == 0
            || self.created_ms > 253_402_300_799_999
            || self.title.is_empty()
            || self.title.len() > MAX_TITLE
            || self.title.trim().is_empty()
            || self.title.chars().any(char::is_control)
            || !self.context.valid()
        {
            return Err(BAD);
        }
        self.snapshot.validate()
    }

    /// Canonical exact plan bytes. A digest alone cannot replace this payload.
    #[cfg(test)]
    pub fn plan_bytes(&self) -> Result<Vec<u8>, &'static str> {
        self.validate()?;
        canonical_plan_bytes(&self.snapshot.plan)
    }

    #[cfg(test)]
    pub fn plan_digest(&self) -> Result<[u8; 32], &'static str> {
        Ok(sha256(&self.plan_bytes()?))
    }

    pub fn encode(&self) -> Result<Vec<u8>, &'static str> {
        self.validate()?;
        let game = self.snapshot.plan.mode.is_game();
        let signed = game
            || self.snapshot.reached_before_source.is_some()
            || self
                .snapshot
                .events
                .iter()
                .any(|event| event.actual_before_source.is_some());
        // Existing nonnegative archives retain their exact PNREVIEW1 bytes.
        // Version two is explicit and only used when signed data is present.
        let mut raw = if self.snapshot.plan.mode == ReviewMode::GameAdaptive {
            ADAPTIVE_GAME_MAGIC
        } else if game {
            GAME_MAGIC
        } else if signed {
            SIGNED_MAGIC
        } else {
            MAGIC
        }
        .to_vec();
        raw.extend(self.id.to_le_bytes());
        raw.extend(self.created_ms.to_le_bytes());
        raw.extend((self.title.len() as u16).to_le_bytes());
        raw.extend(self.title.as_bytes());
        raw.extend(self.context.source_digest);
        raw.extend(self.context.project_digest);
        raw.extend(self.context.input_digest);
        let plan = encode_plan(&self.snapshot.plan);
        raw.extend((plan.len() as u32).to_le_bytes());
        raw.extend(plan);
        raw.push(outcome(self.snapshot.outcome));
        raw.extend(self.snapshot.reached_frame.to_le_bytes());
        if signed {
            raw.extend(
                self.snapshot
                    .reached_before_source
                    .unwrap_or(0)
                    .to_le_bytes(),
            );
        }
        let score = self.snapshot.score;
        raw.extend(score.points.to_le_bytes());
        raw.extend(score.combo.to_le_bytes());
        raw.extend(score.best_combo.to_le_bytes());
        for n in [
            score.results.perfect,
            score.results.great,
            score.results.good,
            score.results.miss,
            score.results.wrong,
        ] {
            raw.extend(n.to_le_bytes());
        }
        raw.extend((self.snapshot.events.len() as u32).to_le_bytes());
        for event in &self.snapshot.events {
            raw.extend(event.id.to_le_bytes());
            raw.push(grade(event.grade));
            raw.push(
                u8::from(event.attack_id.is_some())
                    | (u8::from(event.expected_frame.is_some()) << 1)
                    | (u8::from(event.actual_frame.is_some()) << 2)
                    | (u8::from(event.expected_pitch.is_some()) << 3)
                    | (u8::from(event.actual_pitch.is_some()) << 4)
                    | (u8::from(event.error_ms.is_some()) << 5)
                    | (u8::from(event.actual_before_source.is_some()) << 6),
            );
            for value in [event.attack_id, event.expected_frame, event.actual_frame]
                .into_iter()
                .flatten()
            {
                raw.extend(value.to_le_bytes());
            }
            if let Some(value) = event.actual_before_source {
                raw.extend(value.to_le_bytes());
            }
            if let Some(value) = event.expected_pitch {
                raw.push(value);
            }
            if let Some(value) = event.actual_pitch {
                raw.push(value);
            }
            if let Some(value) = event.error_ms {
                raw.extend(value.to_bits().to_le_bytes());
            }
        }
        if raw.len() > MAX_BYTES - 32 {
            return Err(LIMIT);
        }
        raw.extend(sha256(&raw));
        Ok(raw)
    }

    pub fn decode(raw: &[u8]) -> Result<Self, &'static str> {
        if raw.len() > MAX_BYTES {
            return Err(BAD);
        }
        let (payload, digest) = raw.split_last_chunk::<32>().ok_or(BAD)?;
        if sha256(payload) != *digest {
            return Err(BAD);
        }
        let mut r = Reader(payload);
        let magic = r.bytes(MAGIC.len())?;
        let signed = if magic == MAGIC {
            false
        } else if magic == SIGNED_MAGIC || magic == GAME_MAGIC || magic == ADAPTIVE_GAME_MAGIC {
            true
        } else {
            return Err(BAD);
        };
        let id = u128::from_le_bytes(r.array()?);
        let created_ms = r.u64()?;
        let title_length = r.u16()? as usize;
        if title_length > MAX_TITLE {
            return Err(BAD);
        }
        let title = std::str::from_utf8(r.bytes(title_length)?)
            .map_err(|_| BAD)?
            .to_owned();
        let context = Context {
            source_digest: r.array()?,
            project_digest: r.array()?,
            input_digest: r.array()?,
        };
        let length = r.u32()? as usize;
        let plan = decode_plan(r.bytes(length)?)?;
        if (magic == GAME_MAGIC) != (plan.mode == ReviewMode::GameFixed)
            || (magic == ADAPTIVE_GAME_MAGIC) != (plan.mode == ReviewMode::GameAdaptive)
        {
            return Err(BAD);
        }
        let outcome = match r.u8()? {
            1 => ReviewOutcome::Completed,
            2 => ReviewOutcome::Interrupted,
            _ => return Err(BAD),
        };
        let reached_frame = r.u64()?;
        let reached_before_source = if signed {
            let before = r.u64()?;
            (before != 0).then_some(before)
        } else {
            None
        };
        let score = Score {
            points: i64::from_le_bytes(r.array()?),
            combo: r.u64()?,
            best_combo: r.u64()?,
            results: Results::new(r.u32()?, r.u32()?, r.u32()?, r.u32()?, r.u32()?),
        };
        let count = r.count(MAX_REVIEW_EVENTS, 10)?;
        let mut events = Vec::with_capacity(count);
        for _ in 0..count {
            let id = r.u64()?;
            let grade = match r.u8()? {
                0 => Grade::Perfect,
                1 => Grade::Great,
                2 => Grade::Good,
                3 => Grade::Miss,
                4 => Grade::Wrong,
                _ => return Err(BAD),
            };
            let flags = r.u8()?;
            let allowed_flags = if signed { 127 } else { 63 };
            if flags & !allowed_flags != 0 {
                return Err(BAD);
            }
            let attack_id = if flags & 1 != 0 { Some(r.u64()?) } else { None };
            let expected_frame = if flags & 2 != 0 { Some(r.u64()?) } else { None };
            let actual_frame = if flags & 4 != 0 { Some(r.u64()?) } else { None };
            let actual_before_source = if flags & 64 != 0 {
                Some(r.u64()?)
            } else {
                None
            };
            let expected_pitch = if flags & 8 != 0 { Some(r.u8()?) } else { None };
            let actual_pitch = if flags & 16 != 0 { Some(r.u8()?) } else { None };
            let error_ms = if flags & 32 != 0 {
                Some(f64::from_bits(r.u64()?))
            } else {
                None
            };
            events.push(ReviewEvent {
                id,
                grade,
                attack_id,
                expected_frame,
                actual_frame,
                actual_before_source,
                expected_pitch,
                actual_pitch,
                error_ms,
            });
        }
        if !r.0.is_empty() {
            return Err(BAD);
        }
        let value = Self {
            id,
            created_ms,
            title,
            context,
            snapshot: ReviewSnapshot {
                plan,
                events,
                score,
                outcome,
                reached_frame,
                reached_before_source,
            },
        };
        let contains_signed = value.snapshot.reached_before_source.is_some()
            || value
                .snapshot
                .events
                .iter()
                .any(|event| event.actual_before_source.is_some());
        if magic != GAME_MAGIC && magic != ADAPTIVE_GAME_MAGIC && signed != contains_signed {
            return Err(BAD);
        }
        value.validate()?;
        Ok(value)
    }

    fn receipt(&self, raw: &[u8]) -> Receipt {
        Receipt {
            id: self.id,
            digest: sha256(raw),
            bytes: raw.len() as u64,
        }
    }
    fn summary(&self, receipt: Receipt) -> Summary {
        Summary {
            receipt,
            title: self.title.clone(),
            created_ms: self.created_ms,
            context: self.context.clone(),
            mode: self.snapshot.plan.mode,
            plan_digest: plan_identity(&self.snapshot.plan)
                .expect("summary is created only after detail validation"),
            outcome: self.snapshot.outcome,
            event_count: self.snapshot.events.len(),
            score: self.snapshot.score,
        }
    }
}

fn ordinary(meta: &fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return false;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    true
}

/// Verify every existing ancestor, including the supplied profile root. Do
/// not canonicalize a link into a different, seemingly ordinary directory.
fn directory(path: &Path, missing: bool) -> Result<bool, &'static str> {
    if !path.is_absolute() {
        return Err(PATH);
    }
    let mut current = PathBuf::new();
    let mut absent = false;
    for part in path.components() {
        match part {
            Component::Prefix(_) => {
                current.push(part.as_os_str());
                continue;
            }
            Component::RootDir | Component::Normal(_) => current.push(part.as_os_str()),
            _ => return Err(PATH),
        }
        if absent {
            continue;
        }
        match fs::symlink_metadata(&current) {
            Ok(meta) if meta.is_dir() && ordinary(&meta) => (),
            Ok(_) => return Err(PATH),
            Err(e) if missing && e.kind() == io::ErrorKind::NotFound => absent = true,
            Err(_) => return Err(IO),
        }
    }
    Ok(!absent)
}

fn read_file(path: &Path) -> Result<Vec<u8>, &'static str> {
    read_file_cancellable(path, &AtomicBool::new(false))
}

fn read_file_cancellable(path: &Path, stop: &AtomicBool) -> Result<Vec<u8>, &'static str> {
    read_allowed(stop)?;
    let meta = fs::symlink_metadata(path).map_err(|_| IO)?;
    if !meta.is_file() || !ordinary(&meta) || meta.len() > MAX_BYTES as u64 {
        return Err(PATH);
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1).custom_flags(0x00200000);
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(0x20000); // O_NOFOLLOW
    }
    let file = options.open(path).map_err(|_| IO)?;
    let opened = file.metadata().map_err(|_| IO)?;
    if !opened.is_file() || !ordinary(&opened) || opened.len() > MAX_BYTES as u64 {
        return Err(PATH);
    }
    let mut raw = Vec::new();
    raw.try_reserve_exact(opened.len() as usize)
        .map_err(|_| LIMIT)?;
    let mut reader = file.take(opened.len() + 1);
    let mut block = [0u8; 64 * 1024];
    loop {
        read_allowed(stop)?;
        let count = match reader.read(&mut block) {
            Ok(count) => count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(IO),
        };
        if count == 0 {
            break;
        }
        if raw.len().saturating_add(count) as u64 > opened.len() {
            return Err(BAD);
        }
        raw.extend_from_slice(&block[..count]);
    }
    read_allowed(stop)?;
    if raw.len() as u64 != opened.len() {
        return Err(BAD);
    }
    Ok(raw)
}

static NONCE: AtomicU64 = AtomicU64::new(0);
fn nonce() -> String {
    format!(
        "{}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
        NONCE.fetch_add(1, Ordering::Relaxed)
    )
}

struct Lease {
    file: Option<File>,
    #[cfg(not(windows))]
    path: PathBuf,
}
impl Lease {
    fn acquire(root: &Path) -> Result<Self, &'static str> {
        let path = root.join(".review.lock");
        let mut options = OpenOptions::new();
        options.write(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // The OS releases and removes this own lease if the process exits.
            options
                .access_mode(0x40010000) // GENERIC_WRITE | DELETE
                .create_new(true)
                .share_mode(0)
                .custom_flags(0x00200000 | 0x04000000);
        }
        #[cfg(not(windows))]
        {
            options.create_new(true);
        }
        let file = options.open(&path).map_err(|_| BUSY)?;
        if !ordinary(&file.metadata().map_err(|_| IO)?) {
            return Err(PATH);
        }
        Ok(Self {
            file: Some(file),
            #[cfg(not(windows))]
            path,
        })
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        drop(self.file.take());
        #[cfg(not(windows))]
        {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn sync_directory(root: &Path) -> Result<(), &'static str> {
    #[cfg(unix)]
    {
        File::open(root)
            .and_then(|f| f.sync_all())
            .map_err(|_| IO)?;
    }
    #[cfg(not(unix))]
    {
        let _ = root;
    }
    Ok(())
}

/// Publish without replacing another attempt, including on FAT/exFAT where
/// creating an NTFS hard link would not be supported.
fn publish(stage: &Path, target: &Path) -> Result<(), &'static str> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn MoveFileW(from: *const u16, to: *const u16) -> i32;
        }
        let from: Vec<_> = stage.as_os_str().encode_wide().chain([0]).collect();
        let to: Vec<_> = target.as_os_str().encode_wide().chain([0]).collect();
        if unsafe { MoveFileW(from.as_ptr(), to.as_ptr()) } != 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        Err(if matches!(error.raw_os_error(), Some(80 | 183)) {
            CHANGED
        } else {
            IO
        })
    }
    #[cfg(not(windows))]
    {
        fs::hard_link(stage, target).map_err(|e| {
            if e.kind() == io::ErrorKind::AlreadyExists {
                CHANGED
            } else {
                IO
            }
        })
    }
}

struct Entries {
    details: Vec<(PathBuf, u128)>,
    bytes: u64,
}

#[derive(Clone, Debug)]
pub struct Store {
    root: PathBuf,
}
impl Store {
    pub fn open(root: PathBuf) -> Result<Self, &'static str> {
        directory(&root, true)?;
        Ok(Self { root })
    }
    fn path(&self, id: u128) -> Result<PathBuf, &'static str> {
        if id == 0 {
            return Err(BAD);
        }
        Ok(self.root.join(format!("{id:032x}.pnreview")))
    }
    fn entries(&self) -> Result<Entries, &'static str> {
        self.entries_cancellable(&AtomicBool::new(false))
    }
    fn entries_cancellable(&self, stop: &AtomicBool) -> Result<Entries, &'static str> {
        read_allowed(stop)?;
        if !directory(&self.root, true)? {
            return Ok(Entries {
                details: vec![],
                bytes: 0,
            });
        }
        let mut out = Vec::new();
        let mut bytes = 0u64;
        for (index, entry) in fs::read_dir(&self.root).map_err(|_| IO)?.enumerate() {
            read_allowed(stop)?;
            if index > 2 * MAX_DETAILS + 16 {
                return Err(LIMIT);
            }
            let entry = entry.map_err(|_| IO)?;
            let name = entry.file_name();
            let name = name.to_str().ok_or(BAD)?;
            // Our zero-byte lease is already checked through its handle.
            // A pathname metadata probe can itself violate share_mode(0).
            if name == ".review.lock" {
                continue;
            }
            let meta = fs::symlink_metadata(entry.path()).map_err(|_| IO)?;
            if !meta.is_file() || !ordinary(&meta) || meta.len() > MAX_BYTES as u64 {
                return Err(PATH);
            }
            bytes = bytes.checked_add(meta.len()).ok_or(LIMIT)?;
            if bytes > MAX_STORE_BYTES {
                return Err(LIMIT);
            }
            if name.starts_with(".writing-") || name.starts_with(".deleting-") {
                continue;
            }
            let Some(hex) = name.strip_suffix(".pnreview") else {
                return Err(BAD);
            };
            let id = u128::from_str_radix(hex, 16).map_err(|_| BAD)?;
            if id == 0 || name != format!("{id:032x}.pnreview") {
                return Err(BAD);
            }
            if out.len() == MAX_DETAILS {
                return Err(LIMIT);
            }
            out.push((entry.path(), id));
        }
        read_allowed(stop)?;
        Ok(Entries {
            details: out,
            bytes,
        })
    }
    pub fn list(&self) -> Result<Vec<Summary>, &'static str> {
        self.list_cancellable(&AtomicBool::new(false))
    }
    pub fn list_cancellable(&self, stop: &AtomicBool) -> Result<Vec<Summary>, &'static str> {
        self.list_with_budget(stop, MAX_STORE_BYTES)
    }
    fn list_with_budget(
        &self,
        stop: &AtomicBool,
        budget: u64,
    ) -> Result<Vec<Summary>, &'static str> {
        let mut rows = Vec::new();
        let mut actual_bytes = 0u64;
        for (path, id) in self.entries_cancellable(stop)?.details {
            let raw = read_file_cancellable(&path, stop)?;
            // Files may change between the directory metadata pass and
            // opening a handle. Enforce the bound on bytes actually read.
            actual_bytes = actual_bytes.checked_add(raw.len() as u64).ok_or(LIMIT)?;
            if actual_bytes > budget {
                return Err(LIMIT);
            }
            read_allowed(stop)?;
            let detail = Detail::decode(&raw)?;
            if detail.id != id {
                return Err(BAD);
            }
            read_allowed(stop)?;
            rows.push(detail.summary(detail.receipt(&raw)));
        }
        rows.sort_unstable_by(|a, b| {
            b.created_ms
                .cmp(&a.created_ms)
                .then(b.receipt.id.cmp(&a.receipt.id))
        });
        read_allowed(stop)?;
        Ok(rows)
    }
    pub fn load(&self, receipt: &Receipt) -> Result<Detail, &'static str> {
        self.load_cancellable(receipt, &AtomicBool::new(false))
    }
    pub fn load_cancellable(
        &self,
        receipt: &Receipt,
        stop: &AtomicBool,
    ) -> Result<Detail, &'static str> {
        read_allowed(stop)?;
        directory(&self.root, false)?;
        let raw = read_file_cancellable(&self.path(receipt.id)?, stop)?;
        if raw.len() as u64 != receipt.bytes || sha256(&raw) != receipt.digest {
            return Err(CHANGED);
        }
        read_allowed(stop)?;
        let value = Detail::decode(&raw)?;
        if value.id != receipt.id {
            return Err(CHANGED);
        }
        read_allowed(stop)?;
        Ok(value)
    }
    pub fn save(&self, detail: &Detail) -> Result<Receipt, &'static str> {
        let raw = detail.encode()?;
        if !directory(&self.root, true)? {
            fs::create_dir_all(&self.root).map_err(|_| IO)?;
        }
        directory(&self.root, false)?;
        let _lease = Lease::acquire(&self.root)?;
        let target = self.path(detail.id)?;
        match fs::symlink_metadata(&target) {
            Ok(_) => {
                if read_file(&target)? == raw {
                    return Ok(detail.receipt(&raw));
                }
                return Err(CHANGED);
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(_) => return Err(IO),
        }
        let entries = self.entries()?;
        if entries.details.len() == MAX_DETAILS
            || entries.bytes + raw.len() as u64 > MAX_STORE_BYTES
        {
            return Err(LIMIT);
        }
        let stage = self.root.join(format!(".writing-{}", nonce()));
        let result = (|| {
            let mut file = File::create_new(&stage).map_err(|_| IO)?;
            file.write_all(&raw)
                .and_then(|_| file.sync_all())
                .map_err(|_| IO)?;
            drop(file);
            let actual = read_file(&stage)?;
            if actual != raw || Detail::decode(&actual)? != *detail {
                return Err(BAD);
            }
            // Atomic no-replace publication on the same volume.
            publish(&stage, &target)?;
            sync_directory(&self.root)?;
            Ok(detail.receipt(&raw))
        })();
        let _ = fs::remove_file(&stage);
        result
    }
    pub fn delete(&self, receipt: &Receipt) -> Result<(), &'static str> {
        directory(&self.root, false)?;
        let _lease = Lease::acquire(&self.root)?;
        self.load(receipt)?;
        let target = self.path(receipt.id)?;
        let stage = self.root.join(format!(".deleting-{}", nonce()));
        File::create_new(&stage).map_err(|_| IO)?;
        if fs::rename(&target, &stage).is_err() {
            let _ = fs::remove_file(&stage);
            return Err(IO);
        }
        let checked = (|| {
            let raw = read_file(&stage)?;
            if raw.len() as u64 != receipt.bytes
                || sha256(&raw) != receipt.digest
                || Detail::decode(&raw)?.id != receipt.id
            {
                return Err(CHANGED);
            }
            Ok(())
        })();
        if let Err(reason) = checked {
            // A competing, uncooperative replacement is retained, never
            // deleted. Restore only if the public name is still absent.
            if publish(&stage, &target).is_ok() {
                let _ = fs::remove_file(&stage);
            }
            return Err(reason);
        }
        fs::remove_file(&stage).map_err(|_| IO)?;
        sync_directory(&self.root)
    }
}

#[cfg(test)]
#[path = "attempt_review/tests.rs"]
mod tests;
