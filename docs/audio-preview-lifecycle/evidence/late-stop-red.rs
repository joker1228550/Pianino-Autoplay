use std::{sync::atomic::{AtomicBool,Ordering},panic::{catch_unwind,AssertUnwindSafe},thread,time::Duration};
struct Control { stop: AtomicBool, cleanup_confirmed: AtomicBool }
struct Output;
impl Output { fn stop(&mut self)->Result<(),String> { Ok(()) } }
fn guarded(operation: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    catch_unwind(AssertUnwindSafe(operation))
        .unwrap_or_else(|_| Err("Авария рабочего потока аудио P09.".into()))
}

fn confirm_cleanup(
    confirmed: &AtomicBool,
    mut reset: impl FnMut() -> Result<(), String>,
    mut retry: impl FnMut(),
) -> Result<(), String> {
    let mut last = None;
    for i in 0..4 {
        if i != 0 {
            retry();
        }
        match guarded(&mut reset) {
            Ok(()) => {
                confirmed.store(true, Ordering::Release);
                return Ok(());
            }
            Err(error) => last = Some(error),
        }
    }
    Err(last.expect("at least one reset attempt"))
}


fn observed_tail(c: &Control, result:Result<(),String>)->Result<(),String> {
let mut output=Output;
    // Never hide a failed reset as a normal cancellation.
    let cancelled = c.stop.load(Ordering::Acquire);
    confirm_cleanup(
        &c.cleanup_confirmed,
        || output.stop(),
        || thread::sleep(Duration::from_millis(250)),
    )?;
    if cancelled { Ok(()) } else { result }
}
#[test]
fn stop_after_returned_decoder_fault_does_not_hide_the_fault() {
    let control=Control{stop:AtomicBool::new(true),cleanup_confirmed:AtomicBool::new(false)};
    let result=observed_tail(&control,Err("decoder failed before Stop".into()));
    assert!(control.cleanup_confirmed.load(Ordering::Acquire));
    assert_eq!(result,Err("decoder failed before Stop".into()));
}
