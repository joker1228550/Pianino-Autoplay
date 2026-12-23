use super::*;
use std::{iter::Peekable, str::Lines};

type Result<T> = std::result::Result<T, ReportError>;

struct Rows<'a>(Peekable<Lines<'a>>);

impl<'a> Rows<'a> {
    fn new(text: &'a str, header: &str) -> Result<Self> {
        if text.len() > REPORT_LIMIT {
            return Err(ReportError::TooLarge);
        }
        if !text.is_ascii()
            || !text.ends_with('\n')
            || text.contains(['\r', '\0'])
            || text.lines().count() > 64
            || text.lines().any(|line| line.is_empty() || line.len() > 256)
        {
            return Err(ReportError::Malformed);
        }
        let mut rows = Self(text.lines().peekable());
        rows.exact(header)?;
        Ok(rows)
    }

    fn peek(&mut self, prefix: &str) -> bool {
        self.0.peek().is_some_and(|line| line.starts_with(prefix))
    }
    fn exact(&mut self, expected: &str) -> Result<()> {
        if self.0.next() != Some(expected) {
            return Err(ReportError::Malformed);
        }
        Ok(())
    }
    fn field(&mut self, prefix: &str) -> Result<&'a str> {
        self.0
            .next()
            .and_then(|line| line.strip_prefix(prefix))
            .ok_or(ReportError::Malformed)
    }
    fn number(&mut self, prefix: &str, max: u64) -> Result<u64> {
        number(self.field(prefix)?, max)
    }
    fn boolean(&mut self, prefix: &str) -> Result<bool> {
        match self.field(prefix)? {
            "true" => Ok(true),
            "false" => Ok(false),
            _ => Err(ReportError::Malformed),
        }
    }
    fn finish(mut self) -> Result<()> {
        if self.0.next().is_some() {
            return Err(ReportError::Malformed);
        }
        Ok(())
    }
}

fn number(text: &str, max: u64) -> Result<u64> {
    let n: u64 = text.parse().map_err(|_| ReportError::Malformed)?;
    if n > max || n.to_string() != text {
        return Err(ReportError::Malformed);
    }
    Ok(n)
}

fn row(text: &str, max_files: u64, max_bytes: u64) -> Result<(&str, Counts)> {
    let (name, rest) = text.split_once(";files=").ok_or(ReportError::Malformed)?;
    let (files, bytes) = rest
        .split_once(";logical-bytes=")
        .ok_or(ReportError::Malformed)?;
    Ok((
        name,
        Counts {
            files: number(files, max_files)?,
            logical_bytes: number(bytes, max_bytes)?,
        },
    ))
}

pub(super) fn digest(text: &str) -> Result<Digest> {
    if text.len() != 64
        || !text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(ReportError::Malformed);
    }
    let mut bytes = [0u8; 32];
    for (at, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[at * 2..at * 2 + 2], 16)
            .map_err(|_| ReportError::Malformed)?;
    }
    Ok(Digest(bytes))
}

pub(super) fn usage(mode: Mode, text: &str) -> Result<Usage> {
    let mut rows = Rows::new(text, "PIANINO-STORAGE-USAGE-1")?;
    let mut categories = Vec::new();
    let mut counted = Counts::ZERO;
    let mut previous = "";
    while rows.peek("category=") {
        let (name, counts) = row(rows.field("category=")?, USAGE_ENTRIES, u64::MAX)?;
        let category = StorageCategory::ALL
            .into_iter()
            .find(|c| c.code() == name)
            .filter(|c| c.accepts(mode))
            .ok_or(ReportError::Unsupported)?;
        // The producer uses a BTreeMap. Reject duplicate and reordered rows,
        // even if a forged total could otherwise make them appear consistent.
        if name <= previous || counts.files == 0 {
            return Err(ReportError::Inconsistent);
        }
        previous = name;
        counted = counted.add(counts)?;
        categories.push(StorageUsage { category, counts });
    }
    let total = Counts {
        files: rows.number("total.files=", USAGE_ENTRIES)?,
        logical_bytes: rows.number("total.logical-bytes=", u64::MAX)?,
    };
    let skipped_links = rows.number("skipped.links=", USAGE_ENTRIES)?;
    // A directory can fail its final identity recheck after its entries were
    // counted. The scan's bounded per-entry and per-directory failures differ.
    let skipped_unavailable = rows.number("skipped.unavailable=", 2 * USAGE_ENTRIES + 1)?;
    let limited = rows.boolean("limited=")?;
    let complete = rows.boolean("complete=")?;
    rows.exact("allocation=not-measured")?;
    rows.exact("snapshot=non-atomic")?;
    rows.exact("writes=none")?;
    rows.finish()?;
    if total != counted
        || total.files + skipped_links > USAGE_ENTRIES
        || complete != (!limited && skipped_links == 0 && skipped_unavailable == 0)
    {
        return Err(ReportError::Inconsistent);
    }
    Ok(Usage {
        mode,
        categories,
        total,
        skipped_links,
        skipped_unavailable,
        limited,
        complete,
    })
}

