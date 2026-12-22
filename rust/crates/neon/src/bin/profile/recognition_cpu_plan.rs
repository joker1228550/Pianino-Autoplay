//! Read-only CPU route planning for an explicitly pinned internal package.
//! This does not execute either worker or authenticate a package signer.
//! A future launcher must revalidate the same package before starting it.
use super::*;
use pianino_recognition::dettato::checkpoint::MODEL_LOCK;

const MANIFEST: &str = "dettato-cpu-package.manifest";
const PORTABLE: &str = "pianino-profile.exe";
const AVX2: &str = "pianino-profile-avx2.exe";
const MAX_WORKER: u64 = 64 * 1024 * 1024;
const INVALID: &str = "Пакет вычислительных модулей не подтверждён.";
const INCOMPATIBLE: &str = "Для продолжения требуется совместимый вычислительный модуль.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Worker {
    file: &'static str,
    target: &'static str,
    sha: Digest,
    bytes: u64,
}

struct Package {
    portable: Worker,
    avx2: Option<Worker>,
}

fn worker_row(value: &str, file: &'static str, target: &'static str) -> Result<Worker> {
    let (hash, size) = value.split_once(";bytes=").ok_or(INVALID)?;
    let bytes = number(size, MAX_WORKER)?;
    if bytes == 0 {
        return Err(INVALID.into());
    }
    Ok(Worker {
        file,
        target,
        sha: revision_check::hash(hash)?,
        bytes,
    })
}

fn parse(bytes: &[u8], expected: Digest) -> Result<Package> {
    if sha256(bytes) != expected || bytes.len() > 4096 {
        return Err(INVALID.into());
    }
    let text = std::str::from_utf8(bytes).map_err(|_| INVALID)?;
    if !text.ends_with('\n') || text.contains('\r') {
        return Err(INVALID.into());
    }
    let mut lines = text.lines();
    if lines.next() != Some("PIANINO-DETTATO-CPU-PACKAGE-1")
        || field(&mut lines, "version=")? != env!("CARGO_PKG_VERSION")
        || field(&mut lines, "models.lock.sha256=")? != MODEL_LOCK
    {
        return Err(INVALID.into());
    }
    let portable = worker_row(field(&mut lines, "portable.sha256=")?, PORTABLE, "portable")?;
    let special = field(&mut lines, "avx2-no-fma.sha256=")?;
    let avx2 = if special == "none" {
        None
    } else {
        Some(worker_row(special, AVX2, "avx2-no-fma")?)
    };
    if lines.next().is_some() || avx2.is_some_and(|w| w.sha == portable.sha) {
        return Err(INVALID.into());
    }
    Ok(Package { portable, avx2 })
}

fn pe64(data: &[u8]) -> bool {
    if data.len() < 64 || data.get(..2) != Some(b"MZ") {
        return false;
    }
    let offset = u32::from_le_bytes(data[60..64].try_into().unwrap()) as usize;
    if offset < 64 {
        return false;
    }
    let Some(end) = offset.checked_add(26) else {
        return false;
    };
    let Some(header) = data.get(offset..end) else {
        return false;
    };
    &header[..4] == b"PE\0\0" && header[4..6] == [0x64, 0x86] && header[24..26] == [0x0b, 0x02]
}

fn verify_worker(path: &Path, w: Worker) -> Result<()> {
    let bytes = read(&path.join(w.file), MAX_WORKER)?;
    if bytes.len() as u64 != w.bytes || sha256(&bytes) != w.sha || !pe64(&bytes) {
        return Err(INVALID.into());
    }
    Ok(())
}

fn choose(package: &Package, capable: bool, required: Option<&str>) -> Result<Worker> {
    match required {
        Some("portable") => Ok(package.portable),
        Some("avx2-no-fma") => package
            .avx2
            .filter(|_| capable)
            .ok_or_else(|| INCOMPATIBLE.into()),
        Some(_) => Err(INCOMPATIBLE.into()),
        None => Ok(package.avx2.filter(|_| capable).unwrap_or(package.portable)),
    }
}

fn avx2_available() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        std::arch::is_x86_feature_detected!("avx2")
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        false
    }
}

#[derive(Clone, Copy)]
enum Mode {
    Fresh,
    Checkpoint,
    Resume,
}

impl Mode {
    fn parse(value: &str) -> Result<Self> {
        match value {
            "fresh" => Ok(Self::Fresh),
            "checkpoint" => Ok(Self::Checkpoint),
            "resume" => Ok(Self::Resume),
            _ => Err(INVALID.into()),
        }
    }
}

struct Plan {
    worker: Worker,
    restored: usize,
    avx2: bool,
}

