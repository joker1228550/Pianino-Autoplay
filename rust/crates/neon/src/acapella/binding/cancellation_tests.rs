use super::*;

#[test]
fn typed_producer_hash_checkpoints_do_not_return_partial_identity() {
    struct CancelRead<'a>(&'a AtomicBool);
    impl Read for CancelRead<'_> {
        fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
            dst[..3].copy_from_slice(b"abc");
            self.0.store(true, Ordering::Release);
            Ok(3)
        }
    }
    let stop = AtomicBool::new(false);
    assert_eq!(
        source_digest(CancelRead(&stop), &stop),
        Err(OperationError::Cancelled)
    );
    assert_eq!(
        source_digest(&b"abc"[..], &stop),
        Err(OperationError::Cancelled)
    );
    stop.store(false, Ordering::Release);
    assert_eq!(source_digest(&b"abc"[..], &stop).unwrap(), sha256(b"abc"));
}

#[test]
fn typed_producer_hash_read_fault_survives_later_stop() {
    struct FailedRead<'a>(&'a AtomicBool);
    impl Read for FailedRead<'_> {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            self.0.store(true, Ordering::Release);
            Err(io::Error::other("actual source read failure"))
        }
    }
    let stop = AtomicBool::new(false);
    assert_eq!(
        source_digest(FailedRead(&stop), &stop),
        Err(OperationError::Fault(
            "Не удалось прочитать вокальный файл.".into()
        )),
    );
    assert!(stop.load(Ordering::Acquire));
}

#[test]
fn typed_producer_input_interrupted_is_retried_not_classified_as_cancel() {
    struct InterruptedOnce(bool);
    impl Read for InterruptedOnce {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            if std::mem::replace(&mut self.0, false) {
                Err(io::Error::from(io::ErrorKind::Interrupted))
            } else {
                Ok(0)
            }
        }
    }
    assert_eq!(
        source_digest(InterruptedOnce(true), &AtomicBool::new(false)).unwrap(),
        sha256(b""),
    );
}
