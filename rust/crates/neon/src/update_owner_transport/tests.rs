use super::*;

#[test]
fn software_owner_optional_channel_declaration_is_exact_and_absent_for_old_peers() {
    let owner = "PNOWNER1:s:11:12:13:0000000000000000000000000000000e:0000000000000000000000000000000f:1010101010101010101010101010101010101010101010101010101010101010:17:18:19:20";
    assert!(!channel_declaration(owner, None).unwrap());
    let matching = OsString::from(format!("PNUPCH1|{owner}"));
    assert!(channel_declaration(owner, Some(&matching)).unwrap());
    for value in ["", "PNUPCH1", "PNOWNER1", "PNUPCH2|wrong", "PNUPCH1|wrong"] {
        assert!(channel_declaration(owner, Some(std::ffi::OsStr::new(value))).is_err());
    }
    let other_launch = owner.replacen(":11:", ":21:", 1);
    assert!(channel_declaration(&other_launch, Some(&matching)).is_err());
    let trailing = OsString::from(format!("PNUPCH1|{owner}:extra"));
    assert!(channel_declaration(owner, Some(&trailing)).is_err());
}

fn receive(endpoint: &mut Endpoint) -> io::Result<[u8; FRAME_LEN]> {
    let until = Instant::now() + Duration::from_secs(3);
    loop {
        match endpoint.poll()? {
            Some(frame) => return Ok(frame),
            None if Instant::now() < until => thread::sleep(Duration::from_millis(1)),
            None => return Err(io::ErrorKind::TimedOut.into()),
        }
    }
}

#[test]
fn software_owner_pipe_roundtrip_keeps_exact_frames_and_joins() {
    let (a_read, b_write) = pipe().unwrap();
    let (b_read, a_write) = pipe().unwrap();
    let mut a = Endpoint::new(a_read, a_write).unwrap();
    let mut b = Endpoint::new(b_read, b_write).unwrap();
    a.send([0x35; FRAME_LEN]).unwrap();
    assert_eq!(receive(&mut b).unwrap(), [0x35; FRAME_LEN]);
    b.send([0x82; FRAME_LEN]).unwrap();
    assert_eq!(receive(&mut a).unwrap(), [0x82; FRAME_LEN]);
    a.shutdown().unwrap();
    assert!(a.worker.is_none());
    assert_eq!(
        receive(&mut b).unwrap_err().kind(),
        io::ErrorKind::BrokenPipe
    );
    b.shutdown().unwrap();
    assert!(b.worker.is_none());
    assert!(a.send([0; FRAME_LEN]).is_err());
}

#[test]
fn software_owner_partial_final_frame_remains_an_error_after_write_side_closes() {
    let (read, raw_write) = pipe().unwrap();
    let (peer_read, write) = pipe().unwrap();
    let mut endpoint = Endpoint::new(read, write).unwrap();
    drop(peer_read);
    // The outgoing write fails, while the peer has a malformed trailing
    // incoming frame. The write-side EOF must not hide those received bytes.
    endpoint.send([0x42; FRAME_LEN]).unwrap();
    let mut sender = File::from(raw_write);
    sender.write_all(&[0x11; FRAME_LEN - 1]).unwrap();
    drop(sender);
    assert_eq!(
        receive(&mut endpoint).unwrap_err().kind(),
        io::ErrorKind::UnexpectedEof
    );
    endpoint.shutdown().unwrap();
    assert!(endpoint.worker.is_none());
}

#[test]
fn software_owner_cancels_and_joins_a_stalled_pipe_writer() {
    let (read, _incoming_alive) = pipe().unwrap();
    let (unread_peer, write) = pipe().unwrap();
    let mut endpoint = Endpoint::new(read, write).unwrap();
    let until = Instant::now() + Duration::from_secs(3);
    let mut blocked = 0;
    while blocked < 8 {
        match endpoint.send([0x71; FRAME_LEN]) {
            Ok(()) => blocked = 0,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                if available(unread_peer.as_raw_handle()).unwrap() >= 4_000 {
                    blocked += 1;
                }
            }
            Err(error) => panic!("unexpected channel failure: {error}"),
        }
        assert!(Instant::now() < until, "pipe writer never stalled");
        thread::sleep(Duration::from_millis(2));
    }
    let started = Instant::now();
    endpoint.cancel().unwrap();
    endpoint.shutdown().unwrap();
    assert!(started.elapsed() < Duration::from_secs(2));
    assert!(endpoint.worker.is_none());
}

fn bootstrap(seed: LaunchSeed, helper: u32, studio: u32, raw: usize) -> [u8; FRAME_LEN] {
    let mut frame = [0; FRAME_LEN];
    frame[..8].copy_from_slice(BOOT);
    frame[8..12].copy_from_slice(&seed.owner_pid.to_le_bytes());
    frame[12..16].copy_from_slice(&helper.to_le_bytes());
    frame[16..20].copy_from_slice(&studio.to_le_bytes());
    frame[24..32].copy_from_slice(&(seed.owner_hwnd as u64).to_le_bytes());
    frame[32..48].copy_from_slice(&seed.owner_nonce.to_le_bytes());
    frame[48..64].copy_from_slice(&seed.launch_nonce.to_le_bytes());
    frame[64..96].copy_from_slice(&seed.current_package);
    frame[96..104].copy_from_slice(&(raw as u64).to_le_bytes());
    frame
}

#[test]
fn software_owner_bad_bootstrap_does_not_claim_or_close_an_unrelated_handle() {
    let studio = std::process::id();
    let owner = studio.checked_add(1).unwrap();
    let helper = studio.checked_add(2).unwrap();
    let seed = LaunchSeed {
        owner_pid: owner,
        owner_hwnd: 37,
        owner_nonce: 41,
        launch_nonce: 43,
        current_package: [5; 32],
    };
    let (read, write) = pipe().unwrap();
    let frame = bootstrap(seed, helper, studio, read.as_raw_handle() as usize);
    // The raw handle exists, but it is a pipe rather than the exact Studio
    // process. Validation must precede any OwnedHandle::from_raw_handle.
    assert!(accept_bootstrap(&frame, seed, helper).is_err());
    let mut flags = 0;
    assert_ne!(
        unsafe { GetHandleInformation(read.as_raw_handle(), &mut flags) },
        0
    );
    let mut writer = File::from(write);
    writer.write_all(b"still owned").unwrap();
    let mut reader = File::from(read);
    let mut bytes = [0; 11];
    reader.read_exact(&mut bytes).unwrap();
    assert_eq!(&bytes, b"still owned");
    let mut changed = frame;
    changed[32] ^= 1;
    assert!(accept_bootstrap(&changed, seed, helper).is_err());
    changed = frame;
    changed[191] = 1;
    assert!(accept_bootstrap(&changed, seed, helper).is_err());
    assert!(crate::update_owner::Packet::decode(&frame).is_err());
}
