#![cfg_attr(windows, windows_subsystem = "windows")]
//! Isolated M1 preview. The audible path is activated only by a local command.
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod accessibility;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod appearance_settings;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod assist_preferences;
#[cfg(any(windows, test))]
mod audit;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod bundle;
#[cfg(any(windows, test))]
mod calibration;
#[cfg(windows)]
mod canvas;
#[cfg(all(test, not(windows)))]
#[allow(dead_code)]
#[path = "win/sound/output.rs"]
mod sound_output;
#[cfg(all(test, not(windows)))]
#[path = "win/source/audition.rs"]
mod source_audition;
#[cfg(any(windows, test))]
use pianino_neon::catalog;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod catalog_browser;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod catalog_destination;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod catalog_download;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod catalog_fetch;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod catalog_material;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod catalog_project;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod catalog_transfer;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod catalog_virtual_fetch;
#[cfg(any(windows, test))]
use pianino_neon::catalog_queue;
#[cfg(any(windows, test))]
mod changes;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod collection;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod desk;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod desktop_settings;
#[cfg(any(windows, test))]
#[allow(dead_code)]
mod diagnostics;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod export_plan;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod help;
#[cfg(any(windows, test))]
mod hud;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod legacy_access;
#[cfg(any(windows, test))]
mod model_selection_store;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod score_fragment;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod score_parts;
#[cfg(any(windows, test))]
use pianino_neon::keys;
#[cfg(windows)]
mod layer;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod legacy_restore;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod library;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod library_import;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod library_rows;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod music_transfer;
#[cfg(windows)]
use pianino_neon::manual;
#[cfg(all(test, not(windows)))]
#[path = "win/browser/portable_tests.rs"]
mod browser_portable;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod keyboard_timing_settings;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod legacy_timing_settings;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod midi_import_settings;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod midi_in;
#[cfg(any(windows, test))]
mod model;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod network;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod notes;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod playback_settings;
#[cfg(all(test, not(windows)))]
#[path = "win/playlist.rs"]
#[allow(dead_code)]
mod playlist;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod preparation_settings;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod queue;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod quick_library;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod recognition_ui;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod recovery;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod releases;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod runtime;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod session;
#[cfg(any(windows, test))]
mod shortcut_bindings;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod shortcuts;
#[cfg(any(windows, test))]
mod skill_test;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod studio_assistance;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod text_commands;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod thumbnails;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod training;
#[cfg(any(windows, test))]
mod trial_receipt;
// The same bounded protocol/transport is also compiled into the separate
// Setup binary, which uses the owner half rather than Studio's client half.
#[cfg(any(windows, test))]
#[allow(dead_code)]
mod update_owner;
#[cfg(windows)]
#[allow(dead_code)]
mod update_owner_transport;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod updates;
#[cfg(any(windows, test))]
#[path = "keys/score.rs"]
mod virtual_score;
#[cfg(windows)]
mod win;

#[cfg(windows)]
fn main() {
    // An internal owner invocation must never enter profile/startup parsing
    // or display an error dialog, including a malformed helper request.
    if let Some(code) = pianino_neon::acapella::input::supervisor::dispatch_helper() {
        std::process::exit(code);
    }
    if let Err(reason) = win::launch() {
        win::report(&reason);
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!(
        "The Neon desktop preview requires Windows. Use pianino-probe for offline rendering."
    );
    std::process::exit(1);
}
