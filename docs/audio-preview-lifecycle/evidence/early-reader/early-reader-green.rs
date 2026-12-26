use pianino_neon::acapella::audio::VocalRead;
use pianino_output::OperationError;
use std::{sync::{Arc,atomic::{AtomicBool,Ordering}},panic::{catch_unwind,AssertUnwindSafe},thread::{self,JoinHandle},time::Duration};
fn guarded(operation: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    catch_unwind(AssertUnwindSafe(operation))
        .unwrap_or_else(|_| Err("Авария рабочего потока аудио P09.".into()))
}
fn close_prepared_reader(mut reader: impl VocalRead) -> Result<(), String> {
    // No endpoint is open yet. Observe the owned producer's final result
    // before its Drop can discard a fault returned while Stop was arriving.
    guarded(|| {
        reader.cancel_pending();
        reader.finish_pending()
    })
}
    struct PreparedWorkerReader {
        release: Option<std::sync::mpsc::Sender<()>>,
        worker: Option<JoinHandle<Result<(), String>>>,
        first_fault: Option<Arc<AtomicBool>>,
    }

    impl PreparedWorkerReader {
        fn spawn(fault: bool, exited: Arc<AtomicBool>) -> Self {
            let (release, wait) = std::sync::mpsc::channel();
            let worker = thread::spawn(move || {
                wait.recv_timeout(Duration::from_secs(3)).unwrap();
                exited.store(true, Ordering::Release);
                if fault {
                    Err("late prepared decoder fault".into())
                } else {
                    Ok(())
                }
            });
            Self {
                release: Some(release),
                worker: Some(worker),
                first_fault: None,
            }
        }
    }

    impl VocalRead for PreparedWorkerReader {
        fn frames(&self) -> u64 {
            8
        }
        fn read_at(&mut self, _: u64, dst: &mut [i16], _: &AtomicBool) -> Result<usize, String> {
            if let Some(stop) = &self.first_fault {
                stop.store(true, Ordering::Release);
                return Err("first preparation read fault".into());
            }
            dst.fill(17);
            Ok(dst.len())
        }
        fn cancel_pending(&mut self) {
            if let Some(release) = self.release.take() {
                release.send(()).unwrap();
            }
        }
        fn finish_pending(&mut self) -> Result<(), String> {
            assert!(self.release.is_none());
            self.worker
                .take()
                .map_or(Ok(()), |worker| worker.join().unwrap())
        }
    }

    impl Drop for PreparedWorkerReader {
        fn drop(&mut self) {
            self.cancel_pending();
            let _ = self.finish_pending();
        }
    }

    #[test]
    fn prepared_stop_joins_the_owned_reader_and_keeps_its_late_failure() {
        use pianino_neon::acapella::audio::analysis::PreparedVocal;
        for fault in [false, true] {
            let exited = Arc::new(AtomicBool::new(false));
            let stop = AtomicBool::new(false);
            let reader = PreparedVocal::prepare_typed(
                PreparedWorkerReader::spawn(fault, exited.clone()),
                false,
                &stop,
            )
            .unwrap();
            assert!(!exited.load(Ordering::Acquire));
            stop.store(true, Ordering::Release);
            let result = close_prepared_reader(reader);
            assert!(exited.load(Ordering::Acquire));
            assert_eq!(
                result,
                if fault {
                    Err("late prepared decoder fault".into())
                } else {
                    Ok(())
                }
            );
        }
    }

    #[test]
    fn preparation_fault_is_not_replaced_by_a_later_cancelled_reader_drop() {
        use pianino_neon::acapella::audio::analysis::PreparedVocal;
        let stop = Arc::new(AtomicBool::new(false));
        let exited = Arc::new(AtomicBool::new(false));
        let mut source = PreparedWorkerReader::spawn(true, exited.clone());
        source.first_fault = Some(stop.clone());
        let result = PreparedVocal::prepare_typed(source, false, &stop);
        assert_eq!(
            result.err(),
            Some(OperationError::Fault("first preparation read fault".into()))
        );
        assert!(stop.load(Ordering::Acquire));
        assert!(exited.load(Ordering::Acquire));
    }