fn make_plan(
    root: &Path,
    id: &str,
    attempt: u32,
    mode: Mode,
    package_dir: &Path,
    expected: Digest,
    capable: bool,
) -> Result<Plan> {
    checked_path(package_dir)?;
    let guard = Directory::acquire(package_dir)?;
    let path = package_dir.join(MANIFEST);
    let manifest = read(&path, 4096)?;
    let package = parse(&manifest, expected)?;
    verify_worker(package_dir, package.portable)?;
    if let Some(w) = package.avx2 {
        verify_worker(package_dir, w)?;
    }
    let queue = Queue::open(root)?;
    if queue.engine != EngineKind::Dettato {
        return Err(INCOMPATIBLE.into());
    }
    let _lease = queue.lock()?;
    let job = queue.job(id)?;
    let current = job.current(attempt)?;
    let _transition = current.lock()?;
    if current.status()? != Phase::Queued {
        return Err(STALE.into());
    }
    let input = job.verified_input()?;
    let stop = AtomicBool::new(false);
    let mut source = audio::SourceReader::open_reader(input, job.spec.bytes, &stop)?;
    let (required, restored) = match mode {
        Mode::Fresh => (None, 0),
        Mode::Checkpoint => {
            if !dettato_queue::cpu_cache_absent(&job) {
                return Err(INCOMPATIBLE.into());
            }
            (None, 0)
        }
        Mode::Resume => {
            let (target, count) =
                dettato_queue::cpu_resume_target(&job, attempt, &mut source, &stop)?;
            (Some(target), count)
        }
    };
    let worker = choose(&package, capable, required)?;
    queue.check()?;
    job.check()?;
    guard.check()?;
    if read(&path, 4096)? != manifest {
        return Err(INVALID.into());
    }
    verify_worker(package_dir, worker)?;
    Ok(Plan {
        worker,
        restored,
        avx2: capable,
    })
}

