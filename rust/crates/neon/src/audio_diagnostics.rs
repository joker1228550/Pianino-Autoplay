//! Explicit, local sound evidence. A finalized capture, sender observation
//! and recognized MIDI have separate bindings and are never inferred from
//! an empty queue or a file's mere existence.
pub mod compare;
mod storage;
use pianino_midi::project_file::sha256;
use pianino_output::loopback::{
    Facts,
    trace::{Note, Snapshot},
};
use std::{collections::BTreeMap, fmt::Write};
pub use storage::{
    AnalysisBinding, AnalysisSession, CapturePlan, Inspection, Session, attach, recover,
};

pub const WAV_LIMIT: usize = 44 + 30 * 44_100 * 4;
pub const META_LIMIT: usize = 4 * 1024 * 1024;
pub const MIDI_LIMIT: usize = 32 * 1024 * 1024;
pub const BAD: &str =
    "Звуковая запись неполна, повреждена или изменилась. Исходные файлы сохранены.";

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
pub fn digest(value: &str) -> Result<[u8; 32], String> {
    if value.len() != 64
        || !value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(BAD.into());
    }
    let mut out = [0; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&value[i * 2..i * 2 + 2], 16).map_err(|_| BAD)?;
    }
    Ok(out)
}
pub fn id(value: &str) -> bool {
    value.len() == 32
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn fields<'a>(
    text: &'a str,
    header: &str,
    limit: usize,
) -> Result<BTreeMap<&'a str, &'a str>, String> {
    if text.len() > limit || !text.ends_with('\n') || text.contains('\r') {
        return Err(BAD.into());
    }
    let mut rows = text.lines();
    if rows.next() != Some(header) {
        return Err(BAD.into());
    }
    let mut out = BTreeMap::new();
    for row in rows {
        let (key, value) = row.split_once('=').ok_or(BAD)?;
        if key.is_empty() || value.is_empty() || out.insert(key, value).is_some() {
            return Err(BAD.into());
        }
    }
    Ok(out)
}
fn number(text: &str, limit: u64) -> Result<u64, String> {
    let value: u64 = text.parse().map_err(|_| BAD)?;
    if value > limit || value.to_string() != text {
        return Err(BAD.into());
    }
    Ok(value)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub id: String,
    pub seconds: u32,
    pub endpoint: [u8; 32],
    pub termination: String,
    pub started: u64,
    pub ended: u64,
    pub wav: [u8; 32],
    pub metadata: [u8; 32],
    pub sender: [u8; 32],
    pub facts: Facts,
}
impl Receipt {
    pub fn encode(&self) -> String {
        let f = self.facts;
        format!(
            "PIANINO-AUDIO-CAPTURE-1\nid={}\nseconds={}\nendpoint.sha256={}\ntermination={}\nstarted-qpc={}\nended-qpc={}\nwave.sha256={}\nmetadata.sha256={}\nsender.sha256={}\nframes={}\npackets={}\ninserted={}\noverlap={}\ndiscontinuities={}\ntimestamp-errors={}\ntruncated={}\nfirst-qpc={}\nleading={}\ntrailing={}\nclipped={}\nuser-stopped={}\nfailed={}\nlimit-reached={}\n",
            self.id,
            self.seconds,
            hex(&self.endpoint),
            self.termination,
            self.started,
            self.ended,
            hex(&self.wav),
            hex(&self.metadata),
            hex(&self.sender),
            f.frames,
            f.packets,
            f.inserted,
            f.overlap,
            f.discontinuities,
            f.timestamp_errors,
            f.truncated,
            f.first_qpc,
            f.leading,
            f.trailing,
            f.clipped,
            u8::from(f.user_stopped),
            u8::from(f.failed),
            u8::from(f.limit_reached)
        )
    }
    pub fn decode(text: &str) -> Result<Self, String> {
        let m = fields(text, "PIANINO-AUDIO-CAPTURE-1", 4096)?;
        let get = |k| m.get(k).copied().ok_or_else(|| BAD.to_owned());
        let num = |k, n| number(get(k)?, n);
        let frames = num("frames", 30 * 44_100)?;
        let result = Self {
            id: get("id")?.into(),
            seconds: num("seconds", 30)? as u32,
            endpoint: digest(get("endpoint.sha256")?)?,
            termination: get("termination")?.into(),
            started: num("started-qpc", u64::MAX)?,
            ended: num("ended-qpc", u64::MAX)?,
            wav: digest(get("wave.sha256")?)?,
            metadata: digest(get("metadata.sha256")?)?,
            sender: digest(get("sender.sha256")?)?,
            facts: Facts {
                frames,
                packets: num("packets", 32_768)? as u32,
                inserted: num("inserted", frames)?,
                overlap: num("overlap", 32_768 * 44_100)?,
                discontinuities: num("discontinuities", 32_768)? as u32,
                timestamp_errors: num("timestamp-errors", 32_768)? as u32,
                truncated: num("truncated", 44_100)?,
                first_qpc: num("first-qpc", u64::MAX)?,
                leading: num("leading", frames)?,
                trailing: num("trailing", frames)?,
                clipped: num("clipped", frames * 2)?,
                user_stopped: num("user-stopped", 1)? == 1,
                failed: num("failed", 1)? == 1,
                limit_reached: num("limit-reached", 1)? == 1,
            },
        };
        if !id(&result.id)
            || result.seconds == 0
            || frames == 0
            || frames > u64::from(result.seconds) * 44_100
            || result.facts.packets == 0
            || !matches!(
                result.termination.as_str(),
                "finished" | "stopped" | "cancelled" | "device-error" | "incomplete"
            )
            || result.started != 0 && result.ended < result.started
            || result.encode() != text
            || result.facts.limit_reached != (frames == u64::from(result.seconds) * 44_100)
            || result.termination == "incomplete" && result.facts.limit_reached
            || result.facts.failed
                != matches!(
                    result.termination.as_str(),
                    "cancelled" | "device-error" | "incomplete"
                )
            || result.facts.user_stopped
                != matches!(result.termination.as_str(), "stopped" | "cancelled")
        {
            return Err(BAD.into());
        }
        Ok(result)
    }
    pub fn partial(&self) -> bool {
        let f = self.facts;
        f.failed
            // Older V1 captures could time out just before the requested
            // frame count yet claim finished. Read them, but don't present
            // a short capture as complete or use it as latency evidence.
            || self.termination == "finished" && !f.limit_reached
            || f.inserted != 0
            || f.overlap != 0
            || f.discontinuities != 0
            || f.timestamp_errors != 0
    }
}

