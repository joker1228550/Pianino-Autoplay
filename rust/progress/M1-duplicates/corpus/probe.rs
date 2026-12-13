//! Invoke the public implementation on the exact byte stream supplied on stdin.
use pianino_midi::{MAX_FILE_BYTES, legacy::keyboard_fingerprint, project_file::sha256};
use std::io::{self, Read};

fn hex(bytes: [u8; 32]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn number(input: &mut impl Read) -> io::Result<usize> {
    let mut word = [0; 4];
    input.read_exact(&mut word)?;
    Ok(u32::from_le_bytes(word) as usize)
}

fn main() -> io::Result<()> {
    let mut input = io::stdin().lock();
    for i in 1..=number(&mut input)? {
        let len = number(&mut input)?;
        assert!(len <= MAX_FILE_BYTES);
        let mut raw = vec![0; len];
        input.read_exact(&mut raw)?;
        let key = keyboard_fingerprint(&raw).unwrap_or_else(|e| panic!("sample {i}: {e}"));
        println!("{} {}", hex(sha256(&raw)), hex(key));
    }
    assert_eq!(input.read(&mut [0])?, 0);
    Ok(())
}
