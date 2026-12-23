use super::*;

// Exact V1 companion wire samples, independent of the reader. The profile
// binary additionally checks the unchanged wire of a real storage scan.
const NATIVE_USAGE: &str = concat!(
    "PIANINO-STORAGE-USAGE-1\n",
    "category=diagnostics;files=2;logical-bytes=2000\n",
    "category=music;files=3;logical-bytes=34567\n",
    "category=settings;files=2;logical-bytes=500\n",
    "total.files=7\ntotal.logical-bytes=37067\n",
    "skipped.links=0\nskipped.unavailable=0\nlimited=false\ncomplete=true\n",
    "allocation=not-measured\nsnapshot=non-atomic\nwrites=none\n",
);
const LEGACY_USAGE: &str = concat!(
    "PIANINO-STORAGE-USAGE-1\n",
    "category=catalog-cache;files=32;logical-bytes=40960\n",
    "category=cover-cache;files=2;logical-bytes=1024\n",
    "category=models-runtime-protected;files=3;logical-bytes=15400\n",
    "category=music;files=5;logical-bytes=40000\n",
    "category=other-profile-protected;files=1;logical-bytes=27\n",
    "total.files=43\ntotal.logical-bytes=97411\n",
    "skipped.links=1\nskipped.unavailable=2\nlimited=false\ncomplete=false\n",
    "allocation=not-measured\nsnapshot=non-atomic\nwrites=none\n",
);
const EMPTY_USAGE: &str = concat!(
    "PIANINO-STORAGE-USAGE-1\n",
    "total.files=0\ntotal.logical-bytes=0\n",
    "skipped.links=0\nskipped.unavailable=0\nlimited=false\ncomplete=true\n",
    "allocation=not-measured\nsnapshot=non-atomic\nwrites=none\n",
);
const PLAN: &str = concat!(
    "PIANINO-PORTABLE-CACHE-PLAN-1\n",
    "category=pages;files=3;logical-bytes=1536\n",
    "category=covers;files=2;logical-bytes=256\n",
    "eligible.files=5\neligible.logical-bytes=1792\nskipped.files-or-entries=7\n",
    "plan.sha256=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef\n",
    "scope=legacy-portable-default\nallocation=not-measured\nwrites=none\n",
    "offline-cache-may-need-redownload=true\n",
);
const FULL_RESULT: &str = concat!(
    "PIANINO-PORTABLE-CACHE-RESULT-1\n",
    "removed.files=5\nremoved.logical-bytes=1792\n",
    "skipped.preflight=7\npreflight.complete=true\nskipped.changed-or-in-use=0\n",
    "errors.files=0\nremaining.files=0\ncancelled=false\ninterrupted=false\n",
    "allocation=not-measured\nrecalculate=true\n",
);
const PARTIAL_RESULT: &str = concat!(
    "PIANINO-PORTABLE-CACHE-RESULT-1\n",
    "removed.files=1\nremoved.logical-bytes=512\n",
    "skipped.preflight=7\npreflight.complete=true\nskipped.changed-or-in-use=1\n",
    "errors.files=1\nremaining.files=2\ncancelled=true\ninterrupted=false\n",
    "allocation=not-measured\nrecalculate=true\n",
);
const PREFLIGHT_CANCELLED: &str = concat!(
    "PIANINO-PORTABLE-CACHE-RESULT-1\n",
    "removed.files=0\nremoved.logical-bytes=0\ncancelled=true\ninterrupted=false\n",
    "preflight.complete=false\nerrors.files=0\nallocation=not-measured\nrecalculate=true\n",
);

fn plan() -> CleanupPlan {
    CleanupPlan::parse(Selection::PagesAndCovers, PLAN).unwrap()
}