pub fn sender_encode(snapshot: &Snapshot) -> String {
    let mut text = format!(
        "PIANINO-AUDIO-SENDER-1\ncoverage=p09-owned-musical-input\nlost={}\n",
        snapshot.lost
    );
    for n in &snapshot.notes {
        writeln!(
            text,
            "note={},{},{},{}",
            n.session,
            n.pitch,
            u8::from(n.down),
            n.qpc
        )
        .unwrap();
    }
    text
}
pub fn sender_decode(text: &str) -> Result<Snapshot, String> {
    if text.len() > 2 * 1024 * 1024 || !text.ends_with('\n') || text.contains('\r') {
        return Err(BAD.into());
    }
    let mut rows = text.lines();
    if rows.next() != Some("PIANINO-AUDIO-SENDER-1")
        || rows.next() != Some("coverage=p09-owned-musical-input")
    {
        return Err(BAD.into());
    }
    let lost = number(
        rows.next()
            .and_then(|s| s.strip_prefix("lost="))
            .ok_or(BAD)?,
        u64::MAX,
    )?;
    let mut snapshot = Snapshot {
        notes: Vec::new(),
        lost,
    };
    for row in rows {
        if snapshot.notes.len() == pianino_output::loopback::trace::LIMIT {
            return Err(BAD.into());
        }
        let parts: Vec<_> = row.strip_prefix("note=").ok_or(BAD)?.split(',').collect();
        if parts.len() != 4 {
            return Err(BAD.into());
        }
        let n = Note {
            session: number(parts[0], u64::MAX)?,
            pitch: number(parts[1], 127)? as u8,
            down: number(parts[2], 1)? == 1,
            qpc: number(parts[3], u64::MAX)?,
        };
        if n.session == 0 || n.qpc == 0 {
            return Err(BAD.into());
        }
        snapshot.notes.push(n);
    }
    if sender_encode(&snapshot) != text {
        return Err(BAD.into());
    }
    Ok(snapshot)
}

