#!/usr/bin/env python3
"""Run exact native ownership regressions in isolated Windows test processes.

No music, models, network requests or user profiles are needed. A zero-test
filter, an ignored test or a failed child is never accepted as a passing case.
"""
import argparse
from hashlib import sha256
import json
import math
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import time

ROOT = Path(__file__).resolve().parents[3]
SCHEMA = "pianino.c6.native-lifetimes.v1"
CASES = (
    ("win::help::navigation_tests::native_help_minimum_at_125_percent_keeps_all_controls_disjoint_and_readable", True),
    ("win::help::navigation_tests::native_help_first_steps_open_existing_destinations_without_start", True),
    ("win::help::navigation_tests::native_help_cancel_reopen_and_old_messages_cannot_retarget_navigation", True),
    ("win::help::navigation_tests::native_help_changed_source_and_dirty_bindings_refuse_first_step_commands", True),
    ("win::help::navigation_tests::native_help_loading_and_empty_source_keep_required_first_steps_explicit", True),
    ("win::recognition::navigation::tests::quiet_queue_and_models_preserve_existing_draft_without_starting_work", True),
    ("win::recognition::navigation::tests::models_refuse_a_pending_command_without_cancelling_or_taking_its_owner", True),
    ("win::recognition::navigation::tests::another_studio_cannot_take_the_existing_queue_or_open_its_model_editor", True),
    ("win::recognition::navigation::tests::destroyed_queue_during_restore_cannot_satisfy_navigation_or_open_models", True),
    ("win::accessibility::appearance_tests::native_keyboard_visibility_requires_save_restores_on_cancel_and_preserves_source_transport", True),
    ("win::accessibility::piano_edit_tests::native_pitch_zoom_preserves_pending_edit_cancel_and_single_undo_and_rejects_stale_provider", True),
    ("win::accessibility::piano_edit_tests::native_pitch_zoom_uses_current_note_hit_and_delta_geometry_at_every_size_and_dpi", True),
    ("win::accessibility::learning_offer_tests::native_learning_next_level_preview_cancel_preserves_review_and_focus", True),
    ("win::accessibility::learning_offer_tests::native_learning_next_level_apply_waits_for_outer_close_and_explicit_start", True),
    ("win::accessibility::learning_offer_tests::native_learning_next_level_rejects_changed_source_context_and_retained_request", True),
    ("win::accessibility::learning_offer_tests::native_learning_next_level_is_absent_until_earned_and_outside_its_learning_context", True),
    ("win::accessibility::data_tests::native_data_confirmation_has_exact_scope_manifest_cancel_focus_and_no_source_mutation", True),
    ("win::accessibility::data_tests::native_data_retained_confirm_expires_even_without_intermediate_publication", True),
    ("win::accessibility::data_tests::native_data_filtered_categories_do_not_retarget_retained_providers_or_keep_old_consent", True),
    ("win::accessibility::data_tests::native_data_manifest_scroll_and_search_preserve_exact_file_authority", True),
    ("win::accessibility::data_tests::native_data_connected_library_and_migration_preserve_scope_editor_and_revoke_consent", True),
    ("win::accessibility::data_tests::native_data_browser_choices_preserve_scope_and_explain_absent_owned_window", True),
    ("win::accessibility::owner_metrics_tests::native_uia_owner_counters_do_not_dispatch_or_drain_and_are_ci_scoped", True),
    ("win::accessibility::shortcut_confirmation_tests::native_shortcut_swap_ticket_cannot_confirm_a_new_pair_or_changed_draft", True),
    ("win::accessibility::shortcut_confirmation_tests::native_shortcut_clear_requires_exact_current_consent_and_preserves_active_profile", True),
    ("win::accessibility::shortcut_confirmation_tests::native_shortcut_keep_focus_enter_space_and_escape_do_not_confirm_swap", True),
    ("win::accessibility::shortcut_confirmation_tests::native_shortcut_confirmation_only_exposes_two_nonoverlapping_current_actions", True),
    ("win::music::route_tests::catalog_producers_create_collections_through_current_library_routes", True),
    ("win::game::library_mode_tests::native_library_named_modes_open_exact_preparation_without_start_or_profile_write", True),
    ("win::game::library_mode_tests::native_library_manual_choice_commits_only_on_explicit_save_and_returns_idle", True),
    ("win::game::library_mode_tests::native_library_mode_cancel_and_review_close_cannot_replay_into_a_later_open", True),
    ("win::playlist::native_tests::queue_library_add_controls_preserve_selection_and_refuse_retired_or_changed_selection", True),
    ("win::playlist::native_tests::deferred_library_mode_keeps_exact_intent_until_join_and_window_close_revokes_it", True),
    ("win::workspace::clear::tests::cancel_and_covered_input_keep_the_current_document_and_transport", True),
    ("win::workspace::clear::tests::confirmed_dirty_clear_preserves_original_library_and_exact_recovery", True),
    ("win::workspace::clear::tests::failed_recovery_write_keeps_current_source_and_does_not_claim_clear", True),
    ("win::workspace::clear::tests::replaced_or_edited_source_revokes_old_confirmation_without_clearing_new_book", True),
    ("win::workspace::clear::tests::confirmation_refuses_busy_state_but_keeps_cancel_and_explicit_pointer_confirm", True),
    ("win::updates::lifetime_tests::forced_update_destruction_retains_font_until_callback_and_retires_consent", True),
    ("win::updates::lifetime_tests::update_layout_and_deferred_close_survive_native_callback_reentry", True),
    ("win::keyboard_timing_settings::lifetime_tests::forced_native_destruction_during_borrow_releases_font_and_reopens", True),
    ("win::keyboard_timing_settings::lifetime_tests::native_destruction_during_layout_releases_the_unadopted_font", True),
    ("win::keyboard_timing_settings::lifetime_tests::borrowed_dpi_retries_layout_before_repeated_close_releases_fonts", True),
    ("win::keyboard_timing_settings::lifetime_tests::close_and_reopen_during_update_wait_for_the_original_callback", True),
    ("win::preparation_settings::lifetime_tests::forced_native_destruction_during_borrow_releases_font_and_reopens", True),
    ("win::preparation_settings::lifetime_tests::native_destruction_during_layout_releases_the_unadopted_font", True),
    ("win::preparation_settings::lifetime_tests::borrowed_dpi_retries_layout_before_repeated_close_releases_fonts", True),
    ("win::preparation_settings::lifetime_tests::close_and_reopen_during_update_wait_for_the_original_callback", True),
    ("win::midi_import_settings::lifetime_tests::native_midi_import_destroy_during_update_retains_font_until_outer_pump", True),
    ("win::midi_import_settings::lifetime_tests::native_midi_import_borrowed_dpi_retries_layout_and_repeated_close_releases_font", True),
    ("win::midi_import_settings::lifetime_tests::native_midi_import_destroy_during_font_adoption_releases_unadopted_font", True),
    ("win::recognition::lifetime_tests::native_recognition_destroy_during_update_retains_pending_until_completion", True),
    ("win::recognition::lifetime_tests::native_recognition_forced_close_retains_worker_and_terminal_failure", True),
    ("win::recognition::lifetime_tests::native_recognition_layout_during_update_preserves_live_font", True),
    ("win::recognition::lifetime_tests::native_recognition_owner_cancel_reaps_actual_process", False),
    ("win::recognition::lifetime_tests::native_recognition_shutdown_after_quit_joins_pending_and_process", True),
    ("win::model_manager::lifetime_tests::native_model_shutdown_after_owner_quit_joins_pending_and_retains_failure", True),
    ("win::model_manager::lifetime_tests::native_model_close_waits_for_pending_and_retains_terminal_failure", True),
    ("win::model_manager::tests::model_shutdown_releases_control_folder_after_worker_panic", False),
    ("win::document::loading::lifetime_tests::document_close_retains_busy_owner_and_real_fault_until_join_then_replays_only_ordinary_intent", False),
    ("win::document::loading::lifetime_tests::document_post_pump_shutdown_joins_the_retained_reader_and_revokes_all_close_intents", False),
    ("win::document::loading::lifetime_tests::late_document_fault_is_durable_after_shutdown_but_cancelled_success_is_not_a_failure", False),
    ("win::document::loading::lifetime_tests::queued_startup_cancellation_cannot_create_a_reader_or_a_deferred_close", False),
    ("win::sound::lifetime_tests::cancelled_preparation_retains_owner_and_never_installs_late_results", False),
    ("win::sound::lifetime_tests::fault_text_is_not_cancellation_and_late_panic_remains_typed", False),
    ("win::sound::lifetime_tests::partial_output_fault_survives_cancel_but_benign_absence_is_not_failure", False),
    ("win::sound::lifetime_tests::ordinary_close_survives_update_refusal_and_replays_once_after_join", False),
    ("win::sound::lifetime_tests::timer_failure_retains_unfinished_job_and_its_final_fault", False),
    ("win::sound::lifetime_tests::post_pump_drain_joins_once_and_preserves_late_fault", False),
    ("win::sound::lifetime_tests::published_wav_survives_late_cancel_and_is_reported_saved_once", False),
    ("win::sound::lifetime_tests::published_wav_preserves_timer_failure_and_success_as_separate_facts", False),
    ("win::sound::output::tests::replacement_keeps_only_the_latest_explicit_request_and_cancel_revokes_it", False),
    ("win::sound::output::tests::retired_unscheduled_owner_cannot_release_a_successor_before_poll", False),
    ("win::sound::output::tests::held_output_join_precedes_replacement_and_late_failure_is_consumed_once", False),
    ("win::sound::output_tests::stop_retains_actual_output_and_preserves_late_failure_or_panic_once", False),
    ("win::sound::output_tests::replacement_waits_for_join_and_old_failure_preserves_the_new_draft", False),
    ("win::sound::output_tests::focus_loss_and_stop_revoke_queued_replacement_without_releasing_old_output", False),
    ("win::sound::output_tests::ordinary_window_close_waits_for_output_join_and_updater_refusal_keeps_intent", False),
    ("win::sound::output_tests::native_a_b_replacement_joins_before_start_and_preserves_source_and_main_transport", True),
    ("win::sound::output_tests::joined_replacement_does_not_start_on_stop_escape_focus_loss_minimize_or_close", True),
    ("win::sound::output_tests::hidden_sound_output_blocks_competing_starts_until_terminal_join", True),
    ("win::sound::output_tests::changed_source_during_retirement_keeps_new_draft_and_original_failure", True),
    ("win::sound::output_tests::post_pump_shutdown_joins_output_and_retains_late_failure_in_final_journal", True),
    ("win::workspace::export::tests::cancelled_worker_keeps_ownership_and_consumes_late_fault_or_panic_once", False),
    ("win::workspace::export::tests::ordinary_close_intent_survives_cancel_and_success_is_not_relabelled", False),
    ("win::workspace::export::tests::timer_failure_and_a_late_publication_remain_separate_observable_facts", False),
    ("win::workspace::export::tests::replacement_receipt_and_backup_survive_cancel_close_and_prior_timer_fault", False),
    ("win::workspace::export::tests::native_replacement_requires_mode_review_and_separate_confirmation_then_keeps_backup", True),
    ("win::workspace::export::tests::native_replacement_cancel_loss_ack_and_source_change_revoke_confirmation", True),
    ("win::workspace::export::tests::native_replacement_refuses_changed_or_removed_destination_after_confirmation", True),
    ("win::workspace::export::tests::native_replacement_confirmation_controls_never_overlap_and_full_path_remains_paged", True),
    ("win::workspace::export::tests::native_preview_save_keeps_source_transport_and_original_file", True),
    ("win::workspace::export::tests::native_save_rejects_changed_path_pending_edit_and_reopened_source", True),
    ("win::workspace::export::tests::native_lossy_save_requires_ack_and_refuses_a_raced_existing_target", True),
    ("win::workspace::export::tests::native_close_and_escape_retain_the_worker_and_block_competing_transport", True),
    ("win::workspace::export::tests::native_shutdown_joins_and_records_late_fault_before_the_final_journal", True),
    ("win::workspace::export::tests::native_export_controls_share_pointer_and_accessibility_bounds_at_small_sizes", True),
    ("win::workspace::export::tests::native_large_text_keeps_full_destination_and_limits_reachable_by_detail_pages", True),
    ("win::workspace::export::tests::native_destination_failure_revokes_old_preview_and_paints_its_actual_reason", True),
    ("win::accessibility::export_tests::native_export_uia_rejects_revised_and_reopened_visit_commands", True),
    ("win::accessibility::export_tests::native_export_uia_cannot_save_before_review_or_after_destination_change", True),
    ("export_plan::replace::tests::explicit_replacement_keeps_exact_old_backup_and_late_cancel_keeps_receipt", False),
    ("export_plan::replace::tests::changed_identity_and_same_length_restored_timestamp_content_both_refuse_commit", False),
    ("export_plan::replace::tests::change_during_preparation_is_rechecked_and_stage_is_removed_before_commit", False),
    ("export_plan::replace::tests::cancellation_after_stage_write_keeps_old_file_and_removes_only_owned_stage", False),
    ("export_plan::replace::tests::source_paths_file_ids_hardlinks_and_readonly_files_are_not_replaceable", False),
    ("export_plan::replace::tests::partial_1177_keeps_only_remaining_old_backup_and_never_rolls_back_automatically", False),
    ("export_plan::replace::tests::commit_failure_after_cancel_retains_original_cause_and_all_stage_files", False),
    ("export_plan::replace::tests::external_change_in_last_window_is_reported_with_backup_not_claimed_as_safe_success", False),
    ("export_plan::replace::tests::cleanup_fault_retains_both_original_failure_and_recovery_directory", False),
    ("export_plan::replace::tests::windows_source_handle_blocks_writes_and_rename_through_the_commit_window", False),
    ("export_plan::replace::tests::cleanup_refuses_changed_stage_identity_and_keeps_unrelated_directory_entries", False),
    ("export_plan::tests::replacement_mode_requires_existing_preview_and_never_promotes_ordinary_save", False),
    ("export_plan::tests::original_input_active_document_and_saved_as_origin_are_protected_from_replacement", False),
    ("export_plan::tests::loaded_backup_keeps_original_file_identity_after_return_source_and_external_rename", False),
    ("export_plan::tests::new_text_score_has_no_synthetic_midi_origin_and_imported_text_keeps_real_origin", False),
    ("win::accessibility::export_replace_tests::native_replacement_uia_consent_expires_on_mode_cancel_and_reopened_visit", True),
    ("win::accessibility::export_replace_tests::native_replacement_uia_focus_then_enter_confirms_current_file_and_keeps_backup", True),
    ("win::game::acapella::window_close::tests::ordinary_window_close_waits_for_join_and_continues_exactly_once", False),
    ("win::game::acapella::window_close::tests::ordinary_request_survives_updater_refusal_until_join", False),
    ("win::game::acapella::window_close::tests::updater_close_never_becomes_ordinary_exit", False),
    ("win::game::acapella::window_close::tests::uncertain_cleanup_requires_a_new_explicit_ordinary_close", False),
    ("win::versions::tests::versions_nested_resume_back_restores_the_same_browser_owner_and_viewport", False),
    ("win::versions::tests::versions_nested_resume_rejects_stale_back_reopened_owner_and_name_draft", False),
    ("win::versions::tests::versions_write_owner_survives_pending_poll_and_user_close_until_join", False),
    ("win::versions::tests::versions_stale_failed_write_retains_error_without_replacing_the_session", False),
    ("win::versions::tests::versions_shutdown_retains_panicked_writer_once_even_after_document_change", False),
    ("win::versions::tests::versions_drop_waits_for_the_actual_writer_to_finish_its_file", False),
    ("win::versions::tests::versions_session_failure_keeps_written_copy_and_reports_the_distinct_stage", False),
    ("win::rehearsal::lifetime_tests::focus_loss_preserves_queued_chord_release_velocity_and_pedal_before_sealing", False),
    ("win::rehearsal::lifetime_tests::cancelled_monitor_blocks_reopen_and_back_until_the_old_owner_joins", False),
    ("win::rehearsal::lifetime_tests::full_accepted_queue_is_saved_and_its_gap_is_not_masked_by_stop", False),
    ("win::rehearsal::lifetime_tests::late_open_failure_survives_timer_failure_and_cancellation", False),
    ("win::rehearsal::lifetime_tests::ordinary_window_close_survives_updater_refusal_and_waits_for_join", False),
    ("win::rehearsal::lifetime_tests::post_pump_drain_seals_the_prefix_and_preserves_a_late_worker_panic", False),
    ("midi_in::tests::route_preserves_clock_order_and_channel_until_first_gap", False),
    ("midi_in::tests::detached_port_does_not_resume_on_a_late_packet", False),
    ("midi_in::tests::anchor_precedes_buffered_messages_and_fault_follows_the_intact_prefix", False),
    ("midi_in::tests::stop_retains_worker_and_drains_only_the_accepted_prefix", False),
    ("midi_in::tests::cancellation_does_not_replace_a_pending_gap_with_normal_stop", False),
    ("midi_in::tests::late_open_failure_and_worker_panic_survive_cancellation", False),
    ("midi_in::tests::full_queue_preserves_all_events_and_reports_overflow_after_them", False),
    ("win::calibrate::lifetime_tests::cancel_keeps_opening_output_owned_and_rejects_late_profile_and_cue", False),
    ("win::calibrate::lifetime_tests::cancelled_open_retains_real_fault_even_when_its_text_says_cancelled", False),
    ("win::calibrate::lifetime_tests::cancelled_open_retains_late_worker_panic", False),
    ("win::calibrate::lifetime_tests::cancellation_during_submit_does_not_start_a_late_cue_or_create_a_fault", False),
    ("win::calibrate::lifetime_tests::real_submit_fault_survives_concurrent_cancellation_without_a_late_cue", False),
    ("win::calibrate::lifetime_tests::idle_output_cancel_wakes_receiver_and_joins_its_real_teardown", False),
    ("win::calibrate::lifetime_tests::output_identity_does_not_authorize_probe_before_teardown_has_finished", False),
    ("win::calibrate::lifetime_tests::updater_close_never_creates_ordinary_exit_and_keeps_existing_user_intent", False),
    ("win::calibrate::lifetime_tests::shutdown_join_captures_late_fault_once_and_keeps_saved_calibration", False),
    ("win::calibrate::lifetime_tests::hidden_calibration_blocks_app_starts_and_resume_but_keeps_pause_and_stop", True),
    ("win::calibrate::lifetime_tests::assessment_handoff_preserves_ineligible_test_and_rechecks_after_join", True),
    ("win::calibrate::lifetime_tests::review_controls_wait_for_join_and_updater_refusal_preserves_draft", True),
    ("win::accessibility::scene::catalog_scene::restore_tests::native_history_restore_rejects_changed_selection_and_reopened_owner_without_searching", True),
    ("win::catalog::lifetime_tests::restored_history_joins_cancelled_search_without_publishing_old_results_or_new_work", False),
    ("win::catalog::lifetime_tests::cancel_keeps_live_search_owned_and_refuses_late_success", False),
    ("win::catalog::lifetime_tests::obsolete_search_failure_is_recorded_without_replacing_new_query", False),
    ("win::catalog::lifetime_tests::explicit_search_cancellation_is_not_reported_as_a_fault", False),
    ("win::catalog::lifetime_tests::panicked_retired_search_keeps_its_distinct_fault", False),
    ("win::catalog::lifetime_tests::updater_refusal_does_not_cancel_search_or_schedule_user_close", False),
    ("win::catalog::lifetime_tests::ordinary_close_survives_updater_refusal_and_replays_only_after_join", False),
    ("win::catalog::lifetime_tests::ordinary_message_poll_finishes_panel_close_and_local_import_once_without_timer", False),
    ("win::catalog::lifetime_tests::whole_window_close_supersedes_ready_local_import_before_message_replay", False),
    ("win::catalog::lifetime_tests::terminal_drain_joins_cancelled_search_before_returning", False),
    ("win::catalog::material::lifetime_tests::material_close_retains_idle_playing_and_paused_audition_owners_until_exit", False),
    ("win::catalog::material::lifetime_tests::retired_audition_preserves_late_output_failure_and_worker_panic_once", False),
    ("win::catalog::material::lifetime_tests::replacement_audition_waits_for_old_owner_and_obeys_stop_or_focus_loss", False),
    ("win::catalog::material::lifetime_tests::terminal_material_drain_joins_current_and_replaced_auditions", False),
    ("win::catalog::material::lifetime_tests::cancellation_retains_worker_and_never_publishes_its_late_success", False),
    ("win::catalog::material::lifetime_tests::cancelled_preparation_retains_late_fault_and_exact_owner_message", False),
    ("win::catalog::material::lifetime_tests::cancelled_library_open_failure_survives_but_absent_configuration_stays_benign", False),
    ("win::catalog::material::lifetime_tests::stale_preparation_fault_does_not_replace_new_card_or_message", False),
    ("win::catalog::material::lifetime_tests::explicit_preparation_cancellation_has_no_fault_and_nearby_text_is_not_cancellation", False),
    ("win::catalog::material::lifetime_tests::material_close_retains_pending_writer_and_preserves_its_published_bytes", False),
    ("win::catalog::material::lifetime_tests::late_writer_error_and_panic_are_retained_after_close", False),
    ("win::catalog::material::lifetime_tests::new_preparation_waits_for_old_join_and_close_rejects_further_requests", False),
    ("win::catalog::material::lifetime_tests::terminal_material_drain_joins_before_return_and_retains_panic", False),
    ("runtime::shutdown_tests::idle_playing_and_paused_owners_retire_without_waiting_or_restarting", False),
    ("runtime::shutdown_tests::retired_count_in_never_enqueues_a_later_start", False),
    ("runtime::shutdown_tests::late_output_failure_is_read_after_join_and_consumed_once", False),
    ("runtime::shutdown_tests::delayed_open_failure_survives_retirement_and_success_never_starts_output", False),
    ("runtime::shutdown_tests::late_audition_worker_panic_is_not_lost_at_shutdown", False),
    ("runtime::shutdown_tests::final_audition_drain_joins_real_teardown_before_returning", False),
    ("win::accessibility::source_archive_tests::native_archive_selection_rejects_old_tickets_and_preserves_the_source", True),
    ("win::accessibility::source_archive_tests::native_archive_export_uses_shared_bounds_and_returns_to_the_same_view", True),
    ("win::accessibility::source_archive_tests::native_archive_edited_midi_preview_and_save_keep_metadata_and_original_bytes", True),
    ("win::accessibility::source_archive_tests::material_tests::native_archive_exact_source_keeps_context_and_requires_new_file_review", True),
    ("win::accessibility::source_archive_tests::material_tests::native_archive_sound_returns_only_to_retained_source_view", True),
    ("win::accessibility::source_archive_tests::stream_tests::native_archive_selected_stream_uses_reviewed_d02_and_preserves_source_events", True),
    ("win::accessibility::source_archive_tests::stream_tests::native_archive_selected_stream_refuses_stale_selection_and_joins_cancel", True),
    ("win::accessibility::source_archive_tests::stream_tests::native_archive_absent_selected_stream_cannot_open_export", True),
    ("win::accessibility::source_archive_tests::stream_tests::native_archive_legacy_edits_open_reviewed_working_text_and_keep_original", True),
    ("win::source::audition::owner::tests::cancellation_keeps_actual_preparation_owned_and_rejects_late_success", False),
    ("win::source::audition::owner::tests::cancelled_and_stale_preparation_failures_keep_their_original_owner", False),
    ("win::source::audition::owner::tests::rapid_replacements_keep_only_latest_request_and_never_overlap_preparation", False),
    ("win::source::audition::owner::tests::terminal_preparation_drain_joins_and_retains_panic_once", False),
    ("win::source::audition::owner::tests::background_preparation_preserves_original_bytes_and_full_arrangement", False),
    ("win::source::audition::owner::tests::unstarted_and_active_private_output_owners_join_without_hardware", False),
    ("win::source::audition::owner::tests::private_output_exit_precedes_next_preparation_and_late_fault_is_retained", False),
    ("win::source::lifecycle::tests::native_a_b_route_keeps_original_bytes_and_replaces_only_after_output_join", True),
    ("win::source::lifecycle::tests::finished_ready_source_never_starts_on_stop_escape_focus_loss_or_window_close", True),
    ("win::source::lifecycle::tests::hidden_source_drain_blocks_other_outputs_but_keeps_its_stop_route", True),
    ("win::source::lifecycle::tests::stale_source_failure_preserves_new_draft_and_reaches_terminal_diagnostics", True),
    ("win::playlist::ownership_tests::stop_retires_pending_source_and_retains_late_fault_without_newer_message_changes", False),
    ("win::playlist::ownership_tests::saved_replacement_keeps_retired_reader_and_never_restores_old_cursor", False),
    ("win::playlist::ownership_tests::stop_and_close_revoke_prepared_success_and_shut_both_reader_lanes", False),
    ("win::playlist::ownership_tests::changed_source_speed_or_bank_refuses_prepared_playback_without_queue_commit", False),
    ("win::playlist::ownership_tests::queue_idle_playing_and_paused_stop_keeps_actual_output_until_join", False),
    ("win::playlist::ownership_tests::queue_late_output_error_and_panic_survive_retirement_once", False),
    ("win::playlist::native_tests::prepared_queue_never_starts_before_the_current_stop_focus_or_close_message", True),
    ("win::playlist::native_tests::library_close_keeps_reader_and_output_until_join_and_blocks_competing_start", True),
    ("win::playlist::native_tests::teardown_failure_cancels_automatic_next_but_preserves_new_explicit_request", True),
    ("win::playlist::native_tests::terminal_diagnostics_join_queue_owner_before_recording_its_final_fault", True),
    ("win::shortcuts::navigation::tests::quiet_notes_roundtrip_preserves_query_document_cursor_and_original_focus", True),
    ("win::shortcuts::navigation::tests::dirty_or_changed_result_refuses_navigation_without_losing_editor", True),
    ("win::shortcuts::navigation::tests::reopened_source_or_explicit_departure_cannot_restore_a_stale_search", True),
    ("win::shortcuts::navigation::tests::learning_back_returns_the_exact_search_without_starting_a_lesson", True),
    ("win::shortcuts::navigation::tests::native_modal_owner_blocks_open_and_return_until_its_outer_drain", True),
    ("win::shortcuts::navigation::tests::tracks_back_returns_directly_to_its_retained_search", True),
    ("win::shortcuts::navigation::tests::import_settings_and_legacy_return_through_their_existing_back_routes", True),
    ("win::shortcuts::navigation::tests::new_tool_destinations_refuse_dirty_bindings_and_changed_results", True),
    ("win::shortcuts::navigation::tests::notification_windows_keep_the_exact_search_without_applying_preferences", True),
)
SOURCE_ROOTS = (
    "rust/crates", "rust/vendor", "rust/fixtures", "rust/Cargo.toml", "rust/Cargo.lock",
    "rust/rust-toolchain.toml", "rust/.cargo/config.toml", "Release3187Upgrade/Current/signed.rs",
    "rust/progress/M1-legacy31/fixtures", "rust/progress/studio-3187-20261219-j/native/draft-bridge-v2",
    "rust/baseline/tools/c6_native_lifetimes.py",
    "rust/baseline/tools/test_c6_native_lifetimes.py",
    ".github/workflows/pianino-r2-personal-assist.yml",
    ".github/workflows/pianino-c9.yml",
)


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(data):
    return sha256(data).hexdigest()