pub(super) fn plan(selection: Selection, text: &str) -> Result<CleanupPlan> {
    let mut rows = Rows::new(text, "PIANINO-PORTABLE-CACHE-PLAN-1")?;
    let mut areas = Vec::new();
    let mut counted = Counts::ZERO;
    for &category in selection.categories() {
        let (name, counts) = row(rows.field("category=")?, CACHE_ENTRIES, CACHE_BYTES)?;
        if name != category.code()
            || counts.files == 0 && counts.logical_bytes != 0
            || counts.logical_bytes < counts.files
            || counts.logical_bytes > counts.files * category.file_limit()
        {
            return Err(ReportError::Inconsistent);
        }
        counted = counted.add(counts)?;
        areas.push(CacheUsage { category, counts });
    }
    let candidates = Counts {
        files: rows.number("eligible.files=", CACHE_ENTRIES)?,
        logical_bytes: rows.number("eligible.logical-bytes=", CACHE_BYTES)?,
    };
    let skipped = rows.number("skipped.files-or-entries=", CACHE_ENTRIES)?;
    let digest = digest(rows.field("plan.sha256=")?)?;
    rows.exact("scope=legacy-portable-default")?;
    rows.exact("allocation=not-measured")?;
    rows.exact("writes=none")?;
    rows.exact("offline-cache-may-need-redownload=true")?;
    rows.finish()?;
    if candidates != counted || candidates.files + skipped > CACHE_ENTRIES {
        return Err(ReportError::Inconsistent);
    }
    Ok(CleanupPlan {
        selection,
        areas,
        candidates,
        skipped,
        digest,
    })
}

pub(super) fn review(selection: Selection, text: &str) -> Result<StorageReview> {
    if text.len() > REPORT_LIMIT {
        return Err(ReportError::TooLarge);
    }
    if !text.is_ascii() || text.contains(['\r', '\0']) {
        return Err(ReportError::Malformed);
    }
    let text = text
        .strip_prefix("PIANINO-STORAGE-REVIEW-1\nusage.bytes=")
        .ok_or(ReportError::Malformed)?;
    let (usage_len, text) = text.split_once('\n').ok_or(ReportError::Malformed)?;
    let (plan_len, payload) = text
        .strip_prefix("plan.bytes=")
        .and_then(|tail| tail.split_once('\n'))
        .ok_or(ReportError::Malformed)?;
    let usage_len = number(usage_len, REPORT_LIMIT as u64)? as usize;
    let plan_len = number(plan_len, REPORT_LIMIT as u64)? as usize;
    if usage_len == 0 || plan_len == 0 || usage_len + plan_len != payload.len() {
        return Err(ReportError::Malformed);
    }
    let (usage_text, plan_text) = payload.split_at(usage_len);
    Ok(StorageReview {
        usage: usage(Mode::LegacyPortable, usage_text)?,
        plan: plan(selection, plan_text)?,
    })
}