/// Only our finalized PCM16 stereo 44.1 kHz stream, with a complete header.
pub fn wave(bytes: &[u8]) -> Result<(u64, u64, u64, u64), String> {
    if bytes.len() < 48
        || bytes.len() > WAV_LIMIT
        || (bytes.len() - 44) % 4 != 0
        || &bytes[..4] != b"RIFF"
        || &bytes[8..24] != b"WAVEfmt \x10\0\0\0\x01\0\x02\0"
        || &bytes[24..40] != b"\x44\xac\0\0\x10\xb1\x02\0\x04\0\x10\0data"
        || u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize != bytes.len() - 8
        || u32::from_le_bytes(bytes[40..44].try_into().unwrap()) as usize != bytes.len() - 44
    {
        return Err(BAD.into());
    }
    let frames = (bytes.len() - 44) as u64 / 4;
    let (mut leading, mut trailing, mut clipped) = (frames, frames, 0);
    for (i, frame) in bytes[44..].chunks_exact(4).enumerate() {
        if frame != [0; 4] {
            leading = leading.min(i as u64);
            trailing = frames - i as u64 - 1;
        }
        for sample in frame.chunks_exact(2) {
            clipped +=
                u64::from(i16::from_le_bytes(sample.try_into().unwrap()).unsigned_abs() >= 32605);
        }
    }
    Ok((frames, leading, trailing, clipped))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Interrupted,
    Unpublished,
    Recorded,
    NoPackets,
    Cancelled,
    DeviceError,
}
impl State {
    pub fn label(self) -> &'static str {
        match self {
            Self::Interrupted => "interrupted",
            Self::Unpublished => "unpublished",
            Self::Recorded => "recorded",
            Self::NoPackets => "no-packets",
            Self::Cancelled => "cancelled",
            Self::DeviceError => "device-error",
        }
    }
}

