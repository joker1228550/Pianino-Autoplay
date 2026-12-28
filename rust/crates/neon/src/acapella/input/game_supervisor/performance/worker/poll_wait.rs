//! One owned timer for the child's existing two-millisecond polling wait.
//! The timer is a wake request only; it never supplies a musical timestamp.
use crate::acapella::input::supervisor::os::{self, Handle};
use std::{
    ffi::c_void,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
};

pub(super) const INTERVAL_MS: u32 = 2;
const TIMER_WAKE: u32 = 4;
type Raw = *mut c_void;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateWaitableTimerExW(
        attributes: *const c_void,
        name: *const u16,
        flags: u32,
        access: u32,
    ) -> Raw;
    fn SetWaitableTimerEx(
        timer: Raw,
        due: *const i64,
        period: i32,
        completion: *const c_void,
        argument: *const c_void,
        reason: *const c_void,
        tolerable_delay: u32,
    ) -> i32;
    fn WaitForMultipleObjects(count: u32, handles: *const Raw, all: i32, timeout: u32) -> u32;
}

pub(super) struct PollWait {
    timer: Option<OwnedHandle>,
}

impl PollWait {
    pub(super) fn new() -> Result<Self, String> {
        // Unnamed, non-inheritable synchronization timer. HIGH_RESOLUTION
        // avoids relying on the system tick for this short owner wait:
        // https://learn.microsoft.com/windows/win32/api/synchapi/nf-synchapi-createwaitabletimerexw
        // SAFETY: no security/name pointers; only MODIFY_STATE/SYNCHRONIZE.
        let raw =
            unsafe { CreateWaitableTimerExW(std::ptr::null(), std::ptr::null(), 0x2, 0x0010_0002) };
        if raw.is_null() {
            return Self::creation_error(
                std::io::Error::last_os_error().raw_os_error().unwrap_or(0),
            );
        }
        Ok(Self {
            // SAFETY: successful creation transfers one owned handle here.
            timer: Some(unsafe { OwnedHandle::from_raw_handle(raw) }),
        })
    }

    fn creation_error(code: i32) -> Result<Self, String> {
        if code == 87 {
            // ERROR_INVALID_PARAMETER: older Windows 10 does not support
            // this flag. Keep the previous finite wait and exact deadlines.
            return Ok(Self { timer: None });
        }
        Err(format!(
            "Не удалось подготовить таймер Game Assist (ошибка Windows {code}). Подготовка остановлена до запуска игрового ввода."
        ))
    }

