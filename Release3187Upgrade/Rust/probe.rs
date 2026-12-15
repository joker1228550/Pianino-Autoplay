//! Internal test harness only. No executable selection, installation or signing.
mod trial;
#[path = "../../rust/crates/neon/src/trial_receipt.rs"]
mod trial_receipt;
use std::io;
use std::path::PathBuf;
use trial::{Attempt, Event, route};

fn main() -> io::Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let bad = io::ErrorKind::InvalidInput;
    let event = match args.len() {
        2 => None,
        5 => {
            let kind = match args[2].as_str() {
                "start" => Event::Started,
                "exit" => Event::EarlyExit,
                "ready" => Event::Ready,
                _ => return Err(bad.into()),
            };
            let id = Attempt {
                pid: args[3].parse().map_err(|_| bad)?,
                nonce: u128::from_str_radix(&args[4], 16).map_err(|_| bad)?,
            };
            if kind == Event::Ready {
                use std::io::Read;
                let token = format!("{}:{}", args[1], args[4]);
                let expected = trial_receipt::Challenge::parse(&token)
                    .ok_or(io::ErrorKind::InvalidData)?
                    .reply(id.pid);
                let mut frame = Vec::new();
                io::stdin().take(161).read_to_end(&mut frame)?;
                if frame != expected {
                    return Err(io::ErrorKind::InvalidData.into());
                }
            }
            Some((id, kind))
        }
        _ => return Err(bad.into()),
    };
    println!("{:?}", route(&PathBuf::from(&args[0]), &args[1], event)?);
    Ok(())
}