#[test]
fn exact_usage_samples_preserve_modes_categories_and_logical_units() {
    let native = Usage::parse(Mode::Native, NATIVE_USAGE).unwrap();
    assert_eq!(native.mode, Mode::Native);
    assert_eq!(
        native.total,
        Counts {
            files: 7,
            logical_bytes: 37067
        }
    );
    assert_eq!(
        native
            .categories
            .iter()
            .map(|r| r.category)
            .collect::<Vec<_>>(),
        [
            StorageCategory::Diagnostics,
            StorageCategory::Music,
            StorageCategory::Settings
        ]
    );
    assert!(native.complete && !native.limited);
    let old = Usage::parse(Mode::LegacyPortable, LEGACY_USAGE).unwrap();
    assert_eq!(
        old.total,
        Counts {
            files: 43,
            logical_bytes: 97411
        }
    );
    assert_eq!((old.skipped_links, old.skipped_unavailable), (1, 2));
    assert!(!old.complete && !old.limited);
    assert_eq!(
        old.categories[4].category,
        StorageCategory::OtherProfileProtected
    );
    assert!(Usage::parse(Mode::Native, LEGACY_USAGE).is_err());
    assert!(Usage::parse(Mode::LegacyPortable, NATIVE_USAGE).is_err());
    let mut names = std::collections::HashSet::new();
    for category in StorageCategory::ALL {
        assert!(names.insert(category.code()));
        assert!(!category.label().is_empty());
    }
    assert_eq!(Mode::Native.argument(), "native");
    assert_eq!(Mode::LegacyPortable.argument(), "legacy-app");
}

#[test]
fn empty_partial_and_limited_usage_are_not_confused_with_complete_scan() {
    let empty = Usage::parse(Mode::Native, EMPTY_USAGE).unwrap();
    assert!(empty.categories.is_empty() && empty.complete);
    assert_eq!(empty.total, Counts::ZERO);
    let limited = EMPTY_USAGE
        .replace("limited=false", "limited=true")
        .replace("complete=true", "complete=false");
    assert!(Usage::parse(Mode::Native, &limited).unwrap().limited);
    for (mode, bad) in [
        (
            Mode::Native,
            EMPTY_USAGE.replace("complete=true", "complete=false"),
        ),
        (
            Mode::Native,
            EMPTY_USAGE.replace("limited=false", "limited=true"),
        ),
        (
            Mode::Native,
            EMPTY_USAGE.replace("skipped.links=0", "skipped.links=1"),
        ),
        (
            Mode::Native,
            EMPTY_USAGE.replace("skipped.unavailable=0", "skipped.unavailable=1"),
        ),
        (
            Mode::LegacyPortable,
            LEGACY_USAGE.replace("complete=false", "complete=true"),
        ),
    ] {
        assert_eq!(Usage::parse(mode, &bad), Err(ReportError::Inconsistent));
    }
}

#[test]
fn usage_rejects_duplicate_unknown_reordered_and_forged_totals() {
    let row = "category=music;files=3;logical-bytes=34567\n";
    let duplicate = NATIVE_USAGE.replace(row, &format!("{row}{row}"));
    for bad in [
        duplicate,
        NATIVE_USAGE.replace("category=music", "category=arbitrary-private-name"),
        NATIVE_USAGE.replace("category=diagnostics", "category=versions"),
        NATIVE_USAGE.replace("total.files=7", "total.files=8"),
        NATIVE_USAGE.replace("total.logical-bytes=37067", "total.logical-bytes=37068"),
        NATIVE_USAGE.replace("category=settings;files=2", "category=settings;files=0"),
        NATIVE_USAGE.replace("total.files=7", "total.files=7\ntotal.files=7"),
        NATIVE_USAGE.replace("total.files=7", "total.files=100001"),
        NATIVE_USAGE.replace("skipped.links=0", "skipped.links=100001"),
    ] {
        assert!(Usage::parse(Mode::Native, &bad).is_err(), "accepted {bad}");
    }
}

#[test]
fn numbers_and_report_framing_are_canonical_and_bounded() {
    for value in [
        "+7",
        "07",
        "-7",
        "7.0",
        "7 ",
        " 7",
        "18446744073709551616",
        "NaN",
    ] {
        assert!(
            Usage::parse(
                Mode::Native,
                &NATIVE_USAGE.replace("total.files=7", &format!("total.files={value}"))
            )
            .is_err()
        );
    }
    let p = plan();
    for (text, kind) in [
        (NATIVE_USAGE, 0),
        (PLAN, 1),
        (FULL_RESULT, 2),
        (PREFLIGHT_CANCELLED, 2),
    ] {
        let accepts = |s: &str| match kind {
            0 => Usage::parse(Mode::Native, s).is_ok(),
            1 => CleanupPlan::parse(Selection::PagesAndCovers, s).is_ok(),
            _ => CleanupOutcome::parse(&p, s).is_ok(),
        };
        assert!(accepts(text));
        for bad in [
            format!("\u{feff}{text}"),
            format!(" {text}"),
            format!("{text}\n"),
            format!("{text}unknown=1\n"),
            text.replace('\n', "\r\n"),
            text.trim_end().to_owned(),
            text.replace("=0", "=0\0"),
            text.replace("allocation=not-measured", "allocation=measured"),
        ] {
            assert!(!accepts(&bad), "accepted {bad}");
        }
        // Every earlier complete-line prefix is still an incomplete receipt.
        for (at, byte) in text.bytes().enumerate().take(text.len() - 1) {
            if byte == b'\n' {
                assert!(!accepts(&text[..=at]));
            }
        }
    }
    assert_eq!(
        Usage::parse(Mode::Native, &"x".repeat(REPORT_LIMIT + 1)),
        Err(ReportError::TooLarge)
    );
    let overflow = NATIVE_USAGE.replace("logical-bytes=2000", "logical-bytes=18446744073709551615");
    assert!(Usage::parse(Mode::Native, &overflow).is_err());
}

