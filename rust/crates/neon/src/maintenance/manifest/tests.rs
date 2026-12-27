use super::*;

fn fixture() -> (CleanupPlan, CacheManifest) {
    let digest = Digest::parse(&"1".repeat(64)).unwrap();
    let page = CacheFile {
        category: CacheCategory::Pages,
        name: format!("{}.page.json", "2".repeat(64)),
        logical_bytes: 230,
        content_digest: Digest::parse(&"3".repeat(64)).unwrap(),
    };
    let cover = CacheFile {
        category: CacheCategory::Covers,
        name: format!("auto-{}-{}.image", "4".repeat(64), "5".repeat(16)),
        logical_bytes: 35,
        content_digest: Digest::parse(&"5".repeat(64)).unwrap(),
    };
    let plan = CleanupPlan {
        selection: Selection::PagesAndCovers,
        areas: vec![
            CacheUsage {
                category: CacheCategory::Pages,
                counts: Counts {
                    files: 1,
                    logical_bytes: 230,
                },
            },
            CacheUsage {
                category: CacheCategory::Covers,
                counts: Counts {
                    files: 1,
                    logical_bytes: 35,
                },
            },
        ],
        candidates: Counts {
            files: 2,
            logical_bytes: 265,
        },
        skipped: 4,
        digest,
    };
    (
        plan,
        CacheManifest {
            digest,
            files: vec![page, cover],
        },
    )
}

#[test]
fn exact_members_preserve_names_bytes_hashes_and_the_cleanup_plan() {
    let (plan, manifest) = fixture();
    let text = manifest.text(&plan).unwrap();
    assert_eq!(CacheManifest::parse(&plan, &text).unwrap(), manifest);
    assert!(text.contains(&format!("plan.sha256={}\n", plan.digest.hex())));
    assert_eq!(
        manifest.files[0].relative_path(),
        format!(
            "Cache/profiles/{}/catalog/{}.page.json",
            portable_cache_scope(),
            "2".repeat(64)
        )
    );
    assert_eq!(
        manifest.files[1].relative_path(),
        format!(
            "Cache/profiles/{}/covers/auto-{}-{}.image",
            portable_cache_scope(),
            "4".repeat(64),
            "5".repeat(16)
        )
    );
}

#[test]
fn manifest_rejects_other_plans_incomplete_members_and_reordered_or_duplicate_files() {
    let (mut plan, manifest) = fixture();
    let text = manifest.text(&plan).unwrap();
    plan.digest = Digest::parse(&"a".repeat(64)).unwrap();
    assert_eq!(
        CacheManifest::parse(&plan, &text),
        Err(ReportError::Inconsistent)
    );
    let (plan, manifest) = fixture();
    for edit in 0..5 {
        let mut changed = manifest.clone();
        match edit {
            0 => {
                changed.files.pop();
            }
            1 => changed.files.reverse(),
            2 => changed.files.push(changed.files[0].clone()),
            3 => changed.files[0].logical_bytes += 1,
            _ => changed.files[0].category = CacheCategory::Covers,
        }
        assert_eq!(changed.validate(&plan), Err(ReportError::Inconsistent));
    }
}

#[test]
fn manifest_never_accepts_paths_unknown_names_or_cover_hash_mismatches() {
    let (plan, manifest) = fixture();
    for name in [
        "../user.pianino".into(),
        "C:\\user.mid".into(),
        format!("{}.page.json", "A".repeat(64)),
        format!("{}.page.json/other", "2".repeat(64)),
    ] {
        let mut changed = manifest.clone();
        changed.files[0].name = name;
        assert_eq!(changed.validate(&plan), Err(ReportError::Inconsistent));
    }
    let mut changed = manifest.clone();
    changed.files[1].content_digest = plan.digest;
    assert_eq!(changed.validate(&plan), Err(ReportError::Inconsistent));
    let text = manifest.text(&plan).unwrap();
    for text in [
        text.replace("profile=", "profile=x"),
        text.replace(";logical-bytes=230", ";logical-bytes=0230"),
        text.replace(";name=", ";name=../"),
        text.replace("writes=none", "writes=some"),
        format!("{text}extra=true\n"),
    ] {
        assert!(CacheManifest::parse(&plan, &text).is_err());
    }
}

#[test]
fn version_two_frame_binds_nested_reports_and_rejects_length_or_version_confusion() {
    let (plan, manifest) = fixture();
    let usage = "PIANINO-STORAGE-USAGE-1\ncategory=catalog-cache;files=1;logical-bytes=230\ncategory=cover-cache;files=1;logical-bytes=35\ntotal.files=2\ntotal.logical-bytes=265\nskipped.links=0\nskipped.unavailable=0\nlimited=false\ncomplete=true\nallocation=not-measured\nsnapshot=non-atomic\nwrites=none\n";
    let plan_text = format!(
        "PIANINO-PORTABLE-CACHE-PLAN-1\ncategory=pages;files=1;logical-bytes=230\ncategory=covers;files=1;logical-bytes=35\neligible.files=2\neligible.logical-bytes=265\nskipped.files-or-entries=4\nplan.sha256={}\nscope=legacy-portable-default\nallocation=not-measured\nwrites=none\noffline-cache-may-need-redownload=true\n",
        plan.digest.hex()
    );
    let wire = StorageReviewV2::frame(
        plan.selection,
        usage,
        &plan_text,
        &manifest.text(&plan).unwrap(),
    )
    .unwrap();
    let parsed = StorageReviewV2::parse(plan.selection, &wire).unwrap();
    assert_eq!(parsed.plan, plan);
    assert_eq!(parsed.manifest, manifest);
    assert!(StorageReview::parse(plan.selection, &wire).is_err());
    for value in [
        wire.replace("REVIEW-2", "REVIEW-1"),
        wire.replace("usage.bytes=", "usage.bytes=0"),
        format!("{wire}x"),
        wire[..wire.len() - 1].into(),
    ] {
        assert!(StorageReviewV2::parse(plan.selection, &value).is_err());
    }
    assert!(StorageReviewV2::parse(Selection::Pages, &wire).is_err());
    assert_eq!(
        CacheManifest::parse(&plan, &"x".repeat(MANIFEST_LIMIT + 1)),
        Err(ReportError::TooLarge)
    );
}

#[test]
fn maximum_complete_manifest_fits_bounded_output_without_v1_truncation() {
    let (mut plan, mut manifest) = fixture();
    plan.selection = Selection::Pages;
    plan.candidates = Counts {
        files: CACHE_ENTRIES,
        logical_bytes: CACHE_ENTRIES,
    };
    plan.skipped = 0;
    plan.areas = vec![CacheUsage {
        category: CacheCategory::Pages,
        counts: plan.candidates,
    }];
    manifest.files = (0..CACHE_ENTRIES)
        .map(|n| CacheFile {
            category: CacheCategory::Pages,
            name: format!("{n:064x}.page.json"),
            logical_bytes: 1,
            content_digest: plan.digest,
        })
        .collect();
    let wire = manifest.text(&plan).unwrap();
    assert!(wire.len() > REPORT_LIMIT && wire.len() < MANIFEST_LIMIT - 2 * REPORT_LIMIT);
    assert_eq!(CacheManifest::parse(&plan, &wire).unwrap(), manifest);
    manifest.files.push(manifest.files[0].clone());
    assert!(manifest.text(&plan).is_err());
}
