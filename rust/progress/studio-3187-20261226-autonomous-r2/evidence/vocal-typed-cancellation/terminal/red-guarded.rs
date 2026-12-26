fn guarded<T>(operation: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    // Do not export arbitrary panic payloads. The caller retains the
    // actual resource owner and takes the ordinary confirmed Stop path.
    catch_unwind(AssertUnwindSafe(operation))
        .unwrap_or_else(|_| Err("Авария рабочего потока P09.".into()))
}