use std::{sync::atomic::{AtomicBool,Ordering},panic::{catch_unwind,AssertUnwindSafe}};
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


#[test]
fn first_reset_fault_survives_a_successful_retry() {
    let flag=AtomicBool::new(false);
    let mut n=0;
    let result=confirm_cleanup(&flag, || { n+=1; if n==1 { Err("first reset failed".into()) } else { Ok(()) } }, || {});
    assert!(flag.load(Ordering::Acquire));
    assert_eq!(n,2);
    assert_eq!(result,Err("first reset failed".into()));
}
#[test]
fn first_reset_fault_survives_other_failures() {
    let flag=AtomicBool::new(false);
    let mut n=0;
    let result=confirm_cleanup(&flag, || { n+=1; Err(format!("failure {n}")) }, || {});
    assert!(!flag.load(Ordering::Acquire));
    assert_eq!(n,4);
    assert_eq!(result,Err("failure 1".into()));
}
