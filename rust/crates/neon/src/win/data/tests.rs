use super::*;
use pianino_neon::maintenance::{
    CacheFile, CacheManifest, CacheUsage, Digest, Execution, StorageCategory, StorageUsage,
};
use std::sync::Arc;

pub(crate) fn fixture(mode: Mode, stage: Stage) -> Panel {
    let mut panel = Panel::default();
    panel
        .choose(
            mode,
            PathBuf::from(format!(
                r"C:\Проверка\{}\Прежняя установка",
                "Длинная папка данных ".repeat(9)
            )),
        )
        .unwrap();
    let categories = [
        StorageCategory::Music,
        StorageCategory::Models,
        StorageCategory::Recordings,
        StorageCategory::Results,
        StorageCategory::Exports,
        StorageCategory::Diagnostics,
        StorageCategory::UnknownProtected,
    ];
    panel.usage = Some(Usage {
        mode,
        categories: categories
            .into_iter()
            .map(|category| StorageUsage {
                category,
                counts: Counts {
                    files: 5,
                    logical_bytes: 123_456,
                },
            })
            .collect(),
        total: Counts {
            files: 35,
            logical_bytes: 864_192,
        },
        skipped_links: 0,
        skipped_unavailable: 0,
        limited: false,
        complete: true,
    });
    panel.note = "Обзор готов; сведения относятся к последнему расчёту.".into();
    if mode == Mode::LegacyPortable {
        panel.selected = [true; 2];
        let scope = panel.scope().unwrap();
        panel.reviewed = Some(Reviewed {
            identity: scope.root.clone(),
            scope,
            plan: CleanupPlan {
                selection: Selection::PagesAndCovers,
                areas: vec![
                    CacheUsage {
                        category: CacheCategory::Pages,
                        counts: Counts {
                            files: 2,
                            logical_bytes: 1024,
                        },
                    },
                    CacheUsage {
                        category: CacheCategory::Covers,
                        counts: Counts {
                            files: 1,
                            logical_bytes: 1026,
                        },
                    },
                ],
                candidates: Counts {
                    files: 3,
                    logical_bytes: 2050,
                },
                skipped: 3,
                digest: Digest::parse(&"1".repeat(64)).unwrap(),
            },
            manifest: Arc::new(CacheManifest {
                digest: Digest::parse(&"1".repeat(64)).unwrap(),
                files: vec![
                    CacheFile {
                        category: CacheCategory::Pages,
                        name: format!("{}.page.json", "2".repeat(64)),
                        logical_bytes: 512,
                        content_digest: Digest::parse(&"3".repeat(64)).unwrap(),
                    },
                    CacheFile {
                        category: CacheCategory::Pages,
                        name: format!("{}.page.json", "3".repeat(64)),
                        logical_bytes: 512,
                        content_digest: Digest::parse(&"4".repeat(64)).unwrap(),
                    },
                    CacheFile {
                        category: CacheCategory::Covers,
                        name: format!("auto-{}-{}.image", "4".repeat(64), "5".repeat(16)),
                        logical_bytes: 1026,
                        content_digest: Digest::parse(&"5".repeat(64)).unwrap(),
                    },
                ],
            }),
        });
    }
    panel.stage = stage;
    match stage {
        Stage::Confirm => panel.begin_confirmation().unwrap(),
        Stage::Result => {
            panel.reviewed = None;
            panel.usage = None;
            panel.outcome = Some(CleanupOutcome::Measured(Execution {
                removed: Counts {
                    files: 1,
                    logical_bytes: 512,
                },
                skipped_preflight: 3,
                skipped_changed_or_in_use: 0,
                failures: 1,
                remaining: 1,
                cancelled: true,
                interrupted: false,
            }));
        }
        Stage::Error => panel.fail(format!(
            "Результат очистки не подтверждён. Пересчитайте область. {}",
            "Изменились файлы выбранной области; модуль отказал в применении старого плана. "
                .repeat(3)
        )),
        _ => {}
    }
    panel
}

#[test]
fn explicit_scope_and_selection_never_authorize_native_or_unselected_cleanup() {
    let mut panel = Panel::default();
    assert_eq!(panel.mode, None);
    assert_eq!(panel.selected, [false; 2]);
    assert!(!panel.enabled(Hit::Primary, 3));
    assert!(!panel.enabled(Hit::Confirm, 3));
    assert!(panel.consume_confirmation().is_err());
    panel
        .choose(Mode::LegacyPortable, PathBuf::from(r"C:\Fixtures\App"))
        .unwrap();
    assert_eq!(panel.selection(), None);
    assert!(panel.begin_confirmation().is_err());
    panel.toggle(0).unwrap();
    assert_eq!(panel.selection(), Some(Selection::Pages));
    panel
        .choose(Mode::Native, PathBuf::from(r"C:\Fixtures\NeonPreview"))
        .unwrap();
    assert_eq!(panel.selected, [false; 2]);
    panel.toggle(0).unwrap();
    assert_eq!(panel.selection(), None);
    assert!(panel.consume_confirmation().is_err());
    assert!(panel.rows().iter().all(|row| row.category.is_none()));
}