def exact_pass(name, code, output):
    """Read libtest's actual named case and terminal result independently."""
    require(type(code) is int and code == 0, "native test process failed: " + name)
    require(len(re.findall(r"^running 1 test\s*$", output, re.M)) == 1,
            "native filter did not select exactly one test: " + name)
    require(re.search(r"^test " + re.escape(name) + r" \.\.\. (?:.*\n)*?ok\s*$", output, re.M)
            or re.search(r"^test " + re.escape(name) + r" \.\.\. ok\s*$", output, re.M),
            "selected native case did not pass: " + name)
    results = re.findall(
        r"^test result: (\w+)\. (\d+) passed; (\d+) failed; (\d+) ignored;", output, re.M)
    require(results == [("ok", "1", "0", "0")], "native terminal counts differ: " + name)


def retained_file(root, row, expected, limit):
    require(row.get("file") == expected, "native retained path differs")
    path = root / expected
    require(path.is_file() and not path.is_symlink() and path.stat().st_size <= limit,
            "native retained file is missing, linked or too large")
    raw = path.read_bytes()
    require(type(row.get("bytes")) is int and row["bytes"] == len(raw)
            and row.get("sha256") == digest(raw), "native retained bytes differ")
    return raw


def verify(root, commit):
    """Read isolated Windows case output on either OS without executing a PE."""
    root = Path(root)
    path = root / "readback.json"
    require(path.is_file() and not path.is_symlink() and 0 < path.stat().st_size <= 32*1024*1024,
            "native lifecycle report is missing or unbounded")
    proof = json.loads(path.read_bytes())
    require(proof.get("schema") == SCHEMA and proof.get("commit") == commit
            and proof.get("completed") is True and proof.get("passed") is True
            and proof.get("errors") == [] and str(proof.get("platform", "")).startswith("Windows"),
            "native lifecycle execution did not complete successfully on Windows")
    require(proof.get("sources") == source_binding(commit)
            and proof.get("tree") == subprocess.check_output(
                ["git", "rev-parse", commit + "^{tree}"], cwd=ROOT, text=True).strip(),
            "native lifecycle exact sources differ")
    require(all(proof.get(key) is False for key in
            ("physical_input", "physical_sound", "owner_acceptance", "full_tz_accepted")),
            "native lifecycle overstates acceptance")
    binaries = proof.get("binaries", [])
    require(len(binaries) == 2, "native lifecycle binary inventory differs")
    for row, name in zip(binaries, ("pianino-neon-lifetimes.exe", "pianino-profile.exe")):
        raw = retained_file(root, row, "bin/" + name, 128*1024*1024)
        require(raw[:2] == b"MZ", "native lifecycle retained binary is not a PE")
    cases = proof.get("tests", [])
    require(len(cases) == len(CASES), "native lifecycle case inventory differs")
    for index, (row, (name, ignored)) in enumerate(zip(cases, CASES)):
        require(row.get("name") == name and row.get("ignored_selected") is ignored
                and row.get("passed") is True and "termination" not in row and "error" not in row
                and type(row.get("pid")) is int and row["pid"] > 0
                and type(row.get("seconds")) in (int, float) and math.isfinite(row["seconds"])
                and 0 <= row["seconds"] <= 120, "native lifecycle case was failed, skipped or timed out")
        raw = retained_file(root, row, f"case-{index + 1:02d}.log", 2*1024*1024)
        exact_pass(name, row.get("exit_code"), raw.decode("utf-8", errors="strict"))
    return dict(schema=SCHEMA, commit=commit, tree=proof["tree"], passed=True,
                native_cases=len(CASES), binaries=binaries, physical_input=False,
                physical_sound=False, owner_acceptance=False, full_tz_accepted=False)


