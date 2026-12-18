use super::*;
use std::sync::atomic::AtomicU64;

const ITEM: &str = "https://onlinesequencer.net/318701";
const API: &str = "https://onlinesequencer.net/app/api/get_proto.php?v=2&id=318701&r=7";
const BYTES: &[u8] = include_bytes!("fixtures/online-sequencer-318701-r7.sequence");

fn body(reference: &str) -> Vec<u8> {
    format!("<html><head><title>Fixture Etude &amp; Echo - Online Sequencer</title></head><body><script>load('{reference}');</script></body></html>").into_bytes()
}
fn response(status: u16, bytes: &[u8]) -> MaterialResponse {
    MaterialResponse {
        status,
        retry: None,
        location: None,
        body: bytes.into(),
    }
}

#[test]
fn exact_same_id_reference_preserves_only_a_validated_revision() {
    let cancel = AtomicBool::new(false);
    for reference in [
        "get_proto.php?v=2&id=318701&r=7",
        "app/api/get_proto.php?v=2&id=318701&r=7",
        "/app/api/get_proto.php?v=2&amp;id=318701&amp;r=7",
        API,
        "//onlinesequencer.net/app/api/get_proto.php?v=2&id=318701&r=7",
    ] {
        let page = page::read(318701, &body(reference), &cancel).unwrap();
        assert_eq!(page.sequence_url, API);
        assert_eq!(page.title.as_deref(), Some("Fixture Etude & Echo"));
    }
    for reference in [
        "https://evil.example/app/api/get_proto.php?v=2&id=318701&r=7",
        "https://onlinesequencer.net.evil.example/app/api/get_proto.php?v=2&id=318701&r=7",
        "https://evil.example/?next=https://onlinesequencer.net/app/api/get_proto.php?v=2&id=318701&r=7",
        "http://onlinesequencer.net/app/api/get_proto.php?v=2&id=318701&r=7",
        "get_proto.php?v=2&id=318702&r=7",
        "get_proto.php?v=2&id=3187010&r=7",
        "get_proto.php?v=1&id=318701&r=7",
        "get_proto.php?v=2&id=318701&r=7&id=318702",
        "get_proto.php?v=2&id=318701&r=7=8",
        "get_proto.php?v=2&id=318701&r=7#anything",
        "get_proto.php?v=2&id=318701&r=7/../8",
        "get_proto.php?v=2&id=318701&r=-7",
        "get_proto.php?v=2&id=318701&r=7x",
        "get_proto.php?v=2&id=318701&r=%37",
    ] {
        assert!(
            matches!(
                page::read(318701, &body(reference), &cancel),
                Err(Failure::ChangedMarkup)
            ),
            "{reference}"
        );
    }
    let conflicting = format!(
        "{}<script>load('get_proto.php?v=2&id=318701&r=8');</script>",
        String::from_utf8(body(API)).unwrap()
    );
    assert!(matches!(
        page::read(318701, conflicting.as_bytes(), &cancel),
        Err(Failure::ChangedMarkup)
    ));
    let commented = format!("<html><title>Old page</title><!-- '{API}' --></html>");
    assert!(matches!(
        page::read(318701, commented.as_bytes(), &cancel),
        Err(Failure::ChangedMarkup)
    ));
}