#[test]
fn separate_confirmation_defaults_to_cancel_and_consumes_the_plan_once() {
    let mut panel = fixture(Mode::LegacyPortable, Stage::Review);
    let digest = panel.plan().unwrap().digest;
    panel.begin_confirmation().unwrap();
    assert_eq!(panel.stage, Stage::Confirm);
    assert_eq!(panel.focus, Hit::Cancel);
    assert!(!panel.enabled(Hit::Primary, 3));
    assert!(panel.enabled(Hit::Confirm, 3));
    panel.cancel_confirmation();
    assert_eq!(panel.stage, Stage::Review);
    assert_eq!(panel.plan().unwrap().digest, digest);
    assert!(panel.outcome.is_none());
    panel.begin_confirmation().unwrap();
    let Request::Apply(request) = panel.consume_confirmation().unwrap() else {
        panic!("writer required");
    };
    assert_eq!(request.plan.digest, digest);
    assert_eq!(request.scope, panel.scope().unwrap());
    assert!(panel.plan().is_none());
    assert!(panel.usage.is_none());
    assert!(!panel.enabled(Hit::Confirm, 3));
    assert!(panel.consume_confirmation().is_err());
}

#[test]
fn consent_cannot_revive_across_cancel_reconfirm_recalculation_or_another_visit() {
    let mut panel = fixture(Mode::LegacyPortable, Stage::Confirm);
    let original = panel.access(Hit::Confirm);
    assert!(panel.accepts_access(&original));
    panel.cancel_confirmation();
    panel.begin_confirmation().unwrap();
    assert!(!panel.accepts_access(&original));
    let second = panel.access(Hit::Confirm);
    let reviewed = panel.reviewed.clone().unwrap();
    panel.invalidate_plan().unwrap();
    let scope = panel.scope().unwrap();
    assert_ne!(scope, reviewed.scope);
    assert!(!panel.accepts_access(&second));
    assert!(panel.consume_confirmation().is_err());
    // A new panel with exactly equal source, counts and digest owns no prior consent.
    let other = fixture(Mode::LegacyPortable, Stage::Confirm);
    assert!(!other.accepts_access(&second));
}

#[test]
fn manifest_mismatch_blocks_confirmation_even_when_aggregates_and_scope_match() {
    let mut panel = fixture(Mode::LegacyPortable, Stage::Confirm);
    Arc::make_mut(&mut panel.reviewed.as_mut().unwrap().manifest)
        .files
        .swap(0, 1);
    assert!(!panel.enabled(Hit::Confirm, 3));
    assert!(panel.consume_confirmation().is_err());
    let mut panel = fixture(Mode::LegacyPortable, Stage::Review);
    let mut reviewed = panel.reviewed.take().unwrap();
    Arc::make_mut(&mut reviewed.manifest).digest = Digest::parse(&"a".repeat(64)).unwrap();
    panel.accept(Finished {
        request: Request::Inspect(reviewed.scope.clone()),
        reply: Ok(Reply::Inspected {
            usage: panel.usage.clone().unwrap(),
            reviewed: Some(reviewed),
        }),
    });
    assert_eq!(panel.stage(), Stage::Error);
    assert!(panel.plan().is_none());
}

#[test]
fn manifest_search_and_row_authority_never_retarget_a_different_file_or_category() {
    let mut panel = fixture(Mode::LegacyPortable, Stage::Review);
    let category = panel.access(Hit::Row(1));
    assert!(panel.accessible_query("каталога"));
    assert!(!panel.accepts_access(&category));
    assert_eq!(panel.rows()[0].category, Some(0));
    panel.begin_confirmation().unwrap();
    let confirm = panel.access(Hit::Confirm);
    assert_eq!(panel.rows().len(), 3);
    let file = panel.access(Hit::Row(0));
    assert!(panel.accessible_query(&"3".repeat(64)));
    assert_eq!(panel.rows().len(), 1);
    assert_eq!(panel.rows()[0].file, Some(1));
    assert!(!panel.accepts_access(&file));
    assert!(panel.accepts_access(&confirm));
    let detail = panel.manifest_file_detail(1).unwrap();
    assert!(detail.contains(&format!("{}.page.json", "3".repeat(64))));
    assert!(detail.contains("Логические байты: 512"));
    assert!(detail.contains(&panel.plan().unwrap().digest.hex()));
    assert!(!panel.accessible_query(&"x".repeat(81)));
    assert!(!panel.accessible_query("bad\nquery"));
}

