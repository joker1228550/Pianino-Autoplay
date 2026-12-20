//! Local setup and retained launcher. The production build intentionally has
//! no publisher anchor or download channel; internal signatures need an
//! explicit current_setup_test build, never a runtime trust override.
#[cfg(windows)]
mod archive;
#[cfg(windows)]
mod download;
#[cfg(windows)]
mod download_file;
#[cfg(windows)]
mod download_http;
#[cfg_attr(not(windows), allow(dead_code))]
mod download_policy;
#[cfg_attr(not(windows), allow(dead_code))]
mod initial_contract;
#[cfg(windows)]
mod initial_music;
#[cfg_attr(not(windows), allow(dead_code))]
mod model;
#[cfg(windows)]
pub(crate) mod store;
#[cfg(test)]
mod tests;
#[cfg(windows)]
mod ui;
#[cfg(windows)]
pub(crate) mod update_channel;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "../../rust/crates/neon/src/bundle/zip.rs"]
mod zip;

#[cfg(windows)]
pub fn run() -> std::io::Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if let [mode, rest @ ..] = args.as_slice()
        && mode == "--supervise"
    {
        if let [mode, source, directory] = rest
            && mode == "--download"
        {
            return download::worker(source, directory, None);
        }
        if let [mode, source, directory, handle] = rest
            && mode == "--download"
        {
            return download::worker(source, directory, Some(handle));
        }
        if let [mode, source, directory, handle] = rest
            && mode == "--download-metadata"
        {
            return download::metadata_worker(source, directory, Some(handle));
        }
        return crate::native::run(rest);
    }
    let root = match args.as_slice() {
        [] => None,
        [mode, root] if mode == "--root" => Some(std::path::PathBuf::from(root)),
        #[cfg(current_owner_schedule)]
        [mode, root, schedule, held, release, generation]
            if mode == "--root" && schedule == "--owner-grant-events" =>
        {
            crate::owner_schedule::install(held, release, generation)?;
            Some(std::path::PathBuf::from(root))
        }
        _ => return Err(std::io::ErrorKind::InvalidInput.into()),
    };
    ui::run(root)
}
