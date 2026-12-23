//! Bounded local PCM evidence. Packet accounting is independent of COM.
use pianino_midi::project_file::sha256;
use std::fmt::Write;

pub mod control;
pub mod qpc;
pub mod trace;

const RATE: usize = 44_100;
const MAX_PACKETS: usize = 32_768;
const HEADER: usize = 44;
pub const SILENT: u32 = 2;

#[derive(Default)]
pub struct Take {
    data: Vec<u8>,
    limit: usize,
    packets: Vec<(u64, u64, usize, u32)>,
    expected: Option<u64>,
    gap: usize,
    overlap: usize,
    jumps: usize,
    bad_time: usize,
    cut: usize,
}

pub struct Recording {
    pub wav: Vec<u8>,
    pub metadata: String,
    pub silent: bool,
    pub partial: bool,
    pub facts: Facts,
}
impl Recording {
    /// The human-readable name of the exact selected output stays local to
    /// this private take. The persistent endpoint identifier remains a digest.
    pub fn describe_endpoint(&mut self, name: &str) -> Result<(), &'static str> {
        if name.len() > 1024 {
            return Err("Слишком длинное имя звукового выхода.");
        }
        let mut quoted = String::from("\"");
        for c in name.chars() {
            match c {
                '"' => quoted.push_str("\\\""),
                '\\' => quoted.push_str("\\\\"),
                c if c.is_control() => {
                    write!(quoted, "\\u{:04x}", c as u32).unwrap();
                }
                c => quoted.push(c),
            }
        }
        quoted.push('"');
        self.metadata = self.metadata.replacen("\"EndpointSha256\":", &format!("\"EndpointName\":{quoted},\"SystemMix\":true,\"DirectMicrophoneCapture\":false,\"EndpointSha256\":"), 1);
        Ok(())
    }
}

/// Observed packet/WAV facts. QPC values are in the 100 ns units returned by
/// IAudioCaptureClient, not raw performance-counter ticks or GUI time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    pub frames: u64,
    pub packets: u32,
    pub inserted: u64,
    pub overlap: u64,
    pub discontinuities: u32,
    pub timestamp_errors: u32,
    pub truncated: u64,
    pub first_qpc: u64,
    pub leading: u64,
    pub trailing: u64,
    pub clipped: u64,
    pub user_stopped: bool,
    pub failed: bool,
    pub limit_reached: bool,
}

fn hash(data: &[u8]) -> String {
    let mut s = String::with_capacity(64);
    for b in sha256(data) {
        write!(s, "{b:02x}").unwrap();
    }
    s
}