#[test]
fn root_and_category_changes_invalidate_review_and_reject_late_results() {
    let mut panel = fixture(Mode::LegacyPortable, Stage::Review);
    let original = panel.reviewed.clone().unwrap();
    panel.begin_confirmation().unwrap();
    panel.toggle(1).unwrap();
    assert!(panel.plan().is_none());
    assert_eq!(panel.stage, Stage::Idle);
    assert_ne!(panel.scope(), Some(original.scope.clone()));
    panel.accept(Finished {
        request: Request::Inspect(original.scope.clone()),
        reply: Ok(Reply::Inspected {
            usage: fixture(Mode::LegacyPortable, Stage::Idle).usage.unwrap(),
            reviewed: Some(original),
        }),
    });
    assert_eq!(panel.stage, Stage::Error);
    assert!(panel.usage.is_none() && panel.plan().is_none() && panel.outcome.is_none());
    panel
        .choose(
            Mode::LegacyPortable,
            PathBuf::from(r"C:\Other installation"),
        )
        .unwrap();
    assert_eq!(panel.selected, [false; 2]);
    assert!(panel.plan().is_none());
}

#[test]
fn search_keeps_utf16_pairs_and_view_navigation_does_not_authorize_a_plan() {
    let mut panel = fixture(Mode::LegacyPortable, Stage::Review);
    let scope = panel.scope();
    let digest = panel.plan().unwrap().digest;
    panel.focus = Hit::Search;
    for unit in "ОБЛОЖКИ".encode_utf16() {
        panel.edit_unit(unit);
    }
    assert_eq!(panel.rows().len(), 1);
    assert_eq!(panel.rows()[0].category, Some(1));
    for _ in 0..7 {
        panel.edit_unit(8);
    }
    for unit in "Я🎹".encode_utf16() {
        panel.edit_unit(unit);
    }
    assert_eq!(panel.query, "Я🎹");
    panel.edit_unit(8);
    assert_eq!(panel.query, "Я");
    panel.query.clear();
    panel.focus = Hit::List;
    panel.move_cursor(100, 3);
    assert!(panel.scroll > 0);
    assert!(panel.cursor >= panel.scroll && panel.cursor < panel.scroll + 3);
    panel.scroll_by(-100, 3);
    assert_eq!(panel.scroll, 0);
    assert_eq!(panel.scope(), scope);
    assert_eq!(panel.plan().unwrap().digest, digest);
    assert!(!panel.enabled(Hit::Confirm, 3));
    panel.focus = Hit::Search;
    for _ in 0..200 {
        panel.edit_unit('Я' as u16);
    }
    assert_eq!(panel.query.chars().count(), 80);
}

#[test]
fn measured_partial_and_cancelled_results_keep_each_count_and_unknown_values() {
    let mut panel = fixture(Mode::LegacyPortable, Stage::Result);
    let (title, lines, _) = panel.report();
    assert_eq!(title, "Очистка отменена");
    assert!(lines.iter().any(|line| line.contains("Ошибок: 1")));
    assert!(
        lines
            .iter()
            .any(|line| line.contains("Осталось из плана: 1"))
    );
    assert_eq!(interaction::panel_metric(&panel, 18), 1);
    assert_eq!(interaction::panel_metric(&panel, 19), 512);
    assert_eq!(interaction::panel_metric(&panel, 20), 3);
    assert_eq!(interaction::panel_metric(&panel, 22), 1);
    assert_eq!(interaction::panel_metric(&panel, 24), 1);
    panel.outcome = Some(CleanupOutcome::PreflightCancelled);
    assert_eq!(interaction::panel_metric(&panel, 18), 0);
    assert_eq!(interaction::panel_metric(&panel, 20), -1);
    assert_eq!(interaction::panel_metric(&panel, 23), -1);
    assert!(panel.report().1.join(" ").contains("не измерены"));
    panel.fail("private path and helper stderr must stay inline".into());
    assert_eq!(interaction::panel_metric(&panel, 17), 0);
    assert_eq!(interaction::panel_metric(&panel, 18), -1);
    let event = panel.completion_event(true).unwrap();
    assert_eq!(
        event.category,
        pianino_neon::notifications::Category::Errors
    );
    assert!(!event.message.contains("private"));
    assert!(event.action.is_none());
}
