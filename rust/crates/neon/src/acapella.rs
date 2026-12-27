//! P09 foundation. These components do not start a game, emit input or
//! open an audio device on their own. The existing session owner must
//! integrate them before the game mode can be enabled.
pub mod assist_input;
pub mod audio;
pub mod binding;
pub mod chord_hint;
pub mod commands;
pub mod configuration;
pub mod continuous_cue;
pub mod game_clock;
pub mod game_collision;
pub mod game_performance;
pub mod game_performance_live;
pub mod game_session;
pub mod input;
pub mod launch;
#[cfg(windows)]
pub mod live;
pub mod live_input;
pub mod manual_only;
#[cfg(windows)]
pub mod manual_only_live;
pub mod manual_sync;
pub(crate) mod metadata_writer;
pub mod midi_only;
#[cfg(windows)]
pub mod midi_only_live;
pub mod performance;
pub mod profile;
pub mod receipt;
#[cfg(windows)]
pub mod recovery;
pub mod routes;
pub mod scheduler;
pub mod session_plan;
pub mod voice_key;

#[cfg(test)]
mod test_fs;
