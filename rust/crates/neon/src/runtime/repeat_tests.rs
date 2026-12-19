//! Small PCM fixtures exercise the production worker loop with a controlled
//! endpoint and wait boundary. No sleeps, physical device or user corpus.
use super::*;
use std::rc::Rc;

#[derive(Clone, Copy)]
enum Command {
    Pause,
    Stop,
    Fail,
}

#[derive(Clone, Copy)]
enum Trigger {
    Drain(usize, Command),
    Prime(usize, Command),
    Started(usize, Command),
}

#[derive(Default)]
struct Pipe {
    queue: Vec<i16>,
    played: Vec<i16>,
    running: bool,
    starts: usize,
    drains: usize,
    resets: usize,
    trigger: Option<Trigger>,
}

#[derive(Clone)]
struct Device {
    pipe: Rc<RefCell<Pipe>>,
    run: Arc<Run>,
    gate: Arc<StartGate>,
}

impl Device {
    fn new(player: &Player, job: &Job, trigger: Option<Trigger>) -> Self {
        let pipe = Pipe {
            trigger,
            ..Pipe::default()
        };
        Self {
            pipe: Rc::new(RefCell::new(pipe)),
            run: job.run.clone(),
            gate: player.gate.clone(),
        }
    }

    fn consume(&self) {
        let mut pipe = self.pipe.borrow_mut();
        if pipe.running {
            let samples = std::mem::take(&mut pipe.queue);
            pipe.played.extend(samples);
        }
    }

    fn command(&self, command: Command) -> Result<(), String> {
        match command {
            Command::Pause => {
                self.run.toggles.fetch_or(1, AcqRel);
                Ok(())
            }
            Command::Stop => {
                self.gate.cancel();
                self.run.disarm();
                Ok(())
            }
            Command::Fail => Err("controlled endpoint reset failure".into()),
        }
    }
}

impl Sink for Device {
    fn capacity(&self) -> usize {
        1024
    }

    fn padding(&self) -> Result<usize, String> {
        Ok(self.pipe.borrow().queue.len())
    }

    fn submit(&mut self, pcm: &[i16]) -> Result<(), String> {
        let mut pipe = self.pipe.borrow_mut();
        assert!(pipe.queue.len() + pcm.len() <= self.capacity());
        pipe.queue.extend_from_slice(pcm);
        let command = match pipe.trigger {
            Some(Trigger::Prime(pass, command)) if pass == pipe.drains && !pipe.running => {
                pipe.trigger = None;
                Some(command)
            }
            _ => None,
        };
        drop(pipe);
        command.map_or(Ok(()), |command| self.command(command))
    }

    fn start(&mut self) -> Result<(), String> {
        let mut pipe = self.pipe.borrow_mut();
        assert!(!pipe.queue.is_empty());
        pipe.starts += 1;
        pipe.running = true;
        let command = match pipe.trigger {
            Some(Trigger::Started(start, command)) if start == pipe.starts => {
                pipe.trigger = None;
                // The endpoint consumed a bounded prefix before the request
                // arrived. Resume must not replay these already audible frames.
                let samples: Vec<_> = pipe.queue.drain(..17).collect();
                pipe.played.extend(samples);
                Some(command)
            }
            _ => None,
        };
        drop(pipe);
        command.map_or(Ok(()), |command| self.command(command))
    }

    fn pause(&mut self) -> Result<(), String> {
        self.pipe.borrow_mut().running = false;
        Ok(())
    }

    fn reset(&mut self) -> Result<(), String> {
        let mut pipe = self.pipe.borrow_mut();
        pipe.resets += 1;
        if pipe.running && pipe.queue.is_empty() {
            pipe.drains += 1;
        }
        let command = match pipe.trigger {
            Some(Trigger::Drain(pass, command)) if pass == pipe.drains => {
                pipe.trigger = None;
                Some(command)
            }
            _ => None,
        };
        pipe.running = false;
        pipe.queue.clear();
        drop(pipe);
        command.map_or(Ok(()), |command| self.command(command))
    }
}

