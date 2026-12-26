fn guarded<T>(operation: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    // Do not export arbitrary panic payloads. The caller retains the
    // actual resource owner and takes the ordinary confirmed Stop path.
    catch_unwind(AssertUnwindSafe(operation))
        .unwrap_or_else(|_| Err("Авария рабочего потока P09.".into()))
}

fn finish_source_result(
    result: Result<(), String>,
    finished: Result<(), String>,
    reason: &Cell<EndReason>,
) -> Result<(), String> {
    let result = result.and(finished);
    if result.is_err()
        && matches!(
            reason.get(),
            EndReason::Completed | EndReason::Cancelled | EndReason::StopKey
        )
    {
        reason.set(EndReason::TransportFailure);
    }
    result
}
