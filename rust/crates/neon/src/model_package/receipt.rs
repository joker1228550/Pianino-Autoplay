use super::{Engine, TOTAL_LIMIT, manifest::valid_digest};

/// Exact companion output. This is a UI observation, not an independent
/// authentication credential; Use always asks the companion to recheck disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub installed: bool,
    pub engine: Engine,
    pub sequence: u64,
    pub manifest: String,
    pub files: usize,
    pub bytes: u64,
    pub path: String,
    /// Present only in the ZIP preview. Install requires this exact container
    /// identity as well as the existing signed manifest identity.
    pub archive_sha256: Option<String>,
}

fn number(value: &str) -> Option<u64> {
    let n: u64 = value.parse().ok()?;
    (n.to_string() == value).then_some(n)
}

impl Receipt {
    pub fn parse(text: &str) -> Result<Self, &'static str> {
        const BAD: &str = "Не удалось подтвердить ответ менеджера моделей.";
        if text.len() > 128 * 1024 || text.contains('\r') || !text.ends_with('\n') {
            return Err(BAD);
        }
        let mut lines = text.lines().peekable();
        while let Some(progress) = lines.peek().and_then(|l| l.strip_prefix("progress=")) {
            let fields: Vec<_> = progress.split(';').collect();
            if fields.len() != 3
                || !matches!(
                    fields[0],
                    "verify-source"
                        | "before-create"
                        | "copy"
                        | "verify-installed"
                        | "before-ready"
                )
            {
                return Err(BAD);
            }
            let n = number(fields[1]).ok_or(BAD)?;
            let total = number(fields[2]).ok_or(BAD)?;
            if n > total || total > TOTAL_LIMIT + 17 * 1024 {
                return Err(BAD);
            }
            lines.next();
        }
        let mut value = |prefix: &str| {
            lines
                .next()
                .and_then(|line| line.strip_prefix(prefix))
                .ok_or(BAD)
        };
        let (installed, archive) = match value("status=")? {
            "model-installed-verified" => (true, false),
            "model-package-verified" => (false, false),
            "model-archive-verified" => (false, true),
            _ => return Err(BAD),
        };
        let engine = match value("engine=")? {
            "basic-pitch" => Engine::BasicPitch,
            "dettato-native" => Engine::Dettato,
            _ => return Err(BAD),
        };
        let sequence = number(value("sequence=")?).filter(|n| *n > 0).ok_or(BAD)?;
        let manifest = value("manifest=")?.to_owned();
        if !valid_digest(&manifest) {
            return Err(BAD);
        }
        let files = number(value("files=")?).ok_or(BAD)? as usize;
        let bytes = number(value("bytes=")?)
            .filter(|n| *n > 0 && *n <= TOTAL_LIMIT)
            .ok_or(BAD)?;
        let path = value(if archive {
            "archive.path="
        } else {
            "model.path="
        })?
        .to_owned();
        let archive_sha256 = if archive {
            let digest = value("archive.sha256=")?;
            if !valid_digest(digest) {
                return Err(BAD);
            }
            Some(digest.to_owned())
        } else {
            None
        };
        let model_bytes: u64 = engine.pins().iter().map(|(_, size, _)| *size).sum();
        let license_limit: u64 = engine.licenses().iter().map(|(_, size, _)| *size).sum();
        if files != engine.pins().len() + engine.licenses().len()
            || !(model_bytes..=model_bytes + license_limit).contains(&bytes)
            || path.is_empty()
            || path.len() > 32768
            || path.chars().any(char::is_control)
            || value("activation=")? != "none"
            || lines.next().is_some()
        {
            return Err(BAD);
        }
        Ok(Self {
            installed,
            engine,
            sequence,
            manifest,
            files,
            bytes,
            path,
            archive_sha256,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_receipt_rejects_trailing_or_injected_progress_status_and_paths() {
        let good = format!(
            "status=model-installed-verified\nengine=basic-pitch\nsequence=1\nmanifest={}\nfiles=3\nbytes=244048\nmodel.path=C:\\Models\\model.onnx\nactivation=none\n",
            "1".repeat(64)
        );
        assert!(Receipt::parse(&good).unwrap().installed);
        let progress = format!("progress=copy;100;244048\n{good}");
        assert!(Receipt::parse(&progress).is_ok());
        let dettato = good
            .replace("engine=basic-pitch", "engine=dettato-native")
            .replace("files=3", "files=11")
            .replace("bytes=244048", "bytes=112800000");
        assert_eq!(Receipt::parse(&dettato).unwrap().engine, Engine::Dettato);
        assert!(Receipt::parse(&dettato.replace("dettato-native", "dettato")).is_err());
        for bad in [
            format!("{good}\n"),
            good.replace("files=3", "files=4"),
            good.replace("bytes=244048", "bytes=0"),
            good.replace("activation=none", "activation=started"),
            format!("progress=copy;250000;244048\n{good}"),
            format!("progress=execute;1;2\n{good}"),
            good.replace("sequence=1", "sequence=01"),
        ] {
            assert!(Receipt::parse(&bad).is_err());
        }
    }

    #[test]
    fn archive_preview_requires_exact_container_identity_and_cannot_claim_installation() {
        let text = format!(
            "status=model-archive-verified\nengine=basic-pitch\nsequence=1\nmanifest={}\nfiles=3\nbytes=244048\narchive.path=C:\\Models\\signed.zip\narchive.sha256={}\nactivation=none\n",
            "1".repeat(64),
            "2".repeat(64),
        );
        let result = Receipt::parse(&text).unwrap();
        assert!(!result.installed);
        assert_eq!(result.path, r"C:\Models\signed.zip");
        assert_eq!(
            result.archive_sha256.as_deref(),
            Some("2".repeat(64).as_str())
        );
        for changed in [
            text.replace("model-archive-verified", "model-installed-verified"),
            text.replace("archive.path=", "model.path="),
            text.replace(&format!("archive.sha256={}\n", "2".repeat(64)), ""),
            text.replace(&"2".repeat(64), "wrong"),
            text.replace("activation=none", "activation=selected"),
            format!("{text}\n"),
        ] {
            assert!(Receipt::parse(&changed).is_err());
        }
    }
}
