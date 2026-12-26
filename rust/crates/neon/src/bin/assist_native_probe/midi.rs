//! A separate receipt for the actual MIDI-only coordinator. Every injected
//! production edge belongs to the two child windows retained by this probe.
use super::{Target, TargetEdge, edges_json, quote, wait, wait_result};
use pianino_assist::majestic::{self, ManualTiming, Profile, Review, Tempo, TimingChoice};
use pianino_neon::{
    acapella::{
        commands::UiCommand,
        input::{InputBackend, windows::WindowInput},
        midi_only::MidiCommands,
        midi_only_live::{Job, Phase, Request, Snapshot},
        scheduler::{KeyPlan, TimedEdge},
        voice_key::PhysicalKey,
    },
    keys::Mapping,
};
use std::{
    path::Path,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

const SCANS: [u16; 2] = [20, 21];
const DURATION: u64 = 92_611;
const PLAN_TOTAL: usize = 4;
const HOLD_MS: u16 = 500;
const MAX_LATE_MS: u16 = 90;

fn fixture() -> Result<Arc<Review>, String> {
    // Original isolated test notes: C4 at 0 ms, D4 at 1600 ms. The reviewed
    // manual hold is exactly 500 ms; no external musical work is involved.
    const MIDI: &[u8] = b"MThd\0\0\0\x06\0\0\0\x01\x01\xf4MTrk\0\0\0\x17\0\x90\x3c\x40\x83\x10\x80\x3c\0\x89\x30\x90\x3e\x40\x83\x10\x80\x3e\0\0\xff\x2f\0";
    let project = pianino_midi::Project::open(MIDI).map_err(|e| format!("fixture MIDI: {e:?}"))?;
    let layout = Mapping::Virtual.preparation();
    let review = majestic::prepare_with_timing(
        &project,
        &layout,
        Tempo::Keep,
        Profile::Preparation,
        Some(false),
        TimingChoice::Manual(ManualTiming {
            hold_ms: HOLD_MS,
            modifier_lead_ms: 2,
            max_notes_per_burst: 128,
            burst_gap_ms: 2,
        }),
    )
    .map_err(str::to_owned)?;
    let plan = KeyPlan::prepare_midi_only(&review, &layout).map_err(str::to_owned)?;
    let expected = [
        TimedEdge {
            frame: 0,
            code: 20,
            down: true,
        },
        TimedEdge {
            frame: 22_050,
            code: 20,
            down: false,
        },
        TimedEdge {
            frame: 70_560,
            code: 21,
            down: true,
        },
        TimedEdge {
            frame: 92_610,
            code: 21,
            down: false,
        },
    ];
    if plan.timeline().duration() != DURATION || plan.events() != expected {
        return Err("MIDI native fixture no longer matches the reviewed exact plan".into());
    }
    Ok(Arc::new(review))
}

fn snapshot_json(state: &Snapshot) -> String {
    let timing = state.timing.map_or("null".into(), |t| format!(
        "{{\"total\":{},\"processed\":{},\"delivered\":{},\"skipped\":{},\"restored\":{},\"max_due_lag_frames\":{},\"deadline_failed\":{}}}",
        t.total, t.processed, t.delivered, t.skipped, t.restored,
        t.max_due_lag_frames, t.deadline_failed
    ));
    format!(
        "{{\"phase\":{},\"frame\":{},\"duration\":{},\"timing\":{},\"completed\":{},\"cleanup_confirmed\":{},\"helper_keys_clean\":{},\"helper_final_ack\":{},\"error\":{}}}",
        quote(&format!("{:?}", state.phase)),
        state.frame,
        state.duration,
        timing,
        state.completed,
        state.cleanup_confirmed,
        state.helper_keys_clean,
        state.helper_final_ack,
        state.error.as_deref().map_or("null".into(), quote)
    )
}

struct PauseProof {
    frame: u64,
    after_wait_frame: u64,
    held_before: usize,
    held_after: usize,
    event_count_before_wait: usize,
    event_count_after_wait: usize,
    seek_before_frame: u64,
    seek_after_frame: u64,
    event_count_before_seek: usize,
    event_count_after_seek: usize,
    seek_ticket_changed: bool,
    resumed: bool,
}
impl PauseProof {
    fn valid(&self) -> bool {
        self.frame == self.after_wait_frame
            && self.held_before == 1
            && self.held_after == 0
            && self.event_count_before_wait == self.event_count_after_wait
            && self.seek_before_frame > 0
            && self.seek_after_frame == 0
            && self.event_count_before_seek == self.event_count_after_seek
            && self.seek_ticket_changed
            && self.resumed
    }
    fn json(&self) -> String {
        format!(
            "{{\"frame\":{},\"after_wait_frame\":{},\"held_before\":{},\"held_after\":{},\"event_count_before_wait\":{},\"event_count_after_wait\":{},\"seek_before_frame\":{},\"seek_after_frame\":{},\"event_count_before_seek\":{},\"event_count_after_seek\":{},\"seek_ticket_changed\":{},\"resumed\":{}}}",
            self.frame,
            self.after_wait_frame,
            self.held_before,
            self.held_after,
            self.event_count_before_wait,
            self.event_count_after_wait,
            self.seek_before_frame,
            self.seek_after_frame,
            self.event_count_before_seek,
            self.event_count_after_seek,
            self.seek_ticket_changed,
            self.resumed
        )
    }
}

fn balanced(target: &[TargetEdge], alternate: &[TargetEdge]) -> bool {
    if alternate.iter().any(|e| e.down) {
        return false;
    }
    let mut trace: Vec<_> = target.iter().chain(alternate).collect();
    trace.sort_by_key(|e| e.qpc_100ns);
    let mut held = [false; 2];
    for event in trace {
        let Some(index) = SCANS.iter().position(|&scan| scan == event.scan) else {
            return false;
        };
        // Production WindowInput does not use the observer fixture TAG.
        if event.extra != 0 || event.qpc_100ns == 0 || held[index] == event.down {
            return false;
        }
        held[index] = event.down;
    }
    held == [false; 2]
}

fn run_case(
    root: &Path,
    name: &str,
    review: Arc<Review>,
    target: &Target,
    alternate: &Target,
) -> Result<String, String> {
    target.focus(alternate)?;
    let since = Instant::now();
    let from = target.edges(0)?.len();
    let alternate_from = alternate.edges(0)?.len();
    let diagnostic_root = root.join("midi").join(name);
    std::fs::create_dir_all(&diagnostic_root).map_err(|e| e.to_string())?;
    let job = Job::start(Request {
        diagnostic_root,
        review,
        layout: Mapping::Virtual.preparation(),
        target: target.selection.clone(),
        commands: MidiCommands::from_shortcuts([0x71, 0x72, 0x73]),
        max_late_ms: MAX_LATE_MS,
        authorized: true,
    })?;
    let handle = job.ui_handle();
    let mut transitions = vec![snapshot_json(&job.snapshot())];
    wait(
        || {
            (job.snapshot().phase == Phase::AwaitingStart
                && handle.state().enabled(UiCommand::Start))
                || job.finished()
        },
        Duration::from_secs(8),
        "MIDI armed",
    )?;
    if job.finished() {
        let (state, result) = job.finish_with_snapshot();
        return Err(format!(
            "early MIDI completion: {} {result:?}",
            snapshot_json(&state)
        ));
    }
    transitions.push(snapshot_json(&job.snapshot()));
    let mut observed_down = false;
    let mut held_before_action = 0;
    let mut pause = None;
    if name == "stop-before-start" {
        job.stop();
    } else {
        handle
            .request(handle.state().ticket, UiCommand::Start)
            .map_err(str::to_owned)?;
        wait(
            || job.snapshot().phase == Phase::Playing || job.finished(),
            Duration::from_secs(8),
            "MIDI playing",
        )?;
        if job.finished() {
            let (state, result) = job.finish_with_snapshot();
            return Err(format!(
                "MIDI never played: {} {result:?}",
                snapshot_json(&state)
            ));
        }
        transitions.push(snapshot_json(&job.snapshot()));
        wait_result(
            || {
                Ok((target.held()? > 0
                    && (name != "pause-seek-complete" || job.snapshot().frame > 0))
                    || job.finished())
            },
            Duration::from_secs(3),
            "actual owned MIDI Down",
        )?;
        if job.finished() {
            let (state, result) = job.finish_with_snapshot();
            return Err(format!(
                "MIDI held key not observed: {} {result:?}",
                snapshot_json(&state)
            ));
        }
        held_before_action = target.held()?;
        observed_down = target.edges(from)?.iter().any(|e| e.down);
        if name == "pause-seek-complete" {
            handle
                .request(handle.state().ticket, UiCommand::Pause)
                .map_err(str::to_owned)?;
            wait(
                || job.snapshot().phase == Phase::Paused || job.finished(),
                Duration::from_secs(2),
                "MIDI paused",
            )?;
            if job.snapshot().phase != Phase::Paused {
                return Err("MIDI terminated before Pause".into());
            }
            let paused = job.snapshot();
            transitions.push(snapshot_json(&paused));
            wait_result(
                || Ok(target.held()? == 0),
                Duration::from_secs(2),
                "MIDI Pause Up queue",
            )?;
            let held_after = target.held()?;
            let event_count_before_wait = target.edges(from)?.len();
            thread::sleep(Duration::from_millis(120));
            let after_wait_frame = job.snapshot().frame;
            let event_count_after_wait = target.edges(from)?.len();
            let seek_before_frame = job.snapshot().frame;
            let event_count_before_seek = target.edges(from)?.len();
            let ticket = handle.state().ticket;
            handle
                .request(ticket, UiCommand::SeekBackward)
                .map_err(str::to_owned)?;
            wait(
                || {
                    (job.snapshot().phase == Phase::Paused
                        && job.snapshot().frame == 0
                        && handle.state().ticket != ticket
                        && handle.state().enabled(UiCommand::Resume))
                        || job.finished()
                },
                Duration::from_secs(2),
                "MIDI explicit backward seek",
            )?;
            let sought = job.snapshot();
            if sought.phase != Phase::Paused {
                return Err("MIDI terminated before seek completion".into());
            }
            transitions.push(snapshot_json(&sought));
            let event_count_after_seek = target.edges(from)?.len();
            let seek_ticket_changed = handle.state().ticket != ticket;
            handle
                .request(handle.state().ticket, UiCommand::Resume)
                .map_err(str::to_owned)?;
            wait(
                || job.snapshot().phase == Phase::Playing || job.finished(),
                Duration::from_secs(2),
                "MIDI resumed",
            )?;
            let resumed = job.snapshot();
            transitions.push(snapshot_json(&resumed));
            pause = Some(PauseProof {
                frame: paused.frame,
                after_wait_frame,
                held_before: held_before_action,
                held_after,
                event_count_before_wait,
                event_count_after_wait,
                seek_before_frame,
                seek_after_frame: sought.frame,
                event_count_before_seek,
                event_count_after_seek,
                seek_ticket_changed,
                resumed: resumed.phase == Phase::Playing,
            });
        } else {
            transitions.push(snapshot_json(&job.snapshot()));
            match name {
                "stop-owned-key" => job.stop(),
                "focus-loss" => alternate.focus(target)?,
                "drop-owned-key" => {}
                _ => return Err("unknown MIDI native case".into()),
            }
        }
    }
    let (state, result) = if name == "drop-owned-key" {
        // Job's production Drop now waits for the actual coordinator join.
        drop(job);
        let state = handle.snapshot();
        let result = state.error.clone().map_or(Ok(()), Err);
        (state, result)
    } else {
        let mut cleaning_recorded = false;
        wait(
            || {
                let state = job.snapshot();
                if state.phase == Phase::Cleaning && !cleaning_recorded {
                    transitions.push(snapshot_json(&state));
                    cleaning_recorded = true;
                }
                job.finished()
            },
            Duration::from_secs(12),
            "MIDI joined terminal",
        )?;
        job.finish_with_snapshot()
    };
    transitions.push(snapshot_json(&state));
    target.focus(alternate)?;
    wait_result(
        || Ok(target.held()? == 0 && alternate.held()? == 0),
        Duration::from_secs(2),
        "MIDI receiver release queues",
    )?;
    let final_target_held = target.held()?;
    let final_alternate_held = alternate.held()?;
    let selected = WindowInput::selected(&target.selection)?;
    let mut final_global_keys_up = true;
    for key in Mapping::Virtual
        .preparation()
        .iter()
        .flatten()
        .map(|key| PhysicalKey(u16::from(key.code)))
        .chain([PhysicalKey(0x2a), PhysicalKey(0x36)])
    {
        final_global_keys_up &= !selected.already_down(key)?;
    }
    let raw = target.edges(from)?;
    let alternate_raw = alternate.edges(alternate_from)?;
    let completed = name == "pause-seek-complete";
    let before_start = name == "stop-before-start";
    let focus_loss = name == "focus-loss";
    let timing_valid = if before_start {
        state.timing.is_none()
    } else {
        state.timing.is_some_and(|t| {
            t.total == PLAN_TOTAL
                && t.processed <= PLAN_TOTAL
                && !t.deadline_failed
                && t.max_due_lag_frames
                    <= u64::from(MAX_LATE_MS) * u64::from(pianino_preview::RATE) / 1000
                && t.restored == 0
                && t.skipped == 0
                && if completed {
                    t.processed == PLAN_TOTAL && t.delivered == 5
                } else {
                    (1..=PLAN_TOTAL).contains(&t.delivered)
                }
        })
    };
    let raw_valid = balanced(&raw, &alternate_raw)
        && (focus_loss || alternate_raw.is_empty())
        && if before_start {
            raw.is_empty() && alternate_raw.is_empty()
        } else {
            raw.iter().any(|e| e.down) && raw.iter().chain(&alternate_raw).any(|e| !e.down)
        }
        && (!completed
            || raw.iter().filter(|e| e.down).count() == 3
                && raw.iter().filter(|e| !e.down).count() == 3);
    let success = state.phase == Phase::Closed
        && state.duration == DURATION
        && state.cleanup_confirmed
        && state.helper_keys_clean
        && state.helper_final_ack
        && state.completed == completed
        && result.is_err() == focus_loss
        && state.error.as_ref() == result.as_ref().err()
        && (!completed || state.frame == DURATION)
        && observed_down != before_start
        && (held_before_action > 0) != before_start
        && timing_valid
        && raw_valid
        && pause.as_ref().is_none_or(PauseProof::valid)
        && (pause.is_some() == completed)
        && final_target_held == 0
        && final_alternate_held == 0
        && final_global_keys_up;
    let json = format!(
        "{{\"name\":{},\"elapsed_ms\":{},\"worker_joined\":true,\"result_ok\":{},\"result_error\":{},\"observed_down\":{},\"held_before_action\":{},\"final_target_held\":{},\"final_alternate_held\":{},\"final_global_keys_up\":{},\"transitions\":[{}],\"final\":{},\"target_events\":{},\"alternate_events\":{},\"pause\":{}}}",
        quote(name),
        since.elapsed().as_millis(),
        result.is_ok(),
        result.err().as_deref().map_or("null".into(), quote),
        observed_down,
        held_before_action,
        final_target_held,
        final_alternate_held,
        final_global_keys_up,
        transitions.join(","),
        snapshot_json(&state),
        edges_json(&raw),
        edges_json(&alternate_raw),
        pause.map_or("null".into(), |p| p.json())
    );
    if success {
        Ok(json)
    } else {
        Err(format!("native MIDI coordinator case refused: {json}"))
    }
}

pub(super) fn run(root: &Path, target: &Target, alternate: &Target) -> Result<(), String> {
    let review = fixture()?;
    let mut cases = Vec::new();
    let mut failures = Vec::new();
    for name in [
        "pause-seek-complete",
        "stop-owned-key",
        "drop-owned-key",
        "focus-loss",
        "stop-before-start",
    ] {
        match run_case(root, name, Arc::clone(&review), target, alternate) {
            Ok(json) => cases.push(json),
            Err(error) => {
                failures.push(format!("{name}: {error}"));
                break;
            }
        }
    }
    let output = format!(
        "{{\"schema\":\"pianino-midi-native-probe-v1\",\"scope\":\"owned Windows child targets and original synthetic notes\",\"physical_input_acceptance\":false,\"real_game_acceptance\":false,\"target_pid\":{},\"target_title\":{},\"alternate_pid\":{},\"alternate_title\":{},\"fixture\":{{\"music_scans\":[20,21],\"plan_total\":4,\"duration\":92611,\"hold_ms\":500}},\"cases\":[{}],\"failures\":[{}]}}\n",
        target.child.id(),
        quote(&target.title),
        alternate.child.id(),
        quote(&alternate.title),
        cases.join(","),
        failures
            .iter()
            .map(|e| quote(e))
            .collect::<Vec<_>>()
            .join(",")
    );
    std::fs::write(root.join("midi-native.json"), output).map_err(|e| e.to_string())?;
    if failures.is_empty() {
        println!(
            "Native MIDI receipt: {}",
            root.join("midi-native.json").display()
        );
        Ok(())
    } else {
        Err(failures.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn original_midi_fixture_has_exact_reviewed_production_deadlines() {
        fixture().unwrap();
    }
    #[test]
    fn global_owned_trace_requires_exact_down_up_and_production_tag() {
        let edge = |down, extra, qpc_100ns| TargetEdge {
            scan: 20,
            down,
            extra,
            qpc_100ns,
        };
        assert!(balanced(&[edge(true, 0, 1)], &[edge(false, 0, 2)]));
        assert!(!balanced(&[edge(true, 0, 1)], &[]));
        assert!(!balanced(&[edge(false, 0, 1)], &[]));
        assert!(!balanced(
            &[edge(true, 0, 1), edge(true, 0, 2), edge(false, 0, 3)],
            &[]
        ));
        assert!(!balanced(&[edge(true, 1, 1), edge(false, 1, 2)], &[]));
        assert!(!balanced(&[], &[edge(true, 0, 1), edge(false, 0, 2)]));
    }
}
