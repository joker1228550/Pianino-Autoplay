//! Exact, bounded read-only members of the very same cleanup plan. The V1
//! accounting protocol remains unchanged; deletion still rechecks its digest.
use super::*;
use std::fmt::Write;

pub const MANIFEST_LIMIT: usize = 1024 * 1024;

/// Pinned 3.18.7 default portable profile; external overrides are never guessed.
pub fn portable_cache_scope() -> String {
    let settings = "APP:USERDATA";
    let playlist = "APP:USERDATA/PLAYLIST";
    let framed = format!(
        "pianino-cache-scope-1\n{}:{settings}{}:{playlist}",
        settings.len(),
        playlist.len()
    );
    Digest(pianino_midi::project_file::sha256(framed.as_bytes())).hex()[..32].into()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CacheFile {
    pub category: CacheCategory,
    pub name: String,
    pub logical_bytes: u64,
    pub content_digest: Digest,
}

impl CacheFile {
    pub fn relative_path(&self) -> String {
        let folder = match self.category {
            CacheCategory::Pages => "catalog",
            CacheCategory::Covers => "covers",
        };
        format!(
            "Cache/profiles/{}/{folder}/{}",
            portable_cache_scope(),
            self.name
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CacheManifest {
    pub digest: Digest,
    pub files: Vec<CacheFile>,
}

fn lower_hex(text: &str, length: usize) -> bool {
    text.len() == length
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn accepts(file: &CacheFile) -> bool {
    if file.logical_bytes == 0 || file.logical_bytes > file.category.file_limit() {
        return false;
    }
    match file.category {
        CacheCategory::Pages => file
            .name
            .strip_suffix(".page.json")
            .is_some_and(|key| lower_hex(key, 64)),
        CacheCategory::Covers => file
            .name
            .strip_prefix("auto-")
            .and_then(|name| name.strip_suffix(".image"))
            .and_then(|name| name.split_once('-'))
            .is_some_and(|(key, hash)| {
                lower_hex(key, 64)
                    && lower_hex(hash, 16)
                    && hash == &file.content_digest.hex()[..16]
            }),
    }
}

impl CacheManifest {
    pub fn validate(&self, plan: &CleanupPlan) -> Result<(), ReportError> {
        if self.digest != plan.digest
            || self.files.len() as u64 != plan.candidates.files
            || self.files.len() as u64 > CACHE_ENTRIES
        {
            return Err(ReportError::Inconsistent);
        }
        let mut totals = vec![Counts::ZERO; plan.areas.len()];
        let mut previous: Option<(usize, &str)> = None;
        for file in &self.files {
            let index = plan
                .areas
                .iter()
                .position(|area| area.category == file.category)
                .ok_or(ReportError::Inconsistent)?;
            let key = (index, file.name.as_str());
            if !accepts(file) || previous.is_some_and(|prior| prior >= key) {
                return Err(ReportError::Inconsistent);
            }
            previous = Some(key);
            totals[index] = totals[index].add(Counts {
                files: 1,
                logical_bytes: file.logical_bytes,
            })?;
        }
        if totals
            .iter()
            .zip(&plan.areas)
            .any(|(total, area)| *total != area.counts)
        {
            return Err(ReportError::Inconsistent);
        }
        Ok(())
    }

    pub fn text(&self, plan: &CleanupPlan) -> Result<String, ReportError> {
        self.validate(plan)?;
        let mut out = format!(
            "PIANINO-PORTABLE-CACHE-MANIFEST-1\nplan.sha256={}\nprofile={}\n",
            self.digest.hex(),
            portable_cache_scope()
        );
        for file in &self.files {
            writeln!(
                out,
                "file={};name={};logical-bytes={};sha256={}",
                file.category.code(),
                file.name,
                file.logical_bytes,
                file.content_digest.hex()
            )
            .unwrap();
        }
        out.push_str("writes=none\n");
        if out.len() > MANIFEST_LIMIT {
            return Err(ReportError::TooLarge);
        }
        Ok(out)
    }

    pub fn parse(plan: &CleanupPlan, text: &str) -> Result<Self, ReportError> {
        if text.len() > MANIFEST_LIMIT {
            return Err(ReportError::TooLarge);
        }
        if !text.is_ascii()
            || !text.ends_with('\n')
            || text.contains(['\r', '\0'])
            || text.lines().count() > CACHE_ENTRIES as usize + 4
            || text.lines().any(|line| line.is_empty() || line.len() > 256)
        {
            return Err(ReportError::Malformed);
        }
        let mut lines = text.lines();
        if lines.next() != Some("PIANINO-PORTABLE-CACHE-MANIFEST-1") {
            return Err(ReportError::Malformed);
        }
        let digest = lines
            .next()
            .and_then(|s| s.strip_prefix("plan.sha256="))
            .ok_or(ReportError::Malformed)
            .and_then(Digest::parse)?;
        let profile = format!("profile={}", portable_cache_scope());
        if lines.next() != Some(profile.as_str()) {
            return Err(ReportError::Inconsistent);
        }
        let mut files = Vec::new();
        loop {
            let line = lines.next().ok_or(ReportError::Malformed)?;
            if line == "writes=none" {
                break;
            }
            let (category, line) = line
                .strip_prefix("file=")
                .and_then(|s| s.split_once(";name="))
                .ok_or(ReportError::Malformed)?;
            let category = CacheCategory::ALL
                .into_iter()
                .find(|c| c.code() == category)
                .ok_or(ReportError::Unsupported)?;
            let (name, line) = line
                .split_once(";logical-bytes=")
                .ok_or(ReportError::Malformed)?;
            let (bytes, hash) = line.split_once(";sha256=").ok_or(ReportError::Malformed)?;
            let logical_bytes: u64 = bytes.parse().map_err(|_| ReportError::Malformed)?;
            if logical_bytes.to_string() != bytes {
                return Err(ReportError::Malformed);
            }
            files.push(CacheFile {
                category,
                name: name.into(),
                logical_bytes,
                content_digest: Digest::parse(hash)?,
            });
        }
        if lines.next().is_some() {
            return Err(ReportError::Malformed);
        }
        let manifest = Self { digest, files };
        manifest.validate(plan)?;
        Ok(manifest)
    }
}

/// One worker response. Usage remains a non-atomic inventory; plan and exact
/// members are produced from one Plan instance, never from independent scans.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StorageReviewV2 {
    pub usage: Usage,
    pub plan: CleanupPlan,
    pub manifest: CacheManifest,
}

impl StorageReviewV2 {
    pub fn frame(
        selection: Selection,
        usage: &str,
        plan: &str,
        manifest: &str,
    ) -> Result<String, ReportError> {
        usage
            .len()
            .checked_add(plan.len())
            .and_then(|n| n.checked_add(manifest.len()))
            .filter(|&n| n <= MANIFEST_LIMIT)
            .ok_or(ReportError::TooLarge)?;
        let out = format!(
            "PIANINO-STORAGE-REVIEW-2\nusage.bytes={}\nplan.bytes={}\nmanifest.bytes={}\n{usage}{plan}{manifest}",
            usage.len(),
            plan.len(),
            manifest.len()
        );
        Self::parse(selection, &out)?;
        Ok(out)
    }

    pub fn parse(selection: Selection, text: &str) -> Result<Self, ReportError> {
        if text.len() > MANIFEST_LIMIT {
            return Err(ReportError::TooLarge);
        }
        if !text.is_ascii() || text.contains(['\r', '\0']) {
            return Err(ReportError::Malformed);
        }
        let mut rest = text
            .strip_prefix("PIANINO-STORAGE-REVIEW-2\n")
            .ok_or(ReportError::Malformed)?;
        let mut lengths = [0; 3];
        for (slot, prefix) in ["usage.bytes=", "plan.bytes=", "manifest.bytes="]
            .into_iter()
            .enumerate()
        {
            let (value, tail) = rest
                .strip_prefix(prefix)
                .and_then(|s| s.split_once('\n'))
                .ok_or(ReportError::Malformed)?;
            let size: usize = value.parse().map_err(|_| ReportError::Malformed)?;
            if size == 0 || size > MANIFEST_LIMIT || size.to_string() != value {
                return Err(ReportError::Malformed);
            }
            lengths[slot] = size;
            rest = tail;
        }
        if lengths.iter().sum::<usize>() != rest.len() {
            return Err(ReportError::Malformed);
        }
        let (usage_text, rest) = rest.split_at(lengths[0]);
        let (plan_text, manifest_text) = rest.split_at(lengths[1]);
        let usage = Usage::parse(Mode::LegacyPortable, usage_text)?;
        let plan = CleanupPlan::parse(selection, plan_text)?;
        let manifest = CacheManifest::parse(&plan, manifest_text)?;
        Ok(Self {
            usage,
            plan,
            manifest,
        })
    }
}

#[cfg(test)]
mod tests;