/// Compact public report; private filenames, device IDs and note payloads
/// stay in the explicitly selected take and never enter general diagnostics.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub fingerprint: String,
    pub state: State,
    pub termination: String,
    pub frames: u64,
    pub packets: u32,
    pub partial: bool,
    pub silent: bool,
    pub sender_notes: usize,
    pub sender_lost: u64,
    pub gaps: u64,
    pub overlaps: u64,
    pub timestamp_errors: u32,
    pub leading: u64,
    pub trailing: u64,
    pub clipped: u64,
    pub first_qpc: u64,
    pub analysis: String,
    pub comparison: String,
}
impl Report {
    pub fn encode(&self) -> String {
        format!(
            "PIANINO-AUDIO-INSPECTION-1\nfingerprint={}\nstate={}\ntermination={}\nframes={}\npackets={}\npartial={}\nsilent={}\nsender.notes={}\nsender.lost={}\ngaps={}\noverlaps={}\ntimestamp-errors={}\nleading={}\ntrailing={}\nclipped={}\nfirst-qpc={}\nanalysis={}\ncomparison={}\nwrites=none\nnetwork=none\n",
            self.fingerprint,
            self.state.label(),
            self.termination,
            self.frames,
            self.packets,
            u8::from(self.partial),
            u8::from(self.silent),
            self.sender_notes,
            self.sender_lost,
            self.gaps,
            self.overlaps,
            self.timestamp_errors,
            self.leading,
            self.trailing,
            self.clipped,
            self.first_qpc,
            self.analysis,
            self.comparison
        )
    }
    pub fn decode(text: &str) -> Result<Self, String> {
        let m = fields(text, "PIANINO-AUDIO-INSPECTION-1", 4096)?;
        let get = |k| m.get(k).copied().ok_or_else(|| BAD.to_owned());
        let num = |k, n| number(get(k)?, n);
        let state = match get("state")? {
            "interrupted" => State::Interrupted,
            "unpublished" => State::Unpublished,
            "recorded" => State::Recorded,
            "no-packets" => State::NoPackets,
            "cancelled" => State::Cancelled,
            "device-error" => State::DeviceError,
            _ => return Err(BAD.into()),
        };
        let result = Self {
            fingerprint: hex(&digest(get("fingerprint")?)?),
            state,
            termination: get("termination")?.into(),
            frames: num("frames", 30 * 44_100)?,
            packets: num("packets", 32768)? as u32,
            partial: num("partial", 1)? == 1,
            silent: num("silent", 1)? == 1,
            sender_notes: num("sender.notes", 16384)? as usize,
            sender_lost: num("sender.lost", u64::MAX)?,
            gaps: num("gaps", 30 * 44_100)?,
            overlaps: num("overlaps", 32768 * 44_100)?,
            timestamp_errors: num("timestamp-errors", 32768)? as u32,
            leading: num("leading", 30 * 44_100)?,
            trailing: num("trailing", 30 * 44_100)?,
            clipped: num("clipped", 60 * 44_100)?,
            first_qpc: num("first-qpc", u64::MAX)?,
            analysis: get("analysis")?.into(),
            comparison: get("comparison")?.into(),
        };
        if !matches!(
            result.analysis.as_str(),
            "absent" | "completed" | "unpublished" | "stale-or-unbound"
        ) || !matches!(
            result.termination.as_str(),
            "finished"
                | "stopped"
                | "cancelled"
                | "device-error"
                | "no-packets"
                | "interrupted"
                | "incomplete"
        ) || result.comparison.len() > 512
            || result.encode() != text
        {
            return Err(BAD.into());
        }
        Ok(result)
    }
    pub fn caption(&self) -> String {
        let state = match self.state {
            State::Interrupted => "Запись прервана: готового WAV нет",
            State::Unpublished => "Файлы сохранены, публикация прервана; доступно восстановление",
            State::Recorded => {
                if self.silent {
                    "Получены пакеты с тишиной"
                } else {
                    "WAV сохранён и связан с метаданными"
                }
            }
            State::NoPackets => "Устройство не передало звуковых пакетов",
            State::Cancelled => "Запись отменена до получения звука",
            State::DeviceError => "Устройство завершило захват с ошибкой",
        };
        let analysis = match self.analysis.as_str() {
            "absent" => "нет привязанного heard.mid; прошлые попытки сохраняются отдельно",
            "completed" => "heard.mid связан с этим WAV",
            "unpublished" => "готовые файлы требуют завершения публикации",
            _ => "неполный, устаревший или неподтверждённый результат",
        };
        let reason = match self.termination.as_str() {
            "finished" if self.partial => "автоматическая остановка; запись неполная",
            "finished" => "достигнут выбранный предел",
            "incomplete" => "истекло время, но получены не все кадры",
            "stopped" => "остановлено пользователем",
            "cancelled" => "отменено пользователем",
            "device-error" => "ошибка устройства",
            "no-packets" => "пакеты не получены",
            _ => "незавершённая операция",
        };
        format!(
            "{state} · {reason}\r\nДлительность: {:.3} с; пакеты: {}; неполная запись: {}.\r\nПропуски/перекрытия: {}/{} кадров; ошибки времени: {}; первый QPC (100 нс): {}.\r\nТишина до/после: {:.1}/{:.1} мс; clipping: {} сэмплов.\r\nСобственные музыкальные клавиши P09: {}; потеряно/не подтверждено: {}.\r\nАнализ: {analysis}.\r\n{}\r\nОбщий микс не доказывает принятие команд игрой. Данные сохраняются локально.",
            self.frames as f64 / 44100.,
            self.packets,
            if self.partial { "да" } else { "нет" },
            self.gaps,
            self.overlaps,
            self.timestamp_errors,
            self.first_qpc,
            self.leading as f64 / 44.1,
            self.trailing as f64 / 44.1,
            self.clipped,
            self.sender_notes,
            self.sender_lost,
            self.comparison
        )
    }
}

pub(crate) fn fingerprint(bytes: &[u8]) -> String {
    hex(&sha256(bytes))
}