#[test]
fn challenge_invalid_markup_and_binary_substitution_remain_typed() {
    let cancel = AtomicBool::new(false);
    for bytes in [
        b"<title>Just a moment...</title>".as_slice(),
        b"<main id='cf-chl-widget'>Check</main>",
    ] {
        assert!(matches!(
            page::read(318701, bytes, &cancel),
            Err(Failure::BrowserRequired)
        ));
        assert_eq!(page::sequence_body(bytes), Err(Failure::BrowserRequired));
    }
    for bytes in [
        b"".as_slice(),
        b"{}",
        b"\xff",
        b"<title>Only a page</title>",
        b"<p>\0</p>",
    ] {
        assert!(matches!(
            page::read(318701, bytes, &cancel),
            Err(Failure::ChangedMarkup)
        ));
    }
    assert_eq!(
        page::sequence_body(b"<html>Login</html>"),
        Err(Failure::ChangedMarkup)
    );
    assert_eq!(page::sequence_body(b""), Err(Failure::ChangedMarkup));
    assert_eq!(page::sequence_body(BYTES), Ok(()));
    let too_many_nodes = format!("<html>{}</html>", "<br>".repeat(32_769));
    assert!(matches!(
        page::read(318701, too_many_nodes.as_bytes(), &cancel),
        Err(Failure::TooLarge)
    ));
    cancel.store(true, Ordering::Release);
    assert!(matches!(
        page::read(318701, &body(API), &cancel),
        Err(Failure::Cancelled)
    ));
}

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "pianino-material-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn private_fixtures_keep_source_bytes_and_never_fall_back_to_live() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/catalog_material/fixtures");
    let cancel = AtomicBool::new(false);
    let first = acquire(
        &Source::Fixture(root.clone()),
        ITEM,
        &cancel,
        Duration::ZERO,
    )
    .unwrap();
    assert_eq!(first.url, ITEM);
    assert_eq!(&*first.bytes, BYTES);
    assert_eq!(first.bytes.len(), 46);
    assert_eq!(first.title.as_deref(), Some("Fixture Etude & Echo"));
    let second = acquire(
        &Source::Fixture(root),
        "https://onlinesequencer.net/318702",
        &cancel,
        Duration::ZERO,
    )
    .unwrap();
    assert_ne!(first.url, second.url);
    assert_eq!(&*first.bytes, BYTES);
    assert!(matches!(Source::choose(true, None), Err(Failure::Offline)));
    assert!(matches!(
        Source::choose(true, Some("relative".into())),
        Err(Failure::InvalidRequest)
    ));
    let temp = Temp::new();
    assert_eq!(
        acquire(
            &Source::Fixture(temp.0.clone()),
            ITEM,
            &cancel,
            Duration::ZERO
        ),
        Err(Failure::Offline)
    );
    std::fs::write(temp.0.join("online-sequencer-318701.html"), body(API)).unwrap();
    assert_eq!(
        acquire(
            &Source::Fixture(temp.0.clone()),
            ITEM,
            &cancel,
            Duration::ZERO
        ),
        Err(Failure::Offline)
    );
    std::fs::write(
        temp.0.join("online-sequencer-318701-r7.sequence"),
        b"<html>Not a sequence</html>",
    )
    .unwrap();
    assert_eq!(
        acquire(
            &Source::Fixture(temp.0.clone()),
            ITEM,
            &cancel,
            Duration::ZERO
        ),
        Err(Failure::ChangedMarkup)
    );
    // Verify the byte boundary with a tiny limit, without a full-size allocation.
    let path = temp.0.join("small.bin");
    std::fs::write(&path, b"12345").unwrap();
    assert_eq!(
        read_fixture(&path, 4, Instant::now() + TOTAL_TIMEOUT, &cancel),
        Err(Failure::TooLarge)
    );
    assert_eq!(
        read_fixture(&path, 5, Instant::now() + TOTAL_TIMEOUT, &cancel).unwrap(),
        b"12345"
    );
}

#[test]
fn cancellation_deadline_and_active_owner_stop_before_the_next_transfer() {
    let cancel = AtomicBool::new(true);
    assert_eq!(fetch(ITEM, &cancel, true), Err(Failure::Cancelled));
    let cooldown = Mutex::new(None);
    let transfer = transfer::Transfer {
        id: 318701,
        cancel: &cancel,
        deadline: Instant::now() + TOTAL_TIMEOUT,
        retry: true,
        cooldown: &cooldown,
    };
    assert_eq!(
        transfer.pause(Duration::from_secs(30)),
        Err(Failure::Cancelled)
    );
    let mut request = |_: &str, _, _| -> Result<MaterialResponse, Failure> {
        panic!("cancelled transfer touched its source")
    };
    assert_eq!(
        transfer.stage(ITEM, MaterialKind::Page, &mut request, &mut |_| Ok(())),
        Err(Failure::Cancelled)
    );
    cancel.store(false, Ordering::Release);
    let expired = transfer::Transfer {
        deadline: Instant::now(),
        ..transfer
    };
    assert_eq!(expired.pause(Duration::ZERO), Err(Failure::Timeout));
    let active = AtomicBool::new(false);
    let guard = Active::acquire(&active).unwrap();
    assert!(matches!(Active::acquire(&active), Err(Failure::Busy)));
    drop(guard);
    assert!(Active::acquire(&active).is_ok());
    assert_eq!(
        fixture_delay(true, true, Some("400")),
        Ok(Duration::from_millis(400))
    );
    assert_eq!(fixture_delay(false, true, Some("400")), Ok(Duration::ZERO));
    assert_eq!(fixture_delay(true, false, Some("400")), Ok(Duration::ZERO));
    assert_eq!(
        fixture_delay(true, true, Some("5001")),
        Err(Failure::InvalidRequest)
    );
}