    pub(super) fn mode(&self) -> &'static str {
        if self.timer.is_some() {
            "high_resolution"
        } else {
            "legacy_timeout"
        }
    }

    pub(super) fn wait(&mut self, controls: [&Handle; 4]) -> Result<u32, ()> {
        let Some(timer) = &self.timer else {
            return match os::wait(&controls, INTERVAL_MS) {
                os::TIMEOUT => Ok(TIMER_WAKE),
                result @ 0..=3 => Ok(result),
                _ => Err(()),
            };
        };
        // Negative relative time in 100ns units, one-shot, no APC, wake from
        // suspend, or deliberate timer coalescing. Rearm only our own timer.
        let due = -i64::from(INTERVAL_MS) * 10_000;
        // SAFETY: timer remains owned across setup and the entire wait. The
        // due pointer is valid for the synchronous call; there is no callback.
        if unsafe {
            SetWaitableTimerEx(
                timer.as_raw_handle(),
                &due,
                0,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                0,
            )
        } == 0
        {
            return Err(());
        }
        let handles = [
            controls[0].raw() as Raw,
            controls[1].raw() as Raw,
            controls[2].raw() as Raw,
            controls[3].raw() as Raw,
            timer.as_raw_handle(),
        ];
        // SAFETY: references retain all four caller-owned process/events;
        // self retains the timer. Wait-any keeps parent and cancellation
        // ahead of the timer. Infinite wait follows successful timer arming.
        let result =
            unsafe { WaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), 0, u32::MAX) };
        // Reject WAIT_FAILED, WAIT_ABANDONED and every non-owned index.
        (result <= TIMER_WAKE).then_some(result).ok_or(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        process::{Command, Stdio},
        time::Instant,
    };

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> Raw;
        fn GetProcessHandleCount(process: Raw, count: *mut u32) -> i32;
        fn GetHandleInformation(handle: Raw, flags: *mut u32) -> i32;
    }

    fn handles() -> u32 {
        let mut count = 0;
        // SAFETY: current-process pseudo handle and a valid output pointer.
        assert_ne!(
            unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut count) },
            0
        );
        count
    }

    #[test]
    #[ignore = "selected only as the owned timer test's short-lived child"]
    fn native_timer_parent_exit_fixture() {}

    #[test]
    #[ignore = "requires an isolated Windows test process for exact handle counts"]
    fn native_poll_wait_keeps_control_priority_and_owned_handles() {
        // SAFETY: current-process pseudo handle is borrowed, never closed.
        let current = unsafe { GetCurrentProcess() } as usize;
        let parent = Handle::received(os::duplicate_parent(current).unwrap()).unwrap();
        let cancel = Handle::event(false).unwrap();
        let progress = Handle::event(false).unwrap();
        let signal = Handle::event(false).unwrap();
        let mut timer = PollWait::new().unwrap();
        assert_eq!(
            timer.mode(),
            "high_resolution",
            "this gate requires an actual high-resolution timer"
        );
        let mut flags = 0;
        // SAFETY: querying the currently owned timer only.
        assert_ne!(
            unsafe {
                GetHandleInformation(timer.timer.as_ref().unwrap().as_raw_handle(), &mut flags)
            },
            0
        );
        assert_eq!(flags & 1, 0, "timer must not be inherited");
        let started = Instant::now();
        assert_eq!(timer.wait([&parent, &cancel, &progress, &signal]), Ok(4));
        let tick_ns = started.elapsed().as_nanos();
        assert!(cancel.signal());
        let started = Instant::now();
        assert_eq!(timer.wait([&parent, &cancel, &progress, &signal]), Ok(1));
        let cancel_ns = started.elapsed().as_nanos();
        assert!(progress.signal());
        assert_eq!(timer.wait([&parent, &cancel, &progress, &signal]), Ok(2));
        assert!(signal.signal());
        assert_eq!(timer.wait([&parent, &cancel, &progress, &signal]), Ok(3));
        let before = handles();
        for _ in 0..128 {
            let owned = PollWait::new().unwrap();
            assert_eq!(owned.mode(), "high_resolution");
            drop(owned);
        }
        let after = handles();
        assert_eq!(before, after, "timer creation/drop leaked an owned handle");
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "acapella::input::game_supervisor::performance::worker::poll_wait::tests::native_timer_parent_exit_fixture",
                "--ignored",
                "--test-threads=1",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let exited = Handle::received(
            os::duplicate(child.as_raw_handle() as usize, current, 0x0010_0000).unwrap(),
        )
        .unwrap();
        assert!(child.wait().unwrap().success());
        assert!(cancel.signal());
        let started = Instant::now();
        assert_eq!(timer.wait([&exited, &cancel, &progress, &signal]), Ok(0));
        let parent_ns = started.elapsed().as_nanos();
        // Exercise the previous compatibility wait on this same host.
        // This does not claim execution on an older Windows installation.
        let mut legacy = PollWait::creation_error(87).unwrap();
        assert_eq!(legacy.mode(), "legacy_timeout");
        assert!(PollWait::creation_error(5).is_err());
        assert!(PollWait::creation_error(8).is_err());
        let legacy_cancel = Handle::event(false).unwrap();
        let legacy_progress = Handle::event(false).unwrap();
        let legacy_signal = Handle::event(false).unwrap();
        let started = Instant::now();
        assert_eq!(
            legacy.wait([&parent, &legacy_cancel, &legacy_progress, &legacy_signal]),
            Ok(4)
        );
        let legacy_timeout_ns = started.elapsed().as_nanos();
        assert!(legacy_cancel.signal());
        assert_eq!(
            legacy.wait([&parent, &legacy_cancel, &legacy_progress, &legacy_signal]),
            Ok(1)
        );
        assert!(legacy_progress.signal());
        assert_eq!(
            legacy.wait([&parent, &legacy_cancel, &legacy_progress, &legacy_signal]),
            Ok(2)
        );
        assert!(legacy_signal.signal());
        assert_eq!(
            legacy.wait([&parent, &legacy_cancel, &legacy_progress, &legacy_signal]),
            Ok(3)
        );
        assert!(legacy_cancel.signal());
        assert_eq!(
            legacy.wait([&exited, &legacy_cancel, &legacy_progress, &legacy_signal]),
            Ok(0)
        );
        // These are bounded responsiveness observations, not a guarantee
        // that an arbitrary Windows host can never deschedule this thread.
        assert!(
            tick_ns < 1_000_000_000
                && cancel_ns < 1_000_000_000
                && parent_ns < 1_000_000_000
                && legacy_timeout_ns < 1_000_000_000
        );
        println!(
            "GAME_ASSIST_POLL_WAIT high_resolution=true interval_ms={INTERVAL_MS} tick_ns={tick_ns} cancel_ns={cancel_ns} parent_ns={parent_ns} control_indices=1,2,3,0 handles_before={before} handles_after={after} create_drop=128 inherited=false legacy_timeout_ns={legacy_timeout_ns} legacy_control_indices=1,2,3,0 fallback_error=87 other_creation_errors_refused=true old_windows_acceptance=false"
        );
    }
}
