//! Native owner/worker tests use a recording Sink. No physical endpoint or
//! synthetic human response is presented as calibration acceptance.
use super::*;
use crate::runtime::{Route, select_route, selected_route};
use pianino_output::latency::BufferProfile;
use std::sync::Mutex;

#[derive(Default)]
struct Trace {
    reset: usize,
    starts: usize,
    pcm: Vec<i16>,
}
struct Recording(Arc<Mutex<Trace>>);
impl Sink for Recording {
    fn channels(&self) -> usize {
        2
    }
    fn capacity(&self) -> usize {
        333
    }
    fn padding(&self) -> Result<usize, String> {
        Ok(0)
    }
    fn submit(&mut self, pcm: &[i16]) -> Result<(), String> {
        assert!(pcm.len().is_multiple_of(2));
        assert!(pcm.len() / 2 <= self.capacity());
        self.0.lock().unwrap().pcm.extend_from_slice(pcm);
        Ok(())
    }
    fn start(&mut self) -> Result<(), String> {
        self.0.lock().unwrap().starts += 1;
        Ok(())
    }
    fn pause(&mut self) -> Result<(), String> {
        panic!("calibration never pauses an output")
    }
    fn reset(&mut self) -> Result<(), String> {
        self.0.lock().unwrap().reset += 1;
        Ok(())
    }
}

#[test]
fn owner_selection_is_captured_before_worker_and_stale_result_is_refused() {
    for (endpoint, profile) in [None, Some("selected-headphones".to_owned())]
        .into_iter()
        .flat_map(|endpoint| {
            [BufferProfile::Stable, BufferProfile::LowLatency]
                .map(|profile| (endpoint.clone(), profile))
        })
    {
        let selected = Route { endpoint, profile };
        select_route(selected.clone());
        let captured_selection = selected.clone();
        let (allow, wait) = mpsc::channel();
        let trace = Arc::new(Mutex::new(Trace::default()));
        let recording = trace.clone();
        let owner = std::thread::current().id();
        let worker = Worker::with_output(true, 65, move |captured| {
            wait.recv_timeout(Duration::from_secs(2)).unwrap();
            assert_ne!(std::thread::current().id(), owner);
            assert_eq!(selected_route(), Route::default());
            assert_eq!(captured, captured_selection);
            Ok((Recording(recording), ("actual stereo stream".into(), 333)))
        })
        .unwrap();
        assert!(worker.is_current());
        // A profile-only change must invalidate a delayed result even when
        // endpoint and accepted capacity would otherwise remain identical.
        select_route(Route {
            profile: if profile == BufferProfile::Stable {
                BufferProfile::LowLatency
            } else {
                BufferProfile::Stable
            },
            ..selected
        });
        allow.send(()).unwrap();
        let Reply::Output(key) = worker.result.recv_timeout(Duration::from_secs(2)).unwrap() else {
            panic!("worker must publish actual stream identity first")
        };
        assert_eq!(key, ("actual stereo stream".into(), 333));
        assert!(!worker.is_current());
        let observed = trace.lock().unwrap();
        assert_eq!((observed.reset, observed.starts), (0, 0));
        assert!(observed.pcm.is_empty());
        drop(observed);
        drop(worker);
        select_route(Route::default());
    }
}

#[test]
fn route_probes_emit_no_pcm_and_cues_publish_only_after_stereo_start() {
    for pulses in [false, true] {
        select_route(Route {
            endpoint: Some("selected-speakers".into()),
            profile: BufferProfile::LowLatency,
        });
        let trace = Arc::new(Mutex::new(Trace::default()));
        let recording = trace.clone();
        let worker = Worker::with_output(pulses, 65, move |captured| {
            assert_eq!(captured.endpoint.as_deref(), Some("selected-speakers"));
            assert_eq!(captured.profile, BufferProfile::LowLatency);
            Ok((
                Recording(recording),
                ("same negotiated profile".into(), 333),
            ))
        })
        .unwrap();
        let Reply::Output(key) = worker.result.recv_timeout(Duration::from_secs(2)).unwrap() else {
            panic!("missing actual negotiated profile")
        };
        assert_eq!(key, ("same negotiated profile".into(), 333));
        if pulses {
            worker.request.send(()).unwrap();
            assert!(matches!(
                worker.result.recv_timeout(Duration::from_secs(2)).unwrap(),
                Reply::Sound(_)
            ));
        } else {
            assert!(matches!(
                worker.result.recv_timeout(Duration::from_secs(2)),
                Err(mpsc::RecvTimeoutError::Disconnected)
            ));
        }
        let observed = trace.lock().unwrap();
        assert_eq!(observed.reset, usize::from(pulses));
        assert_eq!(observed.starts, usize::from(pulses));
        assert_eq!(observed.pcm.len(), if pulses { 666 } else { 0 });
        assert!(observed.pcm.chunks_exact(2).all(|pair| pair[0] == pair[1]));
        drop(observed);
        drop(worker);
        select_route(Route::default());
    }
}

#[test]
fn failed_explicit_open_surfaces_error_without_a_profile_or_cue() {
    select_route(Route {
        endpoint: Some("disconnected".into()),
        profile: BufferProfile::LowLatency,
    });
    let worker = Worker::with_output::<Recording>(true, 65, |captured| {
        assert_eq!(captured.endpoint.as_deref(), Some("disconnected"));
        assert_eq!(captured.profile, BufferProfile::LowLatency);
        Err("selected endpoint unavailable".into())
    })
    .unwrap();
    let Reply::Error(error) = worker.result.recv_timeout(Duration::from_secs(2)).unwrap() else {
        panic!("a failed selected endpoint must not publish a usable output")
    };
    assert_eq!(error, "selected endpoint unavailable");
    assert!(matches!(
        worker.result.recv_timeout(Duration::from_secs(2)),
        Err(mpsc::RecvTimeoutError::Disconnected)
    ));
    select_route(Route::default());
}