#[test]
fn retry_after_and_redirects_are_bounded_to_the_selected_material() {
    let cancel = AtomicBool::new(false);
    let cooldown = Mutex::new(None);
    let transfer = transfer::Transfer {
        id: 318701,
        cancel: &cancel,
        deadline: Instant::now() + TOTAL_TIMEOUT,
        retry: true,
        cooldown: &cooldown,
    };
    let mut calls = 0;
    let mut delays = vec![];
    let mut request = |_: &str, _, _| {
        calls += 1;
        let mut r = response(if calls == 1 { 429 } else { 200 }, BYTES);
        r.retry = (calls == 1).then(|| Duration::from_secs(2));
        Ok(r)
    };
    assert_eq!(
        transfer
            .stage(API, MaterialKind::Sequence, &mut request, &mut |d| {
                delays.push(d);
                Ok(())
            })
            .unwrap(),
        BYTES
    );
    assert_eq!(calls, 2);
    assert_eq!(delays, [Duration::from_secs(2)]);
    assert!(matches!(transfer.admit(), Err(Failure::RateLimited { .. })));
    let mut calls = 0;
    let mut request = |_: &str, _, _| {
        calls += 1;
        let mut r = response(302, &[]);
        r.location = Some("/318701/".into());
        Ok(r)
    };
    assert_eq!(
        transfer.stage(ITEM, MaterialKind::Page, &mut request, &mut |_| panic!(
            "redirect retried"
        )),
        Err(Failure::Redirect)
    );
    assert_eq!(calls, 6);
    let mut calls = 0;
    let mut request = |_: &str, _, _| {
        calls += 1;
        let mut r = response(302, &[]);
        r.location = Some("/318702".into());
        Ok(r)
    };
    assert_eq!(
        transfer.stage(ITEM, MaterialKind::Page, &mut request, &mut |_| panic!(
            "foreign identity retried"
        )),
        Err(Failure::Redirect)
    );
    assert_eq!(calls, 1);
    let mut calls = 0;
    let mut delays = vec![];
    let mut request = |_: &str, _, _| {
        calls += 1;
        Err(Failure::Offline)
    };
    assert_eq!(
        transfer.stage(ITEM, MaterialKind::Page, &mut request, &mut |d| {
            delays.push(d);
            Ok(())
        }),
        Err(Failure::Offline)
    );
    assert_eq!(calls, 3);
    assert_eq!(delays, [Duration::from_millis(500), Duration::from_secs(1)]);
    let mut calls = 0;
    let mut request = |_: &str, _, _| {
        calls += 1;
        let mut reply = response(503, &[]);
        reply.retry = Some(Duration::from_secs(120));
        Ok(reply)
    };
    assert_eq!(
        transfer.stage(ITEM, MaterialKind::Page, &mut request, &mut |_| panic!(
            "long 503 cooldown retried"
        )),
        Err(Failure::Http(503))
    );
    assert_eq!(calls, 1);
    assert_eq!(
        transfer::retry_delay(&Failure::Http(503), None, 1),
        Some(Duration::from_millis(500))
    );
    for failure in [
        Failure::NotFound,
        Failure::Denied(403),
        Failure::BrowserRequired,
        Failure::ChangedMarkup,
        Failure::Cancelled,
    ] {
        assert_eq!(transfer::retry_delay(&failure, None, 1), None);
    }
    assert_eq!(
        transfer::retry_delay(
            &Failure::RateLimited {
                retry_after_secs: Some(31)
            },
            Some(Duration::from_secs(31)),
            1
        ),
        None
    );
}