#[test]
fn plan_matches_exact_requested_categories_and_digest_without_authorizing_other_data() {
    let p = plan();
    assert_eq!(p.selection, Selection::PagesAndCovers);
    assert_eq!(
        p.areas.iter().map(|r| r.category).collect::<Vec<_>>(),
        CacheCategory::ALL
    );
    assert_eq!(
        p.candidates,
        Counts {
            files: 5,
            logical_bytes: 1792
        }
    );
    assert_eq!(p.skipped, 7);
    assert_eq!(p.digest.hex(), "0123456789abcdef".repeat(4));
    assert_eq!(Selection::PagesAndCovers.argument(), "pages,covers");
    assert!(Selection::PagesAndCovers.contains(CacheCategory::Covers));
    assert!(!Selection::Pages.contains(CacheCategory::Covers));
    assert!(CleanupPlan::parse(Selection::Pages, PLAN).is_err());
    assert!(CleanupPlan::parse(Selection::Covers, PLAN).is_err());
    let pages = PLAN
        .replace("category=covers;files=2;logical-bytes=256\n", "")
        .replace("eligible.files=5", "eligible.files=3")
        .replace("eligible.logical-bytes=1792", "eligible.logical-bytes=1536");
    assert_eq!(
        CleanupPlan::parse(Selection::Pages, &pages)
            .unwrap()
            .areas
            .len(),
        1
    );
    let empty = pages
        .replace("files=3", "files=0")
        .replace("bytes=1536", "bytes=0");
    assert_eq!(
        CleanupPlan::parse(Selection::Pages, &empty)
            .unwrap()
            .candidates,
        Counts::ZERO
    );
}

#[test]
fn plan_rejects_unsafe_scope_partial_inventory_bounds_and_field_changes() {
    for bad in [
        PLAN.replace("scope=legacy-portable-default", "scope=native"),
        PLAN.replace("category=covers", "category=music"),
        PLAN.replace("category=covers", "category=pages"),
        PLAN.replace("eligible.files=5", "eligible.files=6"),
        PLAN.replace("eligible.logical-bytes=1792", "eligible.logical-bytes=1793"),
        PLAN.replace(
            "skipped.files-or-entries=7",
            "skipped.files-or-entries=4096",
        ),
        PLAN.replace("eligible.files=5", "eligible.files=4097"),
        PLAN.replace(
            "eligible.logical-bytes=1792",
            "eligible.logical-bytes=134217729",
        ),
        PLAN.replace("files=3;logical-bytes=1536", "files=3;logical-bytes=0"),
        PLAN.replace(
            "files=3;logical-bytes=1536",
            "files=3;logical-bytes=3145729",
        ),
        PLAN.replace("writes=none", "writes=allowed"),
        PLAN.replace(
            "offline-cache-may-need-redownload=true",
            "offline-cache-may-need-redownload=false",
        ),
        format!("{PLAN}path=../UserData/playlist\n"),
    ] {
        assert!(
            CleanupPlan::parse(Selection::PagesAndCovers, &bad).is_err(),
            "accepted {bad}"
        );
    }
    for invalid in [
        "a".repeat(63),
        "a".repeat(65),
        "A".repeat(64),
        "z".repeat(64),
        "x/".repeat(32),
    ] {
        assert!(Digest::parse(&invalid).is_err());
    }
}