fn music() -> (Song, Bank) {
    let data = [0, 0x90, 60, 80, 4, 0x80, 60, 0, 0, 0xff, 0x2f, 0];
    let mut midi = b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk".to_vec();
    midi.extend((data.len() as u32).to_be_bytes());
    midi.extend(data);
    let mut bytes = b"PNPIANO1".to_vec();
    bytes.extend(44_100_i32.to_le_bytes());
    bytes.extend(66_i32.to_le_bytes());
    bytes.extend(0.6_f64.to_le_bytes());
    for (lo, hi) in [(1, 80), (81, 127)] {
        for region in 0..33_i32 {
            let first = 21 + region * 88 / 33;
            let last = 20 + (region + 1) * 88 / 33;
            for value in [first, last, first, lo, hi, 1, 5, 6] {
                bytes.extend(value.to_le_bytes());
            }
            bytes.extend(0.0_f64.to_le_bytes());
            bytes.extend(1.0_f64.to_le_bytes());
            for sample in [500_i16, 1400, 700, -1200, -400, 0] {
                bytes.extend(sample.to_le_bytes());
            }
        }
    }
    (
        pianino_midi::parse(&midi).unwrap(),
        Bank::decode(&bytes).unwrap(),
    )
}

fn begin(duration: u64, range: Option<Range<u64>>, cue: u64, repeat: bool) -> (Player, Job) {
    let mut player = tests::fixture();
    player.duration = duration;
    player.set_volume(100);
    if let Some(range) = range {
        player.audition(range).unwrap();
    } else {
        player.cue(cue).unwrap();
    }
    player.set_repeat(repeat).unwrap();
    player.action(0);
    let job = player.mailbox.take().unwrap();
    (player, job)
}

fn plan<'a>(song: &Song, bank: &'a Bank, job: &Job) -> Preview<'a> {
    let mut preview = Preview::prepare_tone(
        song,
        bank,
        job.speed,
        None,
        job.range.clone(),
        job.sound.tone,
    )
    .unwrap();
    if job.range.is_none() {
        preview.pad_to(job.length).unwrap();
    }
    preview.set_gain(job.sound.gain);
    preview.protect_peaks();
    preview
}

fn expected(song: &Song, bank: &Bank, job: &Job) -> Vec<i16> {
    let mut preview = plan(song, bank, job);
    let mut pcm = vec![0; preview.status().duration as usize];
    preview.play();
    assert_eq!(preview.render(&mut pcm), pcm.len());
    pcm[job.sound.anchor as usize..].to_vec()
}

#[test]
fn configuration_is_captured_and_cancelled_open_can_be_replaced_immediately() {
    let mut player = tests::fixture();
    player.cue(511).unwrap();
    player.set_repeat(true).unwrap();
    player.action(0);
    let first = player.mailbox.take().unwrap();
    let captured = player.repeat_snapshot();
    assert!(captured.armed && captured.enabled);
    assert_eq!((captured.start, captured.end), (511, player.duration));
    assert!(player.set_repeat(false).is_err());
    player.action(2);
    assert_eq!(player.read().0, Phase::Stopping);
    assert!(!player.repeat_snapshot().armed);
    player.set_repeat(false).unwrap();
    assert!(first.run.repeat);
    assert!(!first.run.complete_pass());
    player.action(0);
    let second = player.mailbox.take().unwrap();
    assert_ne!(first.run.id, second.run.id);
    assert!(!second.run.repeat);
    assert_eq!(second.sound.anchor, 0);
    first.run.publish(Phase::Error, 0);
    assert_eq!(player.read().0, Phase::Opening);
    assert!(second.run.complete_pass());
    second.run.publish(Phase::Finished, 123);
    player.set_repeat(true).unwrap();
    let idle = player.repeat_snapshot();
    assert!(idle.enabled && !idle.armed);
    assert_eq!((idle.run_id, idle.completed), (second.run.id, 1));
    player.action(2);
    assert_eq!(player.read(), (Phase::Stopped, 0));
    assert!(!second.run.complete_pass());
}