pub(super) fn inspect(
    root: &Path,
    id: &str,
    attempt: u32,
    mode: &str,
    package_dir: &Path,
    expected: &str,
) -> Result<()> {
    let digest = revision_check::hash(expected)?;
    let plan = make_plan(
        root,
        id,
        attempt,
        Mode::parse(mode)?,
        package_dir,
        digest,
        avx2_available(),
    )?;
    println!(
        "PIANINO-DETTATO-CPU-PLAN-1\nstatus=verified-plan\npackage.sha256={expected}\nworker.file={}\nworker.sha256={}\ncpu.target={}\ncpu.avx2={}\nsegments.available={}\ntrust=caller-pinned-sha256\nwrites=none\nactivation=none",
        plan.worker.file,
        hex(&plan.worker.sha),
        plan.worker.target,
        plan.avx2,
        plan.restored
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_pe(tag: u8) -> Vec<u8> {
        let mut data = vec![0; 128];
        data[..2].copy_from_slice(b"MZ");
        data[60..64].copy_from_slice(&64u32.to_le_bytes());
        data[64..68].copy_from_slice(b"PE\0\0");
        data[68..70].copy_from_slice(&0x8664u16.to_le_bytes());
        data[88..90].copy_from_slice(&0x20bu16.to_le_bytes());
        data[127] = tag;
        data
    }

    fn manifest(a: &[u8], b: Option<&[u8]>) -> Vec<u8> {
        let optional = b.map_or("none".into(), |bytes| {
            format!("{};bytes={}", hex(&sha256(bytes)), bytes.len())
        });
        format!(
            "PIANINO-DETTATO-CPU-PACKAGE-1\nversion={}\nmodels.lock.sha256={MODEL_LOCK}\nportable.sha256={};bytes={}\navx2-no-fma.sha256={optional}\n",
            env!("CARGO_PKG_VERSION"),
            hex(&sha256(a)),
            a.len()
        )
        .into_bytes()
    }

    #[test]
    fn cpu_route_never_changes_a_required_resume_target() {
        let a = fake_pe(1);
        let b = fake_pe(2);
        let bytes = manifest(&a, Some(&b));
        let p = parse(&bytes, sha256(&bytes)).unwrap();
        assert_eq!(choose(&p, true, None).unwrap().target, "avx2-no-fma");
        assert_eq!(choose(&p, false, None).unwrap().target, "portable");
        assert_eq!(
            choose(&p, true, Some("portable")).unwrap().target,
            "portable"
        );
        assert!(choose(&p, false, Some("avx2-no-fma")).is_err());
        let only = manifest(&a, None);
        let only = parse(&only, sha256(&only)).unwrap();
        assert!(choose(&only, true, Some("avx2-no-fma")).is_err());
    }

    #[test]
    fn manifest_hash_and_canonical_inventory_are_strict() {
        let a = fake_pe(1);
        let b = fake_pe(2);
        let bytes = manifest(&a, Some(&b));
        assert!(parse(&bytes, [0; 32]).is_err());
        let same = manifest(&a, Some(&a));
        assert!(parse(&same, sha256(&same)).is_err());
        let mut extra = bytes.clone();
        extra.extend_from_slice(b"worker=other.exe\n");
        assert!(parse(&extra, sha256(&extra)).is_err());
        assert!(pe64(&a));
        assert!(!pe64(b"not a program"));
    }

    #[test]
    fn plan_verifies_real_checkpoint_format_before_selecting_resume_worker() {
        use super::super::tests::{Fixture, ID};
        use pianino_recognition::dettato::{
            Track,
            checkpoint::{Identity, Segments, pcm_digest},
            chunks_at_rate,
            engine::SegmentInfo,
        };
        let f = Fixture::new();
        let dir = f.root.join("CpuPackage");
        fs::create_dir(&dir).unwrap();
        let a = fake_pe(1);
        let b = fake_pe(2);
        let manifest = manifest(&a, Some(&b));
        let expected = sha256(&manifest);
        fs::write(dir.join(MANIFEST), &manifest).unwrap();
        fs::write(dir.join(PORTABLE), &a).unwrap();
        fs::write(dir.join(AVX2), &b).unwrap();

        for target in ["portable", "avx2-no-fma"] {
            let root = f.root.join(target);
            init_kind(&root, EngineKind::Dettato).unwrap();
            add(&root, ID, &f.wav, &hex(&sha256(&f.bytes))).unwrap();
            let q = Queue::open(&root).unwrap();
            let job = q.job(ID).unwrap();
            let stop = AtomicBool::new(false);
            let mut source = audio::SourceBytes::open(&f.bytes, &stop).unwrap();
            let identity = Identity::for_inspection(
                job.hash,
                job.spec.input,
                source.frames(),
                source.rate(),
                Some(source.rate()),
                target,
            )
            .unwrap();
            let chunks = chunks_at_rate(source.frames(), source.rate() as usize).unwrap();
            let chunk = &chunks[0];
            let pcm = pcm_digest(
                &source.read_range(chunk.context.clone(), &stop).unwrap(),
                &stop,
            )
            .unwrap();
            let info = SegmentInfo {
                core: chunk.core.clone(),
                context: chunk.context.clone(),
                tuning_cents: 0.,
                transcribed: 1,
                repaired: 1,
                inserted: 0,
                dropped: 0,
                merged_duplicates: 0,
                drum_hits: 0,
                drum_model: None,
                router: None,
            };
            let tracks = [Track {
                program: 0,
                drum: false,
                name: None,
                notes: vec![[0., 0.05, 60., 80.]],
            }];
            {
                let mut store = dettato_queue::Store::open(&job, 1, false, identity).unwrap();
                store.save(0, pcm, &tracks, &info).unwrap();
            }
            cancel(&root, ID, 1).unwrap();
            retry(&root, ID, 1).unwrap();
            let p = make_plan(&root, ID, 2, Mode::Resume, &dir, expected, true).unwrap();
            assert_eq!(p.worker.target, target);
            assert_eq!(p.restored, 1);
            let without_avx = make_plan(&root, ID, 2, Mode::Resume, &dir, expected, false);
            assert_eq!(without_avx.is_ok(), target == "portable");
            assert!(make_plan(&root, ID, 2, Mode::Checkpoint, &dir, expected, true).is_err());
            let cache = job.path.join("dettato-checkpoints");
            let block = cache.join("segment-000000.pchk");
            let mut corrupted = fs::read(&block).unwrap();
            *corrupted.last_mut().unwrap() ^= 1;
            fs::write(&block, &corrupted).unwrap();
            assert!(make_plan(&root, ID, 2, Mode::Resume, &dir, expected, true).is_err());
            assert_eq!(fs::read(block).unwrap(), corrupted);
            assert_eq!(job.current(2).unwrap().status().unwrap(), Phase::Queued);
        }
    }

    #[test]
    fn plan_checks_actual_queue_and_worker_bytes_without_starting() {
        use super::super::tests::{Fixture, ID};
        let f = Fixture::new();
        let root = f.root.join("DettatoPlan");
        init_kind(&root, EngineKind::Dettato).unwrap();
        add(&root, ID, &f.wav, &hex(&sha256(&f.bytes))).unwrap();
        let dir = f.root.join("CpuPackage");
        fs::create_dir(&dir).unwrap();
        let a = fake_pe(1);
        let b = fake_pe(2);
        let bytes = manifest(&a, Some(&b));
        let digest = sha256(&bytes);
        fs::write(dir.join(MANIFEST), bytes).unwrap();
        fs::write(dir.join(PORTABLE), &a).unwrap();
        fs::write(dir.join(AVX2), &b).unwrap();
        let plan = make_plan(&root, ID, 1, Mode::Checkpoint, &dir, digest, true).unwrap();
        assert_eq!(plan.worker.target, "avx2-no-fma");
        let queue = Queue::open(&root).unwrap();
        let job = queue.job(ID).unwrap();
        assert_eq!(job.current(1).unwrap().status().unwrap(), Phase::Queued);
        assert!(dettato_queue::cpu_cache_absent(&job));
        assert!(make_plan(&root, ID, 1, Mode::Resume, &dir, digest, true).is_err());
        assert!(make_plan(&f.queue, ID, 1, Mode::Fresh, &dir, digest, true).is_err());
        fs::write(dir.join(AVX2), fake_pe(3)).unwrap();
        assert!(make_plan(&root, ID, 1, Mode::Fresh, &dir, digest, false).is_err());
        assert_eq!(job.current(1).unwrap().status().unwrap(), Phase::Queued);
    }
}