#[test]
fn measured_receipts_preserve_success_skips_failures_and_interruption_separately() {
    let p = plan();
    let CleanupOutcome::Measured(full) = CleanupOutcome::parse(&p, FULL_RESULT).unwrap() else {
        panic!()
    };
    assert_eq!(full.removed, p.candidates);
    assert_eq!(
        (
            full.failures,
            full.remaining,
            full.skipped_changed_or_in_use
        ),
        (0, 0, 0)
    );
    assert!(!full.cancelled && !full.interrupted);
    let CleanupOutcome::Measured(partial) = CleanupOutcome::parse(&p, PARTIAL_RESULT).unwrap()
    else {
        panic!()
    };
    assert_eq!(
        partial.removed,
        Counts {
            files: 1,
            logical_bytes: 512
        }
    );
    assert_eq!(
        (
            partial.skipped_preflight,
            partial.skipped_changed_or_in_use,
            partial.failures,
            partial.remaining
        ),
        (7, 1, 1, 2)
    );
    assert!(partial.cancelled && !partial.interrupted);
    let interrupted = PARTIAL_RESULT
        .replace("cancelled=true", "cancelled=false")
        .replace("interrupted=false", "interrupted=true");
    let CleanupOutcome::Measured(value) = CleanupOutcome::parse(&p, &interrupted).unwrap() else {
        panic!()
    };
    assert!(value.interrupted && !value.cancelled);
    let finished_with_errors = PARTIAL_RESULT
        .replace("remaining.files=2", "remaining.files=0")
        .replace("errors.files=1", "errors.files=3")
        .replace("cancelled=true", "cancelled=false");
    let CleanupOutcome::Measured(value) = CleanupOutcome::parse(&p, &finished_with_errors).unwrap()
    else {
        panic!()
    };
    assert_eq!(value.failures, 3);
    assert!(!value.cancelled && value.remaining == 0);
}

#[test]
fn preflight_cancelled_does_not_invent_an_execution_or_remaining_count() {
    assert_eq!(
        CleanupOutcome::parse(&plan(), PREFLIGHT_CANCELLED).unwrap(),
        CleanupOutcome::PreflightCancelled
    );
    for bad in [
        PREFLIGHT_CANCELLED.replace("removed.files=0", "removed.files=1"),
        PREFLIGHT_CANCELLED.replace("removed.logical-bytes=0", "removed.logical-bytes=512"),
        PREFLIGHT_CANCELLED.replace("cancelled=true", "cancelled=false"),
        PREFLIGHT_CANCELLED.replace("interrupted=false", "interrupted=true"),
        PREFLIGHT_CANCELLED.replace("errors.files=0", "errors.files=1"),
        PREFLIGHT_CANCELLED.replace("preflight.complete=false", "preflight.complete=true"),
        PREFLIGHT_CANCELLED.replace("recalculate=true", "recalculate=false"),
        format!("{PREFLIGHT_CANCELLED}remaining.files=0\n"),
    ] {
        assert!(CleanupOutcome::parse(&plan(), &bad).is_err());
    }
}

#[test]
fn execution_accounting_rejects_stale_counts_and_forged_partial_success() {
    let p = plan();
    for bad in [
        FULL_RESULT.replace("removed.files=5", "removed.files=6"),
        FULL_RESULT.replace("removed.files=5", "removed.files=4"),
        FULL_RESULT.replace("removed.logical-bytes=1792", "removed.logical-bytes=1791"),
        FULL_RESULT.replace("removed.logical-bytes=1792", "removed.logical-bytes=1793"),
        FULL_RESULT.replace("skipped.preflight=7", "skipped.preflight=8"),
        FULL_RESULT.replace("preflight.complete=true", "preflight.complete=false"),
        FULL_RESULT.replace("cancelled=false", "cancelled=true"),
        FULL_RESULT.replace("interrupted=false", "interrupted=true"),
        PARTIAL_RESULT.replace("interrupted=false", "interrupted=true"),
        PARTIAL_RESULT.replace("cancelled=true", "cancelled=false"),
        PARTIAL_RESULT.replace("remaining.files=2", "remaining.files=1"),
        PARTIAL_RESULT.replace("removed.logical-bytes=512", "removed.logical-bytes=1792"),
        PARTIAL_RESULT.replace("removed.logical-bytes=512", "removed.logical-bytes=0"),
        PARTIAL_RESULT.replace("errors.files=1", "errors.files=1\nerrors.files=1"),
    ] {
        assert!(CleanupOutcome::parse(&p, &bad).is_err(), "accepted {bad}");
    }
    let next = PLAN
        .replace("files=3;logical-bytes=1536", "files=4;logical-bytes=2048")
        .replace("eligible.files=5", "eligible.files=6")
        .replace("eligible.logical-bytes=1792", "eligible.logical-bytes=2304");
    let next = CleanupPlan::parse(Selection::PagesAndCovers, &next).unwrap();
    assert!(CleanupOutcome::parse(&next, FULL_RESULT).is_err());
    // Equal totals alone cannot identify a job: matching its captured root,
    // generation and plan SHA belongs to the UI's immutable completion guard.
}

