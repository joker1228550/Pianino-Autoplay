//! Bounded owned-process probe for the actual native game Assist lifecycle.
//! It never selects an existing game or claims physical musical acceptance.
#[cfg(any(windows, test))]
#[path = "assist_native_probe/fixture.rs"]
mod fixture;

#[cfg(windows)]
#[path = "assist_native_probe/windows.rs"]
mod native;

#[cfg(windows)]
fn main() {
    if let Some(code) = pianino_neon::acapella::input::supervisor::dispatch_helper() {
        std::process::exit(code);
    }
    if let Err(error) = native::main() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("The owned game Assist native probe requires Windows.");
    std::process::exit(2);
}