def source_binding(commit):
    require(re.fullmatch(r"[0-9a-f]{40}", commit), "exact source commit required")
    head = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    require(head == commit, "build checkout differs from requested commit")
    dirty = subprocess.check_output(["git", "status", "--porcelain", "--untracked-files=no"], cwd=ROOT)
    require(not dirty, "tracked source differs from its commit")
    rows = subprocess.check_output(["git", "ls-tree", "-rz", commit, "--", *SOURCE_ROOTS], cwd=ROOT)
    bound = []
    for row in rows.split(b"\0"):
        if not row:
            continue
        header, encoded = row.split(b"\t", 1)
        mode, kind, oid = header.split()
        require(kind == b"blob" and mode in (b"100644", b"100755"), "non-file build input")
        name = encoded.decode("utf-8")
        file = ROOT / name
        require(file.is_file() and not file.is_symlink(), "missing native build input: " + name)
        raw = file.read_bytes()
        blob = subprocess.check_output(["git", "hash-object", "--stdin"], input=raw, cwd=ROOT).strip()
        require(blob == oid, "source bytes differ: " + name)
        bound.append(dict(path=name, git_blob=oid.decode(), bytes=len(raw), sha256=digest(raw)))
    require(bound, "empty native build binding")
    return bound


def run(root, commit):
    require(os.name == "nt", "actual Windows execution is required")
    root = Path(root).resolve()
    require(not root.exists(), "preserve previous native lifecycle observations")
    root.mkdir(parents=True)
    proof = dict(schema=SCHEMA, commit=commit, platform=platform.platform(),
                 completed=False, passed=False, tests=[], binaries=[], errors=[],
                 physical_input=False, physical_sound=False, owner_acceptance=False,
                 full_tz_accepted=False)
    started = time.monotonic()
    try:
        proof["tree"] = subprocess.check_output(
            ["git", "rev-parse", commit + "^{tree}"], cwd=ROOT, text=True).strip()
        proof["toolchain"] = subprocess.check_output(
            ["rustc", "-vV"], cwd=ROOT / "rust", text=True).strip()
        proof["sources"] = source_binding(commit)
        environment = os.environ.copy()
        environment.update(CARGO_INCREMENTAL="0", CARGO_PROFILE_TEST_DEBUG="0", CARGO_PROFILE_DEV_DEBUG="0")
        target = root.with_name(root.name + "-target")
        require(not target.exists(), "native build requires a fresh private target directory")
        environment["CARGO_TARGET_DIR"] = str(target)
        commands = (
            ("build-tests", ["cargo", "test", "--frozen", "--offline", "-p", "pianino-neon",
                             "--bin", "pianino-neon", "--no-run", "--message-format=json"]),
            ("build-companion", ["cargo", "build", "--frozen", "--offline", "-p", "pianino-neon",
                                 "--bin", "pianino-profile", "--message-format=json"]),
        )
        files = {}
        for label, command in commands:
            with (root / (label + ".jsonl")).open("xb") as out, (root / (label + ".stderr.log")).open("xb") as err:
                result = subprocess.run(command, cwd=ROOT / "rust", env=environment,
                                        stdout=out, stderr=err, timeout=900, check=False)
            require(result.returncode == 0, label + " failed")
            artifacts = [json.loads(line) for line in (root / (label + ".jsonl")).read_text("utf-8").splitlines() if line]
            expected = "pianino-neon" if label == "build-tests" else "pianino-profile"
            matches = [Path(row["executable"]) for row in artifacts
                       if row.get("reason") == "compiler-artifact" and row.get("executable")
                       and row.get("target", {}).get("name") == expected
                       and bool(row.get("profile", {}).get("test")) == (label == "build-tests")]
            require(len(matches) == 1, "exact native binary was not identified: " + label)
            files[label] = matches[0]
        binary = root / "bin"
        binary.mkdir()
        names = {"build-tests": "pianino-neon-lifetimes.exe", "build-companion": "pianino-profile.exe"}
        for label, file in files.items():
            output = binary / names[label]
            shutil.copyfile(file, output)
            raw = output.read_bytes()
            require(raw[:2] == b"MZ", "native PE executable required")
            proof["binaries"].append(dict(file="bin/" + output.name, bytes=len(raw), sha256=digest(raw)))
        executable = binary / names["build-tests"]
        for index, (name, ignored) in enumerate(CASES):
            command = [str(executable), "--exact", name, "--nocapture", "--test-threads=1"]
            if ignored:
                command.append("--ignored")
            output = root / (f"case-{index + 1:02d}.log")
            before = time.monotonic()
            termination = None
            with output.open("xb") as log:
                process = subprocess.Popen(command, cwd=binary, env=environment,
                                           stdin=subprocess.DEVNULL, stdout=log, stderr=subprocess.STDOUT)
                try:
                    code = process.wait(timeout=120)
                except subprocess.TimeoutExpired:
                    # Keep the parent handle alive while terminating this
                    # exact owned tree, including a timed-out fixture child.
                    try:
                        stopped = subprocess.run(["taskkill", "/PID", str(process.pid), "/T", "/F"],
                                                 stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                                 timeout=30, check=False)
                        termination_bytes, termination_code = stopped.stdout, stopped.returncode
                    except (OSError, subprocess.SubprocessError) as error:
                        termination_bytes = (type(error).__name__ + ": " + str(error)).encode("utf-8")
                        termination_code = None
                    finally:
                        if process.poll() is None:
                            process.kill()
                        process.wait(timeout=30)
                    termination_file = root / (f"case-{index + 1:02d}-termination.log")
                    termination_file.write_bytes(termination_bytes)
                    termination = dict(file=termination_file.name, exit_code=termination_code,
                                       bytes=len(termination_bytes), sha256=digest(termination_bytes))
                    code = None
            raw = output.read_bytes()
            case = dict(name=name, ignored_selected=ignored, file=output.name,
                        seconds=round(time.monotonic() - before, 3), exit_code=code, pid=process.pid,
                        bytes=len(raw), sha256=digest(raw), passed=False)
            if termination is not None:
                case["termination"] = termination
            try:
                exact_pass(name, code, raw.decode("utf-8", errors="replace"))
                case["passed"] = True
            except ValueError as error:
                case["error"] = str(error)
            proof["tests"].append(case)
        require(source_binding(commit) == proof["sources"], "build inputs changed during native execution")
        proof["completed"] = len(proof["tests"]) == len(CASES)
        proof["passed"] = proof["completed"] and all(case["passed"] for case in proof["tests"])
    except (ValueError, OSError, subprocess.SubprocessError) as error:
        proof["errors"].append(type(error).__name__ + ": " + str(error))
    finally:
        proof["seconds"] = round(time.monotonic() - started, 3)
        (root / "readback.json").write_text(json.dumps(proof, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(json.dumps({key: proof[key] for key in ("schema", "commit", "completed", "passed", "errors")}, ensure_ascii=False))
    return 0 if proof["passed"] else 1


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output")
    parser.add_argument("commit")
    parser.add_argument("--verify", action="store_true")
    parser.add_argument("--report", type=Path)
    options = parser.parse_args()
    if options.verify:
        result = verify(options.output, options.commit)
        raw = json.dumps(result, ensure_ascii=False, indent=2) + "\n"
        if options.report:
            with options.report.open("x", encoding="utf-8", newline="\n") as output:
                output.write(raw)
        print(raw, end="")
    else:
        raise SystemExit(run(options.output, options.commit))
