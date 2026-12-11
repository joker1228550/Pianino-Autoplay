use pianino_assist::*;

const STRONG: Results = Results::new(8, 0, 0, 0, 0);
const WEAK: Results = Results::new(1, 0, 0, 7, 0);

fn review(a: &mut Adaptive, id: u64, results: Results) {
    let end = id as f64 * 2000.0;
    let p = Phrase::new(id, a.current(), end, results);
    a.review(p, end + 381.0).unwrap();
}

#[test]
fn t36_ceiling_is_the_users_choice() {
    let mut a = Adaptive::new(Level::Easy);
    review(&mut a, 1, WEAK);
    assert_eq!(a.pending(), None);
    review(&mut a, 2, WEAK);
    assert_eq!(a.pending(), Some(Level::Beginner));
    assert_eq!(a.commit(Transition::AlreadyVisible), Level::Easy);
    review(&mut a, 3, STRONG);
    review(&mut a, 4, STRONG);
    assert_eq!(a.commit(Transition::Safe), Level::Beginner);
    review(&mut a, 5, STRONG);
    assert_eq!(a.pending(), None);
    review(&mut a, 6, STRONG);
    assert_eq!(
        a.commit(Transition::DensityAndChordIncrease),
        Level::Beginner
    );
    assert_eq!(a.commit(Transition::Safe), Level::Easy);
    review(&mut a, 7, STRONG);
    review(&mut a, 8, STRONG);
    assert_eq!(a.commit(Transition::Safe), Level::Easy);
    assert_eq!(
        a.finish(Outcome::Completed, Transition::Safe),
        Some(Level::Medium)
    );
    assert_eq!(a.finish(Outcome::Completed, Transition::Safe), None);
    assert_eq!(Adaptive::new(a.ceiling()).current(), Level::Easy);
}

#[test]
fn t36_edges_and_offer_suppression() {
    let mut first = Adaptive::new(Level::Beginner);
    review(&mut first, 1, WEAK);
    review(&mut first, 2, WEAK);
    assert_eq!(first.commit(Transition::Safe), Level::Beginner);
    for (level, outcome, transition) in [
        (Level::Expert, Outcome::Completed, Transition::Safe),
        (Level::Hard, Outcome::Stopped, Transition::Safe),
        (Level::Medium, Outcome::Failed, Transition::Safe),
        (Level::Beginner, Outcome::Completed, Transition::SamePlan),
        (Level::Easy, Outcome::Completed, Transition::Unsafe),
    ] {
        let mut a = Adaptive::new(level);
        review(&mut a, 1, STRONG);
        review(&mut a, 2, STRONG);
        assert_eq!(a.finish(outcome, transition), None);
    }
}

#[test]
fn t38_exact_thresholds_and_small_samples() {
    for (results, strength) in [
        (Results::new(44, 0, 4, 2, 0), Strength::Strong),
        (Results::new(23, 0, 0, 2, 0), Strength::Neutral),
        (Results::new(15, 0, 0, 5, 0), Strength::Neutral),
        (Results::new(11, 0, 4, 5, 0), Strength::Weak),
        (Results::new(10, 0, 0, 0, 1), Strength::Neutral),
        (Results::new(19, 0, 0, 1, 0), Strength::Strong),
    ] {
        assert_eq!(results.strength(), strength);
    }
    for n in 0..4 {
        assert_eq!(Results::new(n, 0, 0, 0, 0).strength(), Strength::Short);
    }
    assert_eq!(Results::default().accuracy(), None);
    assert_eq!(Results::new(0, 0, 0, 0, 1).rank(), None);
}

#[test]
fn t38_pause_wait_duplicates_and_loss() {
    let mut a = Adaptive::new(Level::Medium);
    let p = Phrase::new(1, Level::Medium, 1000.0, WEAK);
    assert_eq!(a.review(p, 1380.0), Ok(Review::Waiting));
    a.set_paused(true);
    assert_eq!(a.review(p, 1500.0), Ok(Review::Waiting));
    a.set_paused(false);
    assert_eq!(a.review(p, 1380.001), Ok(Review::Assessed(Strength::Weak)));
    assert_eq!(a.review(p, 1400.0), Ok(Review::AlreadyReviewed));
    let mut lost = Phrase::new(2, Level::Medium, 3000.0, WEAK);
    lost.interrupted = true;
    assert_eq!(a.review(lost, 3500.0), Ok(Review::Interrupted));
    for (i, r) in [WEAK, STRONG, WEAK, Results::default(), WEAK]
        .into_iter()
        .enumerate()
    {
        review(&mut a, i as u64 + 3, r);
        assert_eq!(a.pending(), None);
    }
}

#[test]
fn profile_and_horizon_limits() {
    let caps = Level::ALL.map(|l| l.limits(3.0, 1, 200.0).unwrap().density);
    assert_eq!(caps, [1, 1, 2, 2, 3]);
    assert_eq!(commit_horizon_ms(None), Ok(4250));
    assert_eq!(commit_horizon_ms(Some(8000)), Ok(8250));
    assert_eq!(commit_horizon_ms(Some(8251)), Err(Error::InvalidTime));
    assert!(!safe_rest(7, 2000.0, 80.0));
    assert!(!safe_rest(8, 1199.99, 80.0));
    assert!(safe_rest(8, 1200.0, 80.0));
    assert!(!safe_rest(8, 2023.99, 1000.0));
}

fn attempt(id: u64, hits: u32, count: u32) -> Attempt {
    Attempt {
        id,
        material: Material {
            song_revision: [1; 32],
            fragment: [2; 32],
            chart: [3; 32],
            context: [4; 32],
            level: Level::Easy,
            simplified: false,
        },
        tempo_percent: 70,
        results: Results::new(hits, 0, 0, count - hits, 0),
        outcome: Outcome::Completed,
    }
}