impl Take {
    pub fn new(seconds: u32) -> Result<Self, &'static str> {
        if !(1..=30).contains(&seconds) {
            return Err("Допустимо от 1 до 30 секунд.");
        }
        let limit = seconds as usize * RATE;
        let mut data = Vec::with_capacity(HEADER + limit * 4);
        data.resize(HEADER, 0);
        Ok(Self {
            limit,
            data,
            packets: Vec::with_capacity(MAX_PACKETS),
            ..Self::default()
        })
    }

    pub fn frames(&self) -> usize {
        self.data.len().saturating_sub(HEADER) / 4
    }

    pub fn full(&self) -> bool {
        self.frames() >= self.limit
    }

    pub fn packets(&self) -> usize {
        self.packets.len()
    }

    /// WASAPI client frames, stereo PCM16. Silent packets may omit data.
    /// Never resize beyond the preallocated timeline, even on a clock reset.
    pub fn push(
        &mut self,
        position: u64,
        qpc: u64,
        frames: usize,
        flags: u32,
        bytes: &[u8],
    ) -> Result<(), &'static str> {
        let silent = flags & SILENT != 0;
        if self.full()
            || self.packets.len() == MAX_PACKETS
            || !(1..=RATE).contains(&frames)
            || (!silent && bytes.len() != frames * 4)
        {
            return Err("Неверный пакет или исчерпан лимит записи.");
        }
        let next = position.checked_add(frames as u64);
        let uncertain = flags & 4 != 0 || next.is_none();
        // Refuse an impossible position jump before changing ANY accepted
        // packet counters or data. Even its timestamp must not be counted.
        if !uncertain
            && self
                .expected
                .is_some_and(|prev| position.abs_diff(prev) > self.limit as u64)
        {
            return Err("Разрыв позиции больше допустимой длительности.");
        }
        if uncertain
            || qpc == 0
            || self
                .packets
                .last()
                .is_some_and(|previous| previous.1 >= qpc)
        {
            self.bad_time += 1;
        }
        let mut skip = 0;
        if uncertain {
            self.expected = None;
        } else {
            if let Some(prev) = self.expected {
                let room = self.limit - self.frames();
                let gap = position.saturating_sub(prev).min(room as u64) as usize;
                self.gap += gap;
                self.data.resize(self.data.len() + 4 * gap, 0);
                skip = prev.saturating_sub(position).min(frames as u64) as usize;
                self.overlap += skip;
            }
            self.expected = self.expected.max(next);
        }
        self.jumps += usize::from(flags & 1 != 0);
        self.packets.push((position, qpc, frames, flags));
        let count = (frames - skip).min(self.limit - self.frames());
        self.cut += frames - skip - count;
        if silent {
            self.data.resize(self.data.len() + 4 * count, 0);
        } else {
            self.data
                .extend_from_slice(&bytes[4 * skip..4 * (skip + count)]);
        }
        Ok(())
    }

    /// No sender events are synthesized. The user can run recognition separately.
    pub fn finish(
        mut self,
        id: &str,
        endpoint: &str,
        stopped: bool,
        failed: bool,
    ) -> Result<Recording, &'static str> {
        let n = self.frames();
        if n == 0 {
            return Err("Нет звуковых пакетов. WAV не создан.");
        }
        if id.len() != 32 || !id.bytes().all(|x| x.is_ascii_hexdigit()) {
            return Err("Неверный идентификатор записи.");
        }
        let size = (n * 4) as u32;
        let mut header = &mut self.data[..HEADER];
        use std::io::Write as _;
        header.write_all(b"RIFF").unwrap();
        header.write_all(&(size + 36).to_le_bytes()).unwrap();
        header.write_all(b"WAVEfmt \x10\0\0\0\x01\0\x02\0").unwrap();
        header.write_all(&(RATE as u32).to_le_bytes()).unwrap();
        header.write_all(&(RATE as u32 * 4).to_le_bytes()).unwrap();
        header.write_all(b"\x04\0\x10\0data").unwrap();
        header.write_all(&size.to_le_bytes()).unwrap();

        let mut leading = n;
        let mut trailing = n;
        let mut clipped = 0;
        for (i, frame) in self.data[HEADER..].chunks_exact(4).enumerate() {
            if frame != [0; 4] {
                leading = leading.min(i);
                trailing = n - i - 1;
            }
            for pair in frame.chunks_exact(2) {
                let sample = i16::from_le_bytes([pair[0], pair[1]]);
                clipped += usize::from(sample.unsigned_abs() >= 32605);
            }
        }
        let partial = failed || self.gap + self.overlap + self.bad_time + self.jumps > 0;
        let state = if partial { "interrupted" } else { "captured" };
        let audio = hash(&self.data);
        let device = hash(endpoint.as_bytes());
        let bytes = self.data.len();
        let ms = n as f64 * 1000.0 / RATE as f64;
        let fraction = clipped as f64 / (2 * n) as f64;
        let mut metadata = format!(
            r#"{{"Schema":1,"Id":"{id}","State":"{state}","AnalysisEngine":"basic-pitch","AnalysisRun":false,
"AudioBytes":{bytes},"AudioSha256":"{audio}","EndpointSha256":"{device}","SentNotes":[],
"Capture":{{"CapturedDurationMs":{ms},"ProcessIsolated":false,"Discontinuities":{},"ClippedFraction":{fraction},"PartialCapture":{partial}}},
"CaptureDetails":{{"Schema":"pianino-game-audio-capture3173-v1","FramesWritten":{n},"PacketCount":{},"InsertedSilenceFrames":{},"TrimmedOverlapFrames":{},"TimestampErrors":{},"TruncatedTailFrames":{},"LimitReached":{}}},
"NativeLoopback":{{"UserStopped":{stopped},"CaptureError":{failed},"LeadingFrames":{leading},"TrailingFrames":{trailing},"ClippedSamples":{clipped},"PacketColumns":["DeviceFrame","Qpc100ns","Frames","Flags"],"Packets":["#,
            self.jumps,
            self.packets.len(),
            self.gap,
            self.overlap,
            self.bad_time,
            self.cut,
            self.full()
        );
        for (i, (pos, qpc, frames, flags)) in self.packets.iter().enumerate() {
            if i > 0 {
                metadata.push(',');
            }
            write!(metadata, "[{pos},{qpc},{frames},{flags}]").unwrap();
        }
        metadata.push_str("]}}\n");
        let facts = Facts {
            frames: n as u64,
            packets: self.packets.len() as u32,
            inserted: self.gap as u64,
            overlap: self.overlap as u64,
            discontinuities: self.jumps as u32,
            timestamp_errors: self.bad_time as u32,
            truncated: self.cut as u64,
            first_qpc: self.packets.first().map_or(0, |p| p.1),
            leading: leading as u64,
            trailing: trailing as u64,
            clipped: clipped as u64,
            user_stopped: stopped,
            failed,
            limit_reached: self.full(),
        };
        Ok(Recording {
            wav: self.data,
            metadata,
            silent: leading == n,
            partial,
            facts,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pianino_midi::legacy::JsonReader;

    const ID: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn capture_repairs_forward_gaps_trims_overlap_and_binds_stereo_bytes() {
        let mut t = Take::new(1).unwrap();
        t.push(101, 300, 2, SILENT, &[]).unwrap();
        t.push(105, 500, 1, 1, &[0, 128, 255, 127]).unwrap();
        t.push(105, 600, 2, 0, &[3, 0, 0, 0, 4, 0, 0, 0]).unwrap();
        t.push(107, 800, 1, SILENT, &[]).unwrap();
        assert_eq!((t.gap, t.overlap, t.jumps), (2, 1, 1));
        let r = t.finish(ID, "local endpoint", false, false).unwrap();
        assert!(!r.silent && r.partial);
        assert_eq!(r.wav.len(), 44 + 7 * 4);
        assert_eq!(r.wav[40..44], 28_u32.to_le_bytes());
        assert_eq!(r.wav[44..60], [0; 16]);
        assert_eq!(r.wav[60..68], [0, 128, 255, 127, 4, 0, 0, 0]);
        assert!(r.metadata.contains(&hash(&r.wav)));
        assert!(!r.metadata.contains("local endpoint"));
        assert!(r.metadata.contains("\"ClippedSamples\":2"));
        assert!(r.metadata.contains("\"LeadingFrames\":4"));
        assert!(r.metadata.contains("\"TrailingFrames\":1"));
        assert!(r.metadata.contains("[105,500,1,1]"));
        let mut json = JsonReader::new(&r.metadata);
        json.skip(0).unwrap();
        json.finish().unwrap();
    }

    #[test]
    fn silence_bad_times_and_missing_data_remain_distinct() {
        assert!(Take::new(0).is_err());
        assert!(Take::new(31).is_err());
        let mut t = Take::new(1).unwrap();
        assert!(t.push(0, 0, 1, 0, &[]).is_err());
        assert!(t.finish(ID, "", false, true).is_err());
        let mut t = Take::new(1).unwrap();
        t.push(1, 1, 10, SILENT, &[]).unwrap();
        let r = t.finish(ID, "", true, false).unwrap();
        assert!(r.silent && !r.partial);
        let mut t = Take::new(1).unwrap();
        t.push(u64::MAX, 0, 1, SILENT | 4, &[]).unwrap();
        t.push(5, 9, 2, SILENT, &[]).unwrap();
        assert_eq!((t.frames(), t.bad_time), (3, 1));
        assert!(t.push(u64::MAX - 1, 0, 1, SILENT, &[]).is_err());
        assert!(t.finish(ID, "", false, true).unwrap().partial);
    }

    #[test]
    fn rejected_packet_cannot_change_accepted_pcm_or_timestamp_accounting() {
        let mut t = Take::new(1).unwrap();
        t.push(100, 1000, 10, SILENT, &[]).unwrap();
        let before = t.data.clone();
        let packets = t.packets.clone();
        assert!(t.push(100000, 0, 1, SILENT, &[]).is_err());
        assert_eq!(t.data, before);
        assert_eq!(t.packets, packets);
        assert_eq!((t.bad_time, t.gap, t.overlap, t.jumps), (0, 0, 0, 0));
        assert_eq!(t.expected, Some(110));
        t.push(110, 2000, 1, SILENT, &[]).unwrap();
        let r = t.finish(ID, "fixture", false, true).unwrap();
        assert_eq!(
            (r.facts.frames, r.facts.packets, r.facts.timestamp_errors),
            (11, 2, 0)
        );
        assert!(r.partial);
    }

    #[test]
    fn capped_tail_does_not_allocate_past_the_requested_duration() {
        let mut t = Take::new(1).unwrap();
        let cap = t.data.capacity();
        t.push(0, 0, RATE - 1, SILENT, &[]).unwrap();
        t.push(RATE as u64 - 1, 1, 17, SILENT, &[]).unwrap();
        assert!(t.full());
        assert_eq!((t.frames(), t.cut, t.data.capacity()), (RATE, 16, cap));
        assert!(t.push(0, 0, 1, SILENT, &[]).is_err());
    }

    #[test]
    fn bad_qpc_does_not_hide_a_valid_device_gap_and_endpoint_name_is_json_escaped() {
        let mut t = Take::new(1).unwrap();
        t.push(100, 50, 2, SILENT, &[]).unwrap();
        t.push(105, 49, 1, SILENT, &[]).unwrap();
        let mut r = t
            .finish(ID, "private device identity", true, false)
            .unwrap();
        assert_eq!(
            (r.facts.frames, r.facts.inserted, r.facts.timestamp_errors),
            (6, 3, 1)
        );
        assert!(r.partial && r.silent);
        r.describe_endpoint("Выход \"А\"\\B\n").unwrap();
        assert!(
            r.metadata
                .contains("\"EndpointName\":\"Выход \\\"А\\\"\\\\B\\u000a\"")
        );
        assert!(
            r.metadata
                .contains("\"SystemMix\":true,\"DirectMicrophoneCapture\":false")
        );
        assert!(!r.metadata.contains("private device identity"));
        let mut json = JsonReader::new(&r.metadata);
        json.skip(0).unwrap();
        json.finish().unwrap();
        let previous = r.metadata.clone();
        assert!(r.describe_endpoint(&"x".repeat(1025)).is_err());
        assert_eq!(r.metadata, previous);
    }
}