#[test]
fn partial_execution_bytes_must_fit_the_selected_category_aggregates() {
    let pages = PLAN
        .replace("category=covers;files=2;logical-bytes=256\n", "")
        .replace(
            "files=3;logical-bytes=1536",
            "files=3;logical-bytes=3145728",
        )
        .replace("eligible.files=5", "eligible.files=3")
        .replace(
            "eligible.logical-bytes=1792",
            "eligible.logical-bytes=3145728",
        );
    let pages = CleanupPlan::parse(Selection::Pages, &pages).unwrap();
    // Three pages at the total size cap must each be exactly one MiB.
    let cancelled = FULL_RESULT
        .replace("removed.files=5", "removed.files=1")
        .replace(
            "removed.logical-bytes=1792",
            "removed.logical-bytes=1048576",
        )
        .replace("remaining.files=0", "remaining.files=2")
        .replace("cancelled=false", "cancelled=true");
    assert!(CleanupOutcome::parse(&pages, &cancelled).is_ok());
    for impossible in [1048575, 1048577] {
        assert!(
            CleanupOutcome::parse(
                &pages,
                &cancelled.replace(
                    "removed.logical-bytes=1048576",
                    &format!("removed.logical-bytes={impossible}")
                )
            )
            .is_err()
        );
    }
    // One file cannot consume more bytes than either selected category has,
    // even if the combined total and aggregate remaining count would fit.
    assert!(
        CleanupOutcome::parse(
            &plan(),
            &PARTIAL_RESULT.replace("removed.logical-bytes=512", "removed.logical-bytes=1600")
        )
        .is_err()
    );
}

#[test]
fn refusal_and_diagnostic_text_never_become_a_zero_removal_success() {
    let p = plan();
    for text in [
        "",
        "Стенд переключения: План очистки изменился. Ничего не удалено.\n",
        "Стенд переключения: Запись в прежний кэш поддерживается только Windows.\n",
        "error=access-denied\n",
        "PIANINO-PORTABLE-CACHE-RESULT-1\nremoved.files=0\n",
    ] {
        assert!(Usage::parse(Mode::Native, text).is_err());
        assert!(CleanupPlan::parse(Selection::PagesAndCovers, text).is_err());
        assert!(CleanupOutcome::parse(&p, text).is_err());
    }
    assert!(CleanupOutcome::parse(&p, &format!("{FULL_RESULT}error=write-failed\n")).is_err());
}

#[test]
fn combined_storage_review_requires_both_complete_canonical_reports() {
    let selection = Selection::PagesAndCovers;
    let wire = StorageReview::frame(selection, LEGACY_USAGE, PLAN).unwrap();
    let review = StorageReview::parse(selection, &wire).unwrap();
    assert_eq!(
        review.usage,
        Usage::parse(Mode::LegacyPortable, LEGACY_USAGE).unwrap()
    );
    assert_eq!(review.plan, plan());
    assert!(StorageReview::parse(Selection::Pages, &wire).is_err());
    assert!(StorageReview::frame(selection, NATIVE_USAGE, PLAN).is_err());
    assert!(StorageReview::frame(selection, LEGACY_USAGE, "bad").is_err());
    for end in 0..wire.len() {
        assert!(StorageReview::parse(selection, &wire[..end]).is_err());
    }
    for bad in [
        format!("{wire}\n"),
        wire.replace("usage.bytes=", "usage.bytes=0"),
        wire.replace("plan.bytes=", "plan.bytes=+"),
        wire.replace("plan.bytes=", "unknown.bytes="),
        wire.replace("writes=none", "writes=delete"),
        wire.replace("total.files=43", "total.files=44"),
        wire.replace("eligible.files=5", "eligible.files=6"),
        wire.replace("scope=legacy-portable-default", "scope=other-profile"),
        wire.replace("PIANINO-STORAGE-REVIEW-1", "PIANINO-STORAGE-REVIEW-2"),
        wire.replace("complete=false", "complete=true"),
        wire.replace("category=catalog-cache", "category=private-name"),
    ] {
        assert!(
            StorageReview::parse(selection, &bad).is_err(),
            "accepted {bad}"
        );
    }
    assert_eq!(
        StorageReview::parse(selection, &"x".repeat(REPORT_LIMIT + 1)),
        Err(ReportError::TooLarge)
    );
}
