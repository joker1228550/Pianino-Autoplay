#![cfg_attr(windows, windows_subsystem = "windows")]
//! Isolated M1 preview. The audible path is activated only by a local command.
#[cfg(any(windows, test))]
mod model;
#[cfg(windows)]
mod win;
#[cfg(windows)]
mod canvas;
#[cfg(windows)]
mod runtime;

#[cfg(windows)]
fn main() {
    if let Err(reason) = win::launch() {
        win::report(&reason);
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("The Neon desktop preview requires Windows. Use pianino-probe for offline rendering.");
    std::process::exit(1);
}
