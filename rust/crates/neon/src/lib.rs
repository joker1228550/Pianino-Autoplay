//! Testable domain components shared by the Neon application.
pub mod acapella;
pub mod appearance;
pub mod audio_diagnostics;
pub mod catalog;
pub mod catalog_queue;
pub mod catalog_sequence;
pub mod catalog_virtual;
pub mod diagnostic_report;
pub mod draft_profile;
pub mod draft_transfer;
mod file_identity;
pub mod history_transfer;
pub mod keys;
pub mod legacy_settings;
pub mod maintenance;
pub mod manual;
pub mod migration_diagnostics;
pub mod model_package;
#[path = "bundle/zip.rs"]
#[allow(dead_code)]
mod model_zip;
pub mod notifications;
pub mod queue_work;
pub mod recognition_selection;
pub mod recognition_source;
pub mod rehearsal_monitor;
pub mod rehearsal_take;
/// Shared immutable review codec. Decoding grants no input/output authority.
#[path = "session/attempt_review.rs"]
pub mod review_archive;
pub mod saved_draft;
pub mod shortcut_key;
pub mod studio_navigation;