// The plan exposes category aggregates, not individual paths or sizes. For
// a removed subset, determine whether its byte count is possible within
// those aggregates and the existing per-file bounds. At most 4097 splits.
fn subset_range(area: &CacheUsage, files: u64) -> Option<(u64, u64)> {
    let other = area.counts.files.checked_sub(files)?;
    let min = files.max(
        area.counts
            .logical_bytes
            .saturating_sub(other.checked_mul(area.category.file_limit())?),
    );
    let max = files
        .checked_mul(area.category.file_limit())?
        .min(area.counts.logical_bytes.checked_sub(other)?);
    (min <= max).then_some((min, max))
}

fn possible_subset(plan: &CleanupPlan, removed: Counts) -> bool {
    let range_contains = |(min, max)| (min..=max).contains(&removed.logical_bytes);
    match plan.areas.as_slice() {
        [area] => subset_range(area, removed.files).is_some_and(range_contains),
        [first, second] => {
            let min_first = removed.files.saturating_sub(second.counts.files);
            let max_first = removed.files.min(first.counts.files);
            (min_first..=max_first).any(|files| {
                let Some(a) = subset_range(first, files) else {
                    return false;
                };
                let Some(b) = subset_range(second, removed.files - files) else {
                    return false;
                };
                match (a.0.checked_add(b.0), a.1.checked_add(b.1)) {
                    (Some(min), Some(max)) => range_contains((min, max)),
                    _ => false,
                }
            })
        }
        _ => false,
    }
}

pub(super) fn outcome(plan: &CleanupPlan, text: &str) -> Result<CleanupOutcome> {
    let mut rows = Rows::new(text, "PIANINO-PORTABLE-CACHE-RESULT-1")?;
    let removed = Counts {
        files: rows.number("removed.files=", CACHE_ENTRIES)?,
        logical_bytes: rows.number("removed.logical-bytes=", CACHE_BYTES)?,
    };
    if rows.peek("cancelled=") {
        rows.exact("cancelled=true")?;
        rows.exact("interrupted=false")?;
        rows.exact("preflight.complete=false")?;
        rows.exact("errors.files=0")?;
        rows.exact("allocation=not-measured")?;
        rows.exact("recalculate=true")?;
        rows.finish()?;
        if removed != Counts::ZERO {
            return Err(ReportError::Inconsistent);
        }
        return Ok(CleanupOutcome::PreflightCancelled);
    }
    let skipped_preflight = rows.number("skipped.preflight=", CACHE_ENTRIES)?;
    rows.exact("preflight.complete=true")?;
    let skipped_changed_or_in_use = rows.number("skipped.changed-or-in-use=", CACHE_ENTRIES)?;
    let failures = rows.number("errors.files=", CACHE_ENTRIES)?;
    let remaining = rows.number("remaining.files=", CACHE_ENTRIES)?;
    let cancelled = rows.boolean("cancelled=")?;
    let interrupted = rows.boolean("interrupted=")?;
    rows.exact("allocation=not-measured")?;
    rows.exact("recalculate=true")?;
    rows.finish()?;
    let accounted = removed.files + skipped_changed_or_in_use + failures + remaining;
    if accounted != plan.candidates.files
        || skipped_preflight != plan.skipped
        || cancelled && interrupted
        || (cancelled || interrupted) != (remaining > 0)
        || removed.files > plan.candidates.files
        || removed.logical_bytes > plan.candidates.logical_bytes
        || removed.files == 0 && removed.logical_bytes != 0
        || removed.logical_bytes < removed.files
        || removed.logical_bytes > removed.files * 2 * 1024 * 1024
        || plan.candidates.logical_bytes - removed.logical_bytes
            < plan.candidates.files - removed.files
        || removed.files == plan.candidates.files
            && removed.logical_bytes != plan.candidates.logical_bytes
        || !possible_subset(plan, removed)
    {
        return Err(ReportError::Inconsistent);
    }
    Ok(CleanupOutcome::Measured(Execution {
        removed,
        skipped_preflight,
        skipped_changed_or_in_use,
        failures,
        remaining,
        cancelled,
        interrupted,
    }))
}
