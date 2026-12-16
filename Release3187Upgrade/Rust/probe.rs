//! Internal test harness only. No executable selection, installation or signing.
mod liveness;
mod selector;
mod trial;
#[path = "../../rust/crates/neon/src/trial_receipt.rs"]
mod trial_receipt;
use std::io;
use std::path::PathBuf;
use trial::{Attempt, Event, route};

fn main() -> io::Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let bad = io::ErrorKind::InvalidInput;
    if args.len() < 2 {
        return Err(bad.into());
    }
    let root = PathBuf::from(&args[0]);
    let _lock = selector::lease(&root)?;
    if let [_, candidate, mode] = args.as_slice() {
        if mode != "recover" {
            return Err(bad.into());
        }
        let state = trial::recover(&root, candidate, liveness::exited)?;
        println!("{state:?}");
        return Ok(());
    }
    if let [_, candidate, mode, previous] = args.as_slice() {
        if mode != "select" && mode != "rollback" {
            return Err(bad.into());
        }
        let slot = selector::select(&root, previous, candidate, mode == "rollback")?;
        println!("{slot}");
        return Ok(());
    }
    if let [_, next, mode, previous, active] = args.as_slice()
        && mode == "advance"
    {
        selector::advance(&root, previous, active, next)?;
        println!("A");
        return Ok(());
    }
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
                if frame != expected || liveness::exited(id.pid)? {
                    return Err(io::ErrorKind::InvalidData.into());
                }
            }
            Some((id, kind))
        }
        _ => return Err(bad.into()),
    };
    println!("{:?}", route(&root, &args[1], event)?);
    Ok(())
}
