use super::detail::open_detail;
use super::link::ReviewLink;
use super::*;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        Self::create_in(&std::env::temp_dir(), &NEXT_TEMP)
    }

    fn create_in(parent: &Path, next: &AtomicU64) -> Self {
        for _ in 0..32 {
            let root = parent.join(format!(
                "pianino-p05-{}-{}",
                std::process::id(),
                next.fetch_add(1, Ordering::Relaxed),
            ));
            match fs::create_dir(&root) {
                Ok(()) => return Self(root),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("Cannot create catalog fixture {root:?}: {error}"),
            }
        }
        panic!("Cannot allocate a unique catalog fixture after 32 collisions")
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn temporary_catalog_roots_keep_parallel_owners_and_existing_files_independent() {
    let roots: Vec<_> = (0..8u8)
        .map(|marker| {
            std::thread::spawn(move || {
                let root = Temp::new();
                fs::write(root.0.join("owned"), [marker]).unwrap();
                (root, marker)
            })
        })
        .collect::<Vec<_>>()
        .into_iter()
        .map(|task| task.join().unwrap())
        .collect();
    let paths: std::collections::HashSet<_> = roots.iter().map(|(root, _)| &root.0).collect();
    assert_eq!(paths.len(), roots.len());
    for (root, marker) in &roots {
        assert_eq!(fs::read(root.0.join("owned")).unwrap(), [*marker]);
    }

    let parent = Temp::new();
    let existing = parent
        .0
        .join(format!("pianino-p05-{}-0", std::process::id()));
    fs::create_dir(&existing).unwrap();
    fs::write(existing.join("foreign"), b"keep existing fixture").unwrap();
    let counter = AtomicU64::new(0);
    let allocated = Temp::create_in(&parent.0, &counter);
    assert_ne!(allocated.0, existing);
    assert_eq!(counter.load(Ordering::Relaxed), 2);
    drop(allocated);
    assert_eq!(
        fs::read(existing.join("foreign")).unwrap(),
        b"keep existing fixture"
    );
}

fn detail(id: u128) -> Detail {
    let mut value = Detail::decode(include_bytes!(
        "../../../../../../fixtures/attempt-review-short.pnreview"
    ))
    .unwrap();
    value.id = id;
    value.created_ms += id as u64 * 1000;
    value
}

fn row(id: u128, points: &str) -> Row {
    Row {
        id,
        fields: [
            "1709164800000",
            "Совпадающее название",
            "Пьеса",
            "Завершено",
            "100",
            "Лёгкий",
            "Лёгкий",
            "c572c54b57c09519e86625c9e0fbd3d0a941cf054d70bc9a5dc8d3e8a772da34",
            "0",
            "238140",
            "0",
            "1",
            "8",
            "6",
            "0",
            "0",
            "2",
            "0",
            points,
            "6",
            "75.00",
            "C",
            "",
        ]
        .map(str::to_owned)
        .to_vec(),
    }
}

fn fixed_entry(id: u128, chart: char, points: u32) -> format::Entry {
    format::entry(&format!(concat!(r#"{{"Id":"{:032x}","Chart":"{}","Song":"Фиксированный этюд","CompletedUtc":"2024-02-29T00:00:{:02}.0000000Z","Level":1,"Score":{},"BestCombo":6,"Perfect":6,"Great":0,"Good":0,"Miss":2,"Wrong":0,"UserNotes":8,"ProgramNotes":1,"ExpectedAttacks":8}}"#), id, chart.to_string().repeat(64), id, points)).unwrap()
}

#[test]
fn empty_read_creates_nothing_and_cancellation_keeps_all_stores() {
    let temp = Temp::new();
    let missing = temp.0.join("not-created");
    let stop = AtomicBool::new(false);
    let data = Catalog::read(&missing, &stop).unwrap();
    for section in Section::ALL {
        assert_eq!(data.count(section), 0);
    }
    assert!(!missing.exists());
    stop.store(true, Ordering::Release);
    assert!(Catalog::read(&missing, &stop).is_err());
    assert!(!missing.exists());
}

#[test]
fn damaged_summary_uses_verified_backup_without_hiding_details_or_writing() {
    let temp = Temp::new();
    let store = Store::open(temp.0.join("AttemptReviews")).unwrap();
    let receipt = store.save(&detail(1)).unwrap();
    let backup = super::super::encode(&[row(10, "600")]).unwrap();
    fs::write(temp.0.join("practice.pnh"), b"broken primary").unwrap();
    fs::write(temp.0.join("practice.bak"), &backup).unwrap();
    fs::create_dir(temp.0.join("Records")).unwrap();
    fs::write(
        temp.0.join("Records/neon-performance-results3187.json"),
        b"broken records",
    )
    .unwrap();
    let stop = AtomicBool::new(false);
    let data = Catalog::read(&temp.0, &stop).unwrap();
    assert_eq!(data.attempts.items.len(), 1);
    assert_eq!(data.attempts.origin, Origin::Backup);
    assert_eq!(data.reviews.items[0].receipt, receipt);
    assert!(matches!(data.records.origin, Origin::Unavailable(_)));
    assert!(data.status(Section::Attempts).contains("резерв"));
    assert_eq!(
        fs::read(temp.0.join("practice.pnh")).unwrap(),
        b"broken primary"
    );
    assert_eq!(fs::read(temp.0.join("practice.bak")).unwrap(), backup);
    assert_eq!(
        fs::read(temp.0.join("Records/neon-performance-results3187.json")).unwrap(),
        b"broken records"
    );
}

#[test]
fn same_summary_hash_never_invents_complete_provenance_or_a_detail_link() {
    let temp = Temp::new();
    fs::write(
        temp.0.join("practice.pnh"),
        super::super::encode(&[row(1, "600"), row(2, "800")]).unwrap(),
    )
    .unwrap();
    let data = Catalog::read(&temp.0, &AtomicBool::new(false)).unwrap();
    let chosen = data.selection(Section::Attempts, 0).unwrap();
    assert!(chosen.information.contains("Очки 800"));
    assert!(chosen.progress.contains("без версии"));
    assert!(chosen.progress.contains("не подтверждена"));
    assert!(!chosen.progress.contains("+200"));
    assert!(data.reviews.items.is_empty());
}

#[test]
fn detail_comparison_uses_exact_plan_and_context_not_title_or_latest_date() {
    let temp = Temp::new();
    let store = Store::open(temp.0.join("AttemptReviews")).unwrap();
    let mut old = detail(1);
    old.title = "Прежнее название".into();
    store.save(&old).unwrap();
    let mut wrong_profile = detail(2);
    wrong_profile.context.input_digest[0] ^= 1;
    store.save(&wrong_profile).unwrap();
    let current = detail(3);
    let selected = store.save(&current).unwrap();
    let stop = AtomicBool::new(false);
    let rows = store.list().unwrap();
    let opened = open_detail(&temp.0, &selected, &rows, &stop).unwrap();
    assert!(
        opened
            .learning_unavailable_hint()
            .contains("ту же композицию")
    );
    assert!(opened.compared);
    assert!(
        opened
            .progress
            .contains(&utc_ms(u128::from(old.created_ms)))
    );
    assert!(
        !opened
            .progress
            .contains(&utc_ms(u128::from(wrong_profile.created_ms)))
    );
    assert_eq!(opened.receipt, selected);
    assert!(opened.information().contains("темп 100%"));
    assert_eq!(opened.event_count(), current.snapshot.events.len());
    for index in 0..opened.event_count() {
        assert!(opened.event(index).is_some());
    }
    assert!(opened.event(opened.event_count()).is_none());
    for change in 0..6 {
        let mut different = current.clone();
        match change {
            0 => different.context.project_digest[0] ^= 1,
            1 => different.snapshot.plan.speed = 70,
            2 => different.snapshot.plan.hints = !different.snapshot.plan.hints,
            3 => {
                different.snapshot.plan.targets[0].human = !different.snapshot.plan.targets[0].human
            }
            4 => different.snapshot.plan.offset_ms = 1.,
            _ => different.snapshot.outcome = ReviewOutcome::Interrupted,
        }
        assert!(!detail::comparable(&current, &different));
    }
}

#[test]
fn game_result_link_selects_the_exact_saved_receipt_across_reordering_and_duplicate_titles() {
    let temp = Temp::new();
    let store = Store::open(temp.0.join("AttemptReviews")).unwrap();
    let mut game = detail(11);
    game.snapshot.plan.mode = pianino_preview::practice::ReviewMode::GameFixed;
    game.snapshot.plan.virtual_keys = true;
    let receipt = store.save(&game).unwrap();
    let link = ReviewLink::game(
        receipt.clone(),
        game.context.clone(),
        attempt_review::plan_identity(&game.snapshot.plan).unwrap(),
    )
    .unwrap();
    let mut newer = game.clone();
    newer.id += 1;
    newer.created_ms += 1000;
    store.save(&newer).unwrap();
    let mut local = detail(13);
    local.title = game.title.clone();
    store.save(&local).unwrap();
    let mut rows = store.list().unwrap();
    let index = link.locate(&rows).unwrap();
    assert_eq!(rows[index].receipt, receipt);
    assert_ne!(index, 0);
    rows.reverse();
    let index = link.locate(&rows).unwrap();
    assert_eq!(rows[index].receipt, receipt);
    let opened = open_detail(&temp.0, &receipt, &rows, &AtomicBool::new(false)).unwrap();
    link.accepts(&opened.receipt, &opened.detail).unwrap();
    let mut duplicate = rows[index].clone();
    duplicate.receipt.digest[0] ^= 1;
    rows.push(duplicate);
    assert!(link.locate(&rows).is_err());
}

#[test]
fn game_result_link_refuses_missing_replaced_and_foreign_details_without_a_fallback() {
    let temp = Temp::new();
    let store = Store::open(temp.0.join("AttemptReviews")).unwrap();
    let mut game = detail(21);
    game.snapshot.plan.mode = pianino_preview::practice::ReviewMode::GameFixed;
    game.snapshot.plan.virtual_keys = true;
    let receipt = store.save(&game).unwrap();
    let link = ReviewLink::game(
        receipt.clone(),
        game.context.clone(),
        attempt_review::plan_identity(&game.snapshot.plan).unwrap(),
    )
    .unwrap();
    let rows = store.list().unwrap();
    for change in 0..6 {
        let mut changed = rows.clone();
        match change {
            0 => changed[0].receipt.digest[0] ^= 1,
            1 => changed[0].receipt.bytes += 1,
            2 => changed[0].context.source_digest[0] ^= 1,
            3 => changed[0].context.input_digest[0] ^= 1,
            4 => changed[0].plan_digest[0] ^= 1,
            _ => changed[0].mode = pianino_preview::practice::ReviewMode::Fixed,
        }
        assert!(link.locate(&changed).is_err());
    }
    for change in 0..5 {
        let mut changed = game.clone();
        match change {
            0 => changed.id += 1,
            1 => changed.context.project_digest[0] ^= 1,
            2 => changed.context.input_digest[0] ^= 1,
            3 => changed.snapshot.plan.hints = !changed.snapshot.plan.hints,
            _ => changed.snapshot.plan.mode = pianino_preview::practice::ReviewMode::Fixed,
        }
        assert!(link.accepts(&receipt, &changed).is_err());
    }
    store.delete(&receipt).unwrap();
    assert!(link.locate(&store.list().unwrap()).is_err());
    assert!(open_detail(&temp.0, &receipt, &rows, &AtomicBool::new(false)).is_err());
    game.title.push_str(" · изменено");
    let replacement = store.save(&game).unwrap();
    assert_ne!(replacement, receipt);
    assert!(link.locate(&store.list().unwrap()).is_err());
    assert!(open_detail(&temp.0, &receipt, &rows, &AtomicBool::new(false)).is_err());
    assert!(!temp.0.join("Records").exists());
    assert!(!temp.0.join("practice.pnh").exists());
}

#[test]
fn partial_game_result_link_remains_read_only_and_rejects_incomplete_identity() {
    let temp = Temp::new();
    let store = Store::open(temp.0.join("AttemptReviews")).unwrap();
    let mut game = detail(31);
    game.snapshot.plan.mode = pianino_preview::practice::ReviewMode::GameFixed;
    game.snapshot.plan.virtual_keys = true;
    game.snapshot.outcome = ReviewOutcome::Interrupted;
    let receipt = store.save(&game).unwrap();
    let plan = attempt_review::plan_identity(&game.snapshot.plan).unwrap();
    let link = ReviewLink::game(receipt.clone(), game.context.clone(), plan).unwrap();
    let rows = store.list().unwrap();
    assert_eq!(link.locate(&rows).unwrap(), 0);
    let opened = open_detail(&temp.0, &receipt, &rows, &AtomicBool::new(false)).unwrap();
    link.accepts(&opened.receipt, &opened.detail).unwrap();
    assert!(!opened.compared);
    assert!(opened.progress.contains("Попытка прервана"));
    for (id, digest, bytes) in [
        (0, receipt.digest, receipt.bytes),
        (receipt.id, [0; 32], receipt.bytes),
        (receipt.id, receipt.digest, 0),
        (
            receipt.id,
            receipt.digest,
            attempt_review::MAX_BYTES as u64 + 1,
        ),
    ] {
        assert!(
            ReviewLink::game(Receipt { id, digest, bytes }, game.context.clone(), plan).is_err()
        );
    }
    assert!(ReviewLink::game(receipt, game.context, [0; 32]).is_err());
}

#[test]
fn adaptive_game_history_uses_the_final_plan_and_keeps_it_out_of_local_records() {
    use pianino_preview::practice::ReviewMode;
    let temp = Temp::new();
    let store = Store::open(temp.0.join("AttemptReviews")).unwrap();
    let mut adaptive = detail(41);
    adaptive.snapshot.plan.mode = ReviewMode::GameAdaptive;
    adaptive.snapshot.plan.virtual_keys = true;
    let receipt = store.save(&adaptive).unwrap();
    let actual_plan = attempt_review::plan_identity(&adaptive.snapshot.plan).unwrap();
    let link = ReviewLink::game(receipt.clone(), adaptive.context.clone(), actual_plan).unwrap();
    let mut fixed = adaptive.clone();
    fixed.id += 1;
    fixed.snapshot.plan.mode = ReviewMode::GameFixed;
    store.save(&fixed).unwrap();
    let fixed_plan = attempt_review::plan_identity(&fixed.snapshot.plan).unwrap();
    assert_ne!(actual_plan, fixed_plan);
    let catalog = Catalog::read(&temp.0, &AtomicBool::new(false)).unwrap();
    let index = link.locate(&catalog.reviews.items).unwrap();
    assert!(
        catalog
            .label(Section::Reviews, index)
            .unwrap()
            .contains("Адаптивный игровой Assist")
    );
    assert_eq!(catalog.count(Section::Records), 0);
    assert_eq!(catalog.count(Section::Attempts), 0);
    assert!(
        ReviewLink::game(receipt.clone(), adaptive.context.clone(), fixed_plan)
            .unwrap()
            .locate(&catalog.reviews.items)
            .is_err()
    );
    let opened = open_detail(
        &temp.0,
        &receipt,
        &catalog.reviews.items,
        &AtomicBool::new(false),
    )
    .unwrap();
    link.accepts(&receipt, &opened.detail).unwrap();
    assert!(opened.information().contains("Помощь по фразам (1)"));
    assert!(
        !opened.compared,
        "fixed and adaptive histories cannot compare as the same plan"
    );
    assert!(opened.learning_unavailable_hint().contains("В игре"));
    assert!(!temp.0.join("Records").exists());
    assert!(!temp.0.join("practice.pnh").exists());
}

#[test]
fn game_history_is_labelled_and_compares_only_completed_game_takes_of_the_same_plan() {
    use pianino_preview::practice::ReviewMode;
    let temp = Temp::new();
    let store = Store::open(temp.0.join("AttemptReviews")).unwrap();
    let mut previous = detail(1);
    previous.snapshot.plan.mode = ReviewMode::GameFixed;
    previous.snapshot.plan.virtual_keys = true;
    store.save(&previous).unwrap();
    let mut local = previous.clone();
    local.id = 2;
    local.created_ms += 1000;
    local.snapshot.plan.mode = ReviewMode::Fixed;
    store.save(&local).unwrap();
    let mut partial = previous.clone();
    partial.id = 3;
    partial.created_ms += 2000;
    partial.snapshot.outcome = ReviewOutcome::Interrupted;
    let partial_receipt = store.save(&partial).unwrap();
    let mut current = previous.clone();
    current.id = 4;
    current.created_ms += 3000;
    let receipt = store.save(&current).unwrap();
    let stop = AtomicBool::new(false);
    let catalogue = Catalog::read(&temp.0, &stop).unwrap();
    assert_eq!(catalogue.count(Section::Reviews), 4);
    assert_eq!(catalogue.count(Section::Attempts), 0);
    assert_eq!(catalogue.count(Section::Records), 0);
    assert!(
        catalogue
            .label(Section::Reviews, 0)
            .unwrap()
            .contains("Игровой Assist")
    );
    let opened = open_detail(&temp.0, &receipt, &catalogue.reviews.items, &stop).unwrap();
    assert!(opened.compared);
    assert!(
        opened
            .progress
            .contains(&utc_ms(u128::from(previous.created_ms)))
    );
    assert!(
        !opened
            .progress
            .contains(&utc_ms(u128::from(local.created_ms)))
    );
    assert!(
        !opened
            .progress
            .contains(&utc_ms(u128::from(partial.created_ms)))
    );
    assert!(opened.information().contains("Игровой Assist"));
    assert!(
        opened
            .learning_unavailable_hint()
            .contains("Assist в режиме «В игре»")
    );
    assert!(
        !opened
            .learning_unavailable_hint()
            .contains("ту же композицию")
    );
    assert!(opened.event(0).is_some());
    let partial_opened =
        open_detail(&temp.0, &partial_receipt, &catalogue.reviews.items, &stop).unwrap();
    assert!(!partial_opened.compared);
    assert!(partial_opened.information().contains("ранг не присвоен"));
    assert!(partial_opened.progress.contains("прервана"));
    assert!(!temp.0.join("Records").exists());
    assert!(!temp.0.join("practice.pnh").exists());
}

#[test]
fn changed_selected_receipt_is_refused_without_loading_a_replacement() {
    let temp = Temp::new();
    let store = Store::open(temp.0.join("AttemptReviews")).unwrap();
    let mut value = detail(8);
    let receipt = store.save(&value).unwrap();
    let rows = store.list().unwrap();
    value.title = "Другая сохранённая запись".into();
    let changed = value.encode().unwrap();
    let path = temp
        .0
        .join(format!("AttemptReviews/{:032x}.pnreview", value.id));
    fs::write(&path, &changed).unwrap();
    assert!(open_detail(&temp.0, &receipt, &rows, &AtomicBool::new(false)).is_err());
    assert_eq!(fs::read(path).unwrap(), changed);
}

#[test]
fn fixed_progress_ignores_newer_other_charts_and_is_separate_from_attempts() {
    let data = Catalog {
        attempts: Rows::current(vec![Attempt::from_row(row(99, "900"))]),
        reviews: Rows::current(Vec::new()),
        records: Rows::current(vec![
            Fixed {
                entry: fixed_entry(3, 'a', 600),
                record: true,
            },
            Fixed {
                entry: fixed_entry(2, 'b', 900),
                record: false,
            },
            Fixed {
                entry: fixed_entry(1, 'a', 500),
                record: false,
            },
        ]),
    };
    let chosen = data.selection(Section::Records, 0).unwrap();
    assert!(chosen.information.contains("Лучший сохранённый результат"));
    assert!(chosen.progress.contains("очки +100"));
    assert!(!chosen.progress.contains("-300"));
    assert!(chosen.progress.contains("100%"));
    assert!(chosen.progress.contains("не хранит"));
    assert_eq!(data.count(Section::Attempts), 1);
    assert_eq!(data.count(Section::Reviews), 0);
}
