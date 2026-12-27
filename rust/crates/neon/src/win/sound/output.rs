//! A private output is retained through its real terminal join. Polling may
//! release only a completed handle; only the post-pump drain may wait.
use crate::runtime::{Player, ShutdownError};

pub(crate) struct Failure {
    pub generation: u64,
    pub error: ShutdownError,
}

pub(crate) struct Owner<T> {
    generation: u64,
    pending: Option<(u64, T)>,
    retired: Option<(u64, Player)>,
    failures: Vec<Failure>,
}
impl<T> Default for Owner<T> {
    fn default() -> Self {
        Self {
            generation: 0,
            pending: None,
            retired: None,
            failures: Vec::new(),
        }
    }
}
impl<T> Owner<T> {
    pub fn busy(&self) -> bool {
        self.pending.is_some() || self.retired.is_some()
    }
    pub fn retiring(&self) -> bool {
        self.retired.is_some()
    }
    pub fn pending(&self) -> bool {
        self.pending.is_some()
    }
    pub fn request(&mut self, request: T) -> Result<u64, &'static str> {
        self.pending = None;
        self.generation = self
            .generation
            .checked_add(1)
            .ok_or("Повторно откройте окно звучания.")?;
        self.pending = Some((self.generation, request));
        Ok(self.generation)
    }
    pub fn cancel(&mut self) {
        self.pending = None;
    }
    pub fn retire(&mut self, generation: u64, mut player: Player) {
        assert!(
            self.retired.is_none(),
            "overlapping private sound output owners"
        );
        player.request_shutdown();
        self.retired = Some((generation, player));
    }
    pub fn take_ready(&mut self) -> Option<(u64, T)> {
        if self.retired.is_some() {
            return None;
        }
        self.pending.take()
    }
    pub fn poll(&mut self) {
        self.finish(false);
    }
    pub fn take_failures(&mut self) -> Vec<Failure> {
        std::mem::take(&mut self.failures)
    }
    pub fn drain(&mut self) {
        self.cancel();
        self.finish(true);
    }
    fn finish(&mut self, blocking: bool) {
        if self
            .retired
            .as_ref()
            .is_some_and(|(_, player)| blocking || !player.shutdown_pending())
        {
            let (generation, mut player) = self.retired.take().expect("checked output owner");
            if let Err(error) = player.finish_shutdown() {
                self.failures.push(Failure { generation, error });
            }
        }
    }
}
impl<T> Drop for Owner<T> {
    fn drop(&mut self) {
        self.drain();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::{Phase, idle_player_fixture};

    #[test]
    fn replacement_keeps_only_the_latest_explicit_request_and_cancel_revokes_it() {
        let mut owner = Owner::default();
        let first = owner.request(1).unwrap();
        let second = owner.request(2).unwrap();
        assert!(second > first && owner.busy() && owner.pending());
        assert_eq!(owner.take_ready(), Some((second, 2)));
        assert!(owner.take_ready().is_none() && !owner.busy());
        owner.request(3).unwrap();
        owner.cancel();
        owner.poll();
        assert!(owner.take_ready().is_none());
        assert!(owner.take_failures().is_empty());
    }

    #[test]
    fn retired_unscheduled_owner_cannot_release_a_successor_before_poll() {
        let mut owner = Owner::default();
        let mut player = idle_player_fixture();
        player.rehearse = true;
        player.action(0);
        assert_eq!(player.read().0, Phase::CountIn);
        owner.retire(1, player);
        let generation = owner.request(2).unwrap();
        assert!(owner.take_ready().is_none());
        owner.poll();
        assert_eq!(owner.take_ready(), Some((generation, 2)));
        assert!(owner.take_failures().is_empty());
        owner.drain();
        owner.drain();
        assert!(!owner.busy());
    }

    #[cfg(windows)]
    #[test]
    fn held_output_join_precedes_replacement_and_late_failure_is_consumed_once() {
        for error in [
            ShutdownError::Output("late sound reset failure".into()),
            ShutdownError::WorkerPanic,
        ] {
            let mut owner = Owner::default();
            let original = owner.request(1).unwrap();
            assert_eq!(owner.take_ready(), Some((original, 1)));
            let (player, release, _) =
                crate::runtime::shutdown_tests::held_player(Phase::Paused, Err(error));
            owner.retire(original, player);
            let next = owner.request(2).unwrap();
            owner.poll();
            assert!(owner.retiring() && owner.take_ready().is_none());
            assert!(owner.take_failures().is_empty());
            release.send(()).unwrap();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while owner.retiring() {
                owner.poll();
                assert!(std::time::Instant::now() < deadline);
                std::thread::yield_now();
            }
            let failures = owner.take_failures();
            assert_eq!(failures.len(), 1);
            assert_eq!(failures[0].generation, original);
            assert_eq!(owner.take_ready(), Some((next, 2)));
            owner.drain();
            assert!(owner.take_failures().is_empty());
        }
    }
}