#[test]
fn repeat_refuses_queue_manual_and_assigned_but_allows_one_explicit_count_in() {
    for mode in 0..3 {
        let mut player = tests::fixture();
        match mode {
            0 => player.queue_start(100, 0).unwrap(),
            1 => player.manual().unwrap(),
            _ => player.assigned = Some(vec![false, true]),
        }
        assert!(player.set_repeat(true).is_err());
        assert!(player.set_repeat(false).is_err());
        assert!(!player.repeat_snapshot().enabled);
        assert_eq!(
            (player.repeat_snapshot().start, player.repeat_snapshot().end),
            (0, 0)
        );
    }
    let mut player = tests::fixture();
    player.set_repeat(true).unwrap();
    assert!(player.queue_start(100, 0).is_err());
    assert!(player.manual().is_err());
    player.rehearse = true;
    let now = Instant::now();
    player.command(0, now);
    assert_eq!(player.read().0, Phase::CountIn);
    assert!(player.set_repeat(false).is_err());
    assert_eq!(player.repeat_snapshot().run_id, 0);
    assert!(!player.repeat_snapshot().armed);
    player.tick(now + Duration::from_secs(4));
    let job = player.mailbox.take().unwrap();
    assert!(job.run.repeat && player.repeat_snapshot().armed);
    player.tick(now + Duration::from_secs(100));
    assert!(player.mailbox.take().is_none());
    player.action(2);
    player.action(0);
    player.pause_for_focus();
    assert_eq!(player.read().0, Phase::CountPaused);
    player.action(2);
    player.tick(now + Duration::from_secs(1000));
    assert!(player.mailbox.take().is_none());
    assert!(!player.repeat_snapshot().armed);
    let mut empty = tests::fixture();
    empty.duration = 0;
    assert!(empty.set_repeat(true).is_err());
    assert!(!empty.repeat_snapshot().enabled);
}

#[test]
fn three_drained_passes_reuse_the_exact_cue_or_range_pcm_and_generation() {
    let (song, bank) = music();
    let duration = Preview::prepare(&song, &bank).unwrap().status().duration;
    for range in [None, Some(127..1503)] {
        let cue = if range.is_some() { 0 } else { 509 };
        let bounds = range.clone().unwrap_or(cue..duration);
        let (mut player, job) = begin(duration, range, cue, true);
        let device = Device::new(&player, &job, Some(Trigger::Drain(3, Command::Pause)));
        let pcm = expected(&song, &bank, &job);
        assert!(pcm.iter().any(|&sample| sample != 0));
        let level = player.volume.clone();
        let gate = player.gate.clone();
        let mut waits = 0;
        drive_wait(
            plan(&song, &bank, &job),
            job.sound.anchor,
            device.clone(),
            &job.run,
            &gate,
            &level,
            |paused| {
                waits += 1;
                assert!(waits < 150);
                assert_ne!(player.read().0, Phase::Finished);
                if paused {
                    assert_eq!(player.repeat_snapshot().completed, 3);
                    assert_eq!(device.pipe.borrow().starts, 3);
                    assert_eq!(player.read(), (Phase::Paused, cue));
                    player.action(2);
                } else {
                    device.consume();
                }
            },
        )
        .unwrap();
        let status = player.repeat_snapshot();
        assert_eq!((status.run_id, status.completed), (job.run.id, 3));
        assert_eq!((status.start, status.end), (bounds.start, bounds.end));
        assert!(status.enabled && !status.armed);
        assert_eq!(device.pipe.borrow().played, pcm.repeat(3));
        assert_eq!(device.pipe.borrow().starts, 3);
        assert!(!job.run.complete_pass());
    }
}

