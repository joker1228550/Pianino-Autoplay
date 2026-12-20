use super::*;

fn plan() -> Plan {
    Plan {
        base_plan: [1; 32],
        revision: [2; 32],
        selections: vec![Selection {
            archive: [3; 32],
            origin: "previous".into(),
            member: "primary.pianino".into(),
            bytes: 81,
            project: [4; 32],
        }],
    }
}

#[test]
fn canonical_plan_binds_order_origin_and_distinct_archive_identity() {
    let mut proposal = plan();
    let mut same_music = proposal.selections[0].clone();
    same_music.archive = [5; 32];
    same_music.origin = "history:primary:00000000000000000000000000000001".into();
    proposal.selections.push(same_music);
    let bytes = proposal.encode().unwrap();
    assert_eq!(
        Plan::parse_report(std::str::from_utf8(&bytes).unwrap()).unwrap(),
        proposal
    );
    let digest = proposal.digest();
    proposal.selections.swap(0, 1);
    assert_ne!(proposal.digest(), digest);
    assert_eq!(proposal.total_bytes(), 162);
    assert_eq!(proposal.archive_count(), 2);
}

#[test]
fn duplicated_pair_paths_future_actions_and_noncanonical_bytes_refuse() {
    let proposal = plan();
    let report = String::from_utf8(proposal.encode().unwrap()).unwrap();
    for changed in [
        report.replace('\n', "\r\n"),
        report.replace("primary.pianino", "../primary.pianino"),
        report.replace(";81;", ";081;"),
        report.replace("activation=explicit", "activation=automatic"),
        format!("{report}command=start\n"),
        report.trim_end().into(),
    ] {
        assert!(Plan::parse_report(&changed).is_err());
    }
    let mut duplicate = proposal.clone();
    duplicate.selections.push(duplicate.selections[0].clone());
    assert!(duplicate.encode().is_err());
    let mut empty = proposal;
    empty.selections.clear();
    assert!(empty.encode().is_err());
}

#[test]
fn plan_bounds_are_enforced_before_publication() {
    let mut proposal = plan();
    for byte in 4..=11 {
        let mut selection = proposal.selections[0].clone();
        selection.archive = [byte; 32];
        proposal.selections.push(selection);
    }
    assert!(proposal.encode().is_err());
    let mut proposal = plan();
    proposal.selections[0].bytes = MAX_SELECTED_BYTES + 1;
    assert!(proposal.encode().is_err());
    let mut proposal = plan();
    let mut conflict = proposal.selections[0].clone();
    conflict.member = "backup.pianino".into();
    conflict.origin = "history:backup:00000000000000000000000000000001".into();
    proposal.selections.push(conflict);
    assert!(proposal.encode().is_err());
}

#[test]
fn session_is_path_free_and_separates_initial_identity_from_live_state() {
    let plan = plan();
    let applied = sha256(&plan.applied_manifest([5; 32]).unwrap());
    let session = SessionReceipt {
        plan,
        native: [5; 32],
        applied,
    };
    let report = String::from_utf8(session.encode().unwrap()).unwrap();
    assert_eq!(SessionReceipt::parse_report(&report).unwrap(), session);
    for changed in [
        report.replace("Working", "../active"),
        report.replace("PianinoStudio/NeonPreview", "../active"),
        report.replace("scope=mutable-profile", "scope=initial-copy-only"),
        report.replace('\n', "\r\n"),
    ] {
        if changed != report {
            assert!(SessionReceipt::parse_report(&changed).is_err());
        }
    }
    assert_ne!(session.digest(), session.plan.digest());
}
