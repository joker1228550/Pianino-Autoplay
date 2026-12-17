//! Unique, atomically owned test directories even when Windows returns
//! identical SystemTime values on different test threads.

use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

static NEXT: AtomicU64 = AtomicU64::new(0);

pub(super) struct TestDir(pub PathBuf);

impl TestDir {
    pub(super) fn new(kind: &str) -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        loop {
            let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "pianino-p09-{kind}-{}-{stamp}-{sequence}",
                std::process::id(),
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("fixture directory: {error}"),
            }
        }
    }

    pub(super) fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        use std::io::Write;
        let path = self.0.join(name);
        fs::File::options()
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap()
            .write_all(bytes)
            .unwrap();
        path
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn parallel_fixtures_never_share_or_truncate_files() {
    let dirs: Vec<_> = (0..16)
        .map(|i| {
            std::thread::spawn(move || {
                let root = TestDir::new("parallel");
                let path = root.file("same.wav", &[i]);
                (root, path, i)
            })
        })
        .collect::<Vec<_>>()
        .into_iter()
        .map(|task| task.join().unwrap())
        .collect();
    let unique: std::collections::HashSet<_> = dirs.iter().map(|(_, path, _)| path).collect();
    assert_eq!(unique.len(), dirs.len());
    for (_, path, i) in &dirs {
        assert_eq!(fs::read(path).unwrap(), [*i]);
    }
}
