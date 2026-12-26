fn terminal<B: InputBackend, A: VocalPort, C: Clock>(
    mut performance: Performance<B, A, C>,
    control: &Control,
    reason: &Cell<EndReason>,
    mut snapshot: Snapshot,
    target: &TargetFixture,
    session: u64,
    result: Result<(), OperationError>,
) -> Result<(), String> {
    let result = control.operation_result(reason, result).map(|_| ());
    let mut result = control.reported_result(reason, result);
    control.stop();
    snapshot.seeking = false;
    snapshot.continuous_cue = None;
    snapshot.error = result.as_ref().err().cloned();
    // Retry failed release/reset while retaining the session owner. The
    // UI may not launch another session or close normally until cleanup.
    while !performance.cleanup_confirmed() {
        if let Err(error) = guarded(|| performance.stop(session)) {
            if result.is_ok() {
                result = Err(error.clone());
            }
            snapshot.phase = Phase::Running(Stage::CleanupFailed);
            snapshot.voice_held = performance.voice_held();
            snapshot.audio = performance.audio_status().state;
            snapshot.audio_faults = performance.audio_faults();
            snapshot.signal_peak = 0;
            snapshot.waiting = false;
            snapshot.chord_keys = None;
            snapshot.start_timing = performance.start_timing();
            snapshot.error = Some(error);
            snapshot.cleanup_confirmed = false;
            snapshot.cleanup_failures = snapshot.cleanup_failures.saturating_add(1);
            if target.cleanup_unavailable() {
                // A terminated helper cannot retry its accepted ledger.
                // Do not invent successful Up or trap the UI forever;
                // terminate unconfirmed and let it block further sessions.
                snapshot.phase = Phase::Closed;
                result = control.reported_result(reason, result);
                if result.is_ok() {
                    reason.set(EndReason::InputOwnerLost);
                    result = Err(INPUT_OWNER_LOST.into());
                }
                snapshot.error = result.as_ref().err().cloned();
                control.publish(snapshot);
                return result;
            }
            control.publish(snapshot.clone());
            thread::sleep(RETRY);
        } else if !performance.cleanup_confirmed() {
            snapshot.cleanup_failures = snapshot.cleanup_failures.saturating_add(1);
            snapshot.error = Some("Очистка не подтверждена.".into());
            control.publish(snapshot.clone());
            thread::sleep(RETRY);
        }
    }
    // Every parent-owned key and both audio routes are already clean.
    // The producer may have returned a fault while Stop was being handled;
    // join it and observe that exact result before publishing the outcome.
    let finished = guarded(|| performance.finish_source(session));
    result = finish_source_result(result, finished, reason);
    snapshot.phase = Phase::Closed;
    result = control.reported_result(reason, result);
    control.parent_clean.store(true, Ordering::Release);
    snapshot.frame = performance.frame();
    snapshot.voice_held = false;
    snapshot.waiting = false;
    snapshot.chord = performance.manual_progress();
    snapshot.chord_keys = None;
    snapshot.audio = performance.audio_status().state;
    snapshot.audio_faults = performance.audio_faults();
    snapshot.signal_peak = 0;
    snapshot.midi_done = performance.midi_done();
    snapshot.timing = performance.timing_stats();
    snapshot.start_timing = performance.start_timing();
    snapshot.cleanup_confirmed = true;
    snapshot.error = result.as_ref().err().cloned();
    control.publish(snapshot);
    result
}
