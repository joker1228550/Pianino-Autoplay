//! One response on the private pipe of a previously verified candidate.
//! The parent owns package verification and the child process handle.
pub struct Challenge {
    package: String,
    nonce: u128,
}

impl Challenge {
    pub fn parse(input: &str) -> Option<Self> {
        let (package, token) = input.split_once(':')?;
        if package.len() != 64
            || token.len() != 32
            || !package
                .bytes()
                .chain(token.bytes())
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        {
            return None;
        }
        let nonce = u128::from_str_radix(token, 16).ok()?;
        (nonce != 0).then(|| Self {
            package: package.to_owned(),
            nonce,
        })
    }

    pub fn reply(self, pid: u32) -> Vec<u8> {
        format!(
            "PNREADY1 {} {pid} {:032x} profile index library-open\n",
            self.package, self.nonce
        )
        .into_bytes()
    }
}

#[test]
fn trial_reply_is_bound_to_one_build_process_and_nonce() {
    let digest = "a".repeat(64);
    let input = format!("{digest}:{:032x}", 3);
    let reply = |s: &str| Challenge::parse(s).unwrap().reply(17);
    assert_ne!(reply(&input), Challenge::parse(&input).unwrap().reply(18));
    assert_ne!(reply(&input), reply(&input.replace('a', "b")));
    assert_ne!(reply(&input), reply(&input.replace('3', "4")));
    for bad in [
        input.to_uppercase(),
        format!("{input}\n"),
        format!("{digest}:3"),
        format!("{digest}:{:032x}", 0),
        format!("{digest}:{}", "+".repeat(32)),
    ] {
        assert!(Challenge::parse(&bad).is_none());
    }
}