#[test]
fn disabled_repeat_finishes_once_with_one_completed_pass() {
    let (song, bank) = music();
    let (player, job) = begin(30_000, Some(100..1700), 0, false);
    let device = Device::new(&player, &job, None);
    let mut waits = 0;
    drive_wait(
        plan(&song, &bank, &job),
        0,
        device.clone(),
        &job.run,
        &player.gate,
        &player.volume,
        |paused| {
            assert!(!paused);
            waits += 1;
            assert!(waits < 10);
            device.consume();
        },
    )
    .unwrap();
    assert_eq!(player.read(), (Phase::Finished, 1600));
    assert_eq!(player.repeat_snapshot().completed, 1);
    assert!(!player.repeat_snapshot().armed);
    assert_eq!(device.pipe.borrow().starts, 1);
}

#[test]
fn cancellation_or_failed_reset_at_drain_never_completes_or_restarts() {
    let (song, bank) = music();
    for command in [Command::Stop, Command::Fail] {
        let (player, job) = begin(30_000, Some(100..1700), 0, true);
        let device = Device::new(&player, &job, Some(Trigger::Drain(1, command)));
        let mut waits = 0;
        let result = drive_wait(
            plan(&song, &bank, &job),
            0,
            device.clone(),
            &job.run,
            &player.gate,
            &player.volume,
            |paused| {
                assert!(!paused);
                waits += 1;
                assert!(waits < 10);
                device.consume();
            },
        );
        assert_eq!(result.is_err(), matches!(command, Command::Fail));
        assert_eq!(player.repeat_snapshot().completed, 0);
        assert_eq!(device.pipe.borrow().starts, 1);
        assert_eq!(device.pipe.borrow().played.len(), 1600);
    }
}

#[test]
fn pause_during_drain_or_next_priming_waits_for_explicit_resume_without_duplicate_pcm() {
    let (song, bank) = music();
    let duration = Preview::prepare(&song, &bank).unwrap().status().duration;
    for trigger in [
        Trigger::Drain(1, Command::Pause),
        Trigger::Prime(1, Command::Pause),
    ] {
        let (mut player, job) = begin(duration, None, 509, true);
        let device = Device::new(&player, &job, Some(trigger));
        let pcm = expected(&song, &bank, &job);
        let gate = player.gate.clone();
        let level = player.volume.clone();
        let mut pauses = 0;
        let mut waits = 0;
        drive_wait(
            plan(&song, &bank, &job),
            job.sound.anchor,
            device.clone(),
            &job.run,
            &gate,
            &level,
            |paused| {
                waits += 1;
                assert!(waits < 100);
                if paused {
                    pauses += 1;
                    let snapshot = player.repeat_snapshot();
                    assert_eq!(snapshot.completed, pauses);
                    assert!(snapshot.armed);
                    assert_eq!(player.read(), (Phase::Paused, 509));
                    let pipe = device.pipe.borrow();
                    assert_eq!(pipe.starts as u64, pauses);
                    assert_eq!(pipe.played.len(), pcm.len() * pauses as usize);
                    assert!(!pipe.running && pipe.queue.is_empty());
                    drop(pipe);
                    if pauses == 1 {
                        player.pause_for_focus();
                        player.pause_for_focus();
                        assert_eq!(job.run.toggles.load(Acquire), 1);
                        device.pipe.borrow_mut().trigger = Some(Trigger::Drain(2, Command::Pause));
                        player.action(1);
                    } else {
                        player.action(2);
                    }
                } else {
                    device.consume();
                }
            },
        )
        .unwrap();
        assert_eq!(pauses, 2);
        assert_eq!(player.repeat_snapshot().completed, 2);
        assert!(!player.repeat_snapshot().armed);
        assert_eq!(device.pipe.borrow().played, pcm.repeat(2));
        assert_eq!(device.pipe.borrow().starts, 2);
    }
}