#[test]
fn t40_only_comparable_attempts_can_claim_a_gain() {
    let mut f = Feedback::default();
    assert_eq!(f.record(attempt(1, 6, 8), Exercise::Phrase, true), None);
    let improved = attempt(2, 7, 8);
    assert_eq!(
        f.record(improved, Exercise::Phrase, true),
        Some(Fact::MoreHits {
            added: 1,
            hits: 7,
            total: 8
        })
    );
    assert_eq!(f.record(improved, Exercise::Phrase, true), None);
    let mut easier = attempt(3, 4, 4);
    easier.material.simplified = true;
    easier.material.chart = [9; 32];
    assert_eq!(
        f.record(easier, Exercise::Phrase, true),
        Some(Fact::SimplifiedComplete { hits: 4 })
    );
    assert_eq!(
        f.record(attempt(4, 2, 3), Exercise::Chord, true),
        Some(Fact::PartialChord { hits: 2, total: 3 })
    );
    assert_eq!(f.record(attempt(5, 0, 0), Exercise::Phrase, true), None);
    assert_eq!(f.record(attempt(6, 1, 1), Exercise::Phrase, false), None);
    f.record(attempt(7, 6, 8), Exercise::Phrase, true);
    let mut other = attempt(8, 7, 8);
    other.material.song_revision = [99; 32];
    assert_eq!(f.record(other, Exercise::Phrase, true), None);
}

#[test]
fn t41_faster_requires_identical_musical_material() {
    let mut f = Feedback::default();
    let first = attempt(1, 8, 8);
    f.record(first, Exercise::Phrase, true);
    let mut faster = attempt(2, 8, 8);
    faster.tempo_percent = 85;
    assert_eq!(
        f.record(faster, Exercise::Phrase, true),
        Some(Fact::Faster {
            hits: 8,
            tempo_percent: 85
        })
    );
    let mut other = attempt(3, 8, 8);
    other.tempo_percent = 100;
    other.material.context = [8; 32];
    assert_eq!(f.record(other, Exercise::Phrase, true), None);
    assert_eq!(faster.short_piece_offer(first, Transition::Safe), None);
    assert_eq!(
        attempt(2, 8, 8).short_piece_offer(first, Transition::Safe),
        Some(Level::Medium)
    );
    assert_eq!(
        attempt(2, 1, 1).short_piece_offer(attempt(1, 1, 1), Transition::Safe),
        None
    );
}

#[test]
fn t40_two_repeats_and_one_real_success() {
    let mut f = Feedback::default();
    assert_eq!(
        f.record(attempt(1, 1, 2), Exercise::RepeatedPair, true),
        Some(Fact::FirstHit)
    );
    f.record(attempt(2, 0, 2), Exercise::RepeatedPair, true);
    assert_eq!(
        f.record(attempt(3, 2, 2), Exercise::RepeatedPair, true),
        Some(Fact::BothRepeats)
    );
}

#[test]
fn score_contract() {
    let mut score = Score::default();
    for _ in 0..10 {
        score.apply(Grade::Perfect).unwrap();
    }
    assert_eq!(score.points, 1100);
    score.apply(Grade::Wrong).unwrap();
    assert_eq!((score.points, score.combo, score.best_combo), (1100, 0, 10));
    assert_eq!(score.results.accuracy(), Some(10.0 / 11.0));
    assert_eq!(score.results.rank(), Some(Rank::A));
    assert_eq!([9, 10, 24, 25, 49, 50].map(multiplier), [1, 2, 2, 3, 3, 4]);
    score.points = i64::MAX;
    let old = score;
    assert_eq!(score.apply(Grade::Good), Err(Error::Overflow));
    assert_eq!(score, old);
}

#[test]
fn exact_timing_and_window_end() {
    for (delay, grade) in [
        (39.999, Grade::Perfect),
        (40.0, Grade::Perfect),
        (40.001, Grade::Great),
        (85.0, Grade::Great),
        (85.001, Grade::Good),
        (130.0, Grade::Good),
        (130.001, Grade::Wrong),
    ] {
        let mut r = Rhythm::new(
            vec![Attack {
                id: 1,
                pitch: 60,
                time_ms: 1000.0,
            }],
            20.0,
        )
        .unwrap();
        assert_eq!(
            r.observe(1, 60, 1020.0 + delay, true)
                .unwrap()
                .unwrap()
                .grade,
            grade
        );
        assert_eq!(r.finish().unwrap().results.expected(), 1);
    }
}

#[test]
fn unison_dedup_repeat_guard_and_manual_pause() {
    let attack = |id, time_ms| Attack {
        id,
        time_ms,
        pitch: 60,
    };
    let mut r = Rhythm::new(
        vec![attack(2, 1000.0), attack(1, 1000.0), attack(3, 1100.0)],
        0.0,
    )
    .unwrap();
    assert_eq!(r.observe(1, 60, 1000.0, false), Ok(None));
    assert_eq!(
        r.observe(2, 60, 1049.0, true).unwrap().unwrap().attack_id,
        Some(1)
    );
    assert_eq!(r.observe(2, 60, 1049.0, true), Ok(None));
    assert_eq!(
        r.observe(3, 60, 1050.0, true).unwrap().unwrap().grade,
        Grade::Wrong
    );
    r.set_paused(true);
    assert_eq!(r.observe(4, 60, 9000.0, true), Ok(None));
    r.set_paused(false);
    assert_eq!(r.observe(4, 60, 1100.0, true), Ok(None));
    assert_eq!(
        r.observe(5, 60, 1100.0, true).unwrap().unwrap().grade,
        Grade::Perfect
    );
    assert_eq!(r.finish().unwrap().results, Results::new(1, 1, 0, 0, 1));
}