#[test]
fn pause_arriving_after_endpoint_start_keeps_the_already_played_prefix() {
    let (song, bank) = music();
    let (mut player, job) = begin(30_000, Some(100..1700), 0, true);
    let device = Device::new(&player, &job, Some(Trigger::Started(2, Command::Pause)));
    let pcm = expected(&song, &bank, &job);
    let gate = player.gate.clone();
    let level = player.volume.clone();
    let mut pauses = 0;
    let mut waits = 0;
    drive_wait(
        plan(&song, &bank, &job),
        0,
        device.clone(),
        &job.run,
        &gate,
        &level,
        |paused| {
            waits += 1;
            assert!(waits < 20);
            if paused {
                pauses += 1;
                if pauses == 1 {
                    assert_eq!(player.read(), (Phase::Paused, 17));
                    assert_eq!(player.repeat_snapshot().completed, 1);
                    let pipe = device.pipe.borrow();
                    assert_eq!(pipe.starts, 2);
                    assert_eq!(pipe.played.len(), pcm.len() + 17);
                    assert!(!pipe.running && !pipe.queue.is_empty());
                    drop(pipe);
                    device.pipe.borrow_mut().trigger = Some(Trigger::Drain(2, Command::Pause));
                    player.action(1);
                } else {
                    assert_eq!(player.repeat_snapshot().completed, 2);
                    player.action(2);
                }
            } else {
                device.consume();
            }
        },
    )
    .unwrap();
    assert_eq!(pauses, 2);
    assert_eq!(device.pipe.borrow().starts, 3);
    assert_eq!(device.pipe.borrow().played, pcm.repeat(2));
    assert_eq!(player.repeat_snapshot().completed, 2);
    assert!(!player.repeat_snapshot().armed);
}

#[test]
fn stop_during_repeat_priming_flushes_without_an_extra_device_start() {
    let (song, bank) = music();
    let (player, job) = begin(30_000, Some(100..1700), 0, true);
    let device = Device::new(&player, &job, Some(Trigger::Prime(1, Command::Stop)));
    let mut waits = 0;
    drive_wait(
        plan(&song, &bank, &job),
        0,
        device.clone(),
        &job.run,
        &player.gate,
        &player.volume,
        |paused| {
            assert!(!paused);
            waits += 1;
            assert!(waits < 10);
            device.consume();
        },
    )
    .unwrap();
    assert_eq!(player.repeat_snapshot().completed, 1);
    assert!(!player.repeat_snapshot().armed);
    assert_eq!(device.pipe.borrow().starts, 1);
    assert_eq!(device.pipe.borrow().played.len(), 1600);
    assert!(device.pipe.borrow().queue.is_empty());
}

#[test]
fn cancelled_or_focus_paused_late_open_cannot_start_audio() {
    let (song, bank) = music();
    for pause_first in [false, true] {
        let (mut player, job) = begin(30_000, Some(100..1700), 0, true);
        let device = Device::new(&player, &job, None);
        if pause_first {
            player.pause_for_focus();
        } else {
            player.action(2);
        }
        let gate = player.gate.clone();
        let level = player.volume.clone();
        let mut waits = 0;
        drive_wait(
            plan(&song, &bank, &job),
            0,
            device.clone(),
            &job.run,
            &gate,
            &level,
            |paused| {
                assert!(paused && pause_first);
                waits += 1;
                assert_eq!(waits, 1);
                assert_eq!(player.read().0, Phase::Paused);
                player.action(2);
            },
        )
        .unwrap();
        assert_eq!(waits, usize::from(pause_first));
        assert_eq!(player.repeat_snapshot().completed, 0);
        assert!(!player.repeat_snapshot().armed);
        assert_eq!(device.pipe.borrow().starts, 0);
        assert!(device.pipe.borrow().played.is_empty());
        assert!(device.pipe.borrow().queue.is_empty());
    }
}
