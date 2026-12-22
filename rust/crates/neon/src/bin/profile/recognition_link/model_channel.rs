//! Opt-in model channel, separate from arbitrary audio URLs. The compiled
//! base URL and the compiled model publisher are both required. No manifest
//! can introduce a new origin, graph, publisher or compatibility version.
use super::{
    Address, Arc, AtomicBool, Directory, File, OpenOptions, Ordering, OsString, Path, PathBuf,
    Result, Sha256, Stage, StagedWriter, State, authorize, checked_path, hex, http, probe,
    publication, sha256_reader, state, verify, watch_cancel,
};
#[cfg(any(windows, test))]
use pianino_neon::model_package::Package;
use pianino_neon::model_package::{self as package, Archive, ChannelOffer, Engine};
#[cfg(windows)]
use std::time::{Duration, Instant};

const BAD: &str = "Подписанный канал моделей не подтвердил пакет.";
const UNCONFIGURED: &str = "Доверенный канал моделей не настроен в этой сборке. Локальные подписанные пакеты остаются доступны.";
const CANCELLED: &str = "Получение пакета моделей отменено до публикации.";

struct Channel {
    base: Address,
}

impl Channel {
    fn new(raw: &str) -> Result<Self> {
        let mut base = Address::new(raw).map_err(|_| BAD)?;
        if base.path.ends_with('/') {
            base.path.pop();
        }
        if base.path.is_empty()
            || base.path.split('/').skip(1).any(|part| {
                part.is_empty()
                    || matches!(part, "." | "..")
                    || !part
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
            })
        {
            return Err(BAD.into());
        }
        Ok(Self { base })
    }

    fn configured() -> Result<Self> {
        if !option_env!("PN_MODEL_ANCHOR").is_some_and(digest) {
            return Err(UNCONFIGURED.into());
        }
        Self::new(option_env!("PN_MODEL_CHANNEL").ok_or(UNCONFIGURED)?)
    }

    fn member(&self, engine: Engine, name: &str) -> Address {
        Address {
            host: self.base.host.clone(),
            path: format!("{}/{}/{name}", self.base.path, engine.name()),
        }
    }
}

fn digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn engine(value: &OsString) -> Result<Engine> {
    match value.to_str() {
        Some("basic-pitch") => Ok(Engine::BasicPitch),
        Some("dettato-native") => Ok(Engine::Dettato),
        _ => Err(BAD.into()),
    }
}

fn cancel(stop: &AtomicBool) -> Result<()> {
    if stop.load(Ordering::Acquire) {
        Err(CANCELLED.into())
    } else {
        Ok(())
    }
}

#[cfg(any(windows, test))]
fn read_offer(
    channel: &Channel,
    engine: Engine,
    stop: &AtomicBool,
    mut get: impl FnMut(&Address, usize) -> Result<http::Reply>,
) -> Result<ChannelOffer> {
    cancel(stop)?;
    let mut member = |name, limit| -> Result<Vec<u8>> {
        cancel(stop)?;
        let response = get(&channel.member(engine, name), limit);
        cancel(stop)?;
        let response = response?;
        if response.status != 200 || response.body.is_empty() || response.body.len() > limit {
            return Err(BAD.into());
        }
        Ok(response.body)
    };
    let raw = member(package::MANIFEST_FILE, package::MANIFEST_LIMIT)?;
    let public = member(package::PUBLIC_FILE, 384)?;
    let signature = member(package::SIGNATURE_FILE, 384)?;
    let package = Package::authenticate(&raw, &public, &signature)?;
    if package.manifest().engine() != engine {
        return Err(BAD.into());
    }
    cancel(stop)?;
    Ok(ChannelOffer::from_package(&package))
}

fn fetch_offer(channel: &Channel, engine: Engine, stop: &AtomicBool) -> Result<ChannelOffer> {
    #[cfg(windows)]
    {
        let deadline = Instant::now() + Duration::from_secs(45);
        read_offer(channel, engine, stop, |url, limit| {
            super::checked_transport::get(
                url,
                deadline,
                stop,
                "application/octet-stream, text/plain",
                limit,
                "PianinoStudio/3.18.7 (model channel)",
            )
        })
    }
    #[cfg(not(windows))]
    {
        let _ = (channel, engine, stop);
        Err("Проверка канала моделей доступна в Windows.".into())
    }
}

fn receive(url: &Address, stop: &AtomicBool, sink: http::Sink<'_>) -> Result<(http::Reply, usize)> {
    #[cfg(windows)]
    {
        super::checked_transport::get_into(
            url,
            Instant::now() + Duration::from_secs(180),
            stop,
            "application/zip, application/octet-stream",
            package::ARCHIVE_LIMIT as usize,
            "PianinoStudio/3.18.7 (model archive)",
            sink,
        )
    }
    #[cfg(not(windows))]
    {
        let _ = (url, stop, sink);
        Err("Получение пакета моделей доступно в Windows.".into())
    }
}

fn destination(path: &Path) -> Result<PathBuf> {
    let path = checked_path(path)?;
    if path
        .extension()
        .and_then(|x| x.to_str())
        .is_none_or(|s| !s.eq_ignore_ascii_case("zip"))
        || state(&path) != State::Missing
    {
        return Err("Выберите новый локальный ZIP; существующий файл не заменяется.".into());
    }
    let parent = path.parent().ok_or(BAD)?;
    // A ZIP must not change the exact inventory of an installed generation
    // or a recognition queue, including when the user selected a subfolder.
    let actual = std::fs::canonicalize(parent).map_err(|_| BAD)?;
    for directory in actual.ancestors() {
        for marker in [
            package::READY_FILE,
            "models.installation",
            "recognition-queue.manifest",
        ] {
            if state(&directory.join(marker)) != State::Missing {
                return Err("Сохраните ZIP вне папок установленных моделей и очередей.".into());
            }
        }
    }
    Ok(path)
}

fn archive_receipt(offer: &ChannelOffer, target: &Path, hash: &str) -> String {
    format!(
        "status=model-archive-verified\nengine={}\nsequence={}\nmanifest={}\nfiles={}\nbytes={}\narchive.path={}\narchive.sha256={hash}\nactivation=none\n",
        offer.engine.name(),
        offer.sequence,
        offer.manifest,
        offer.files,
        offer.bytes,
        target.display(),
    )
}

fn download(
    channel: &Channel,
    offer: &ChannelOffer,
    target: &Path,
    stop: &AtomicBool,
    receive: impl FnOnce(&Address, &AtomicBool, http::Sink<'_>) -> Result<(http::Reply, usize)>,
    mut report: impl FnMut(&str),
) -> Result<String> {
    cancel(stop)?;
    // Only a digest from the independently authenticated offer is permitted.
    if !digest(&offer.manifest) {
        return Err(BAD.into());
    }
    let target = destination(target)?;
    let parent = target.parent().ok_or(BAD)?;
    let directory = Directory::acquire(parent)?;
    let stage = Stage::new(parent, "models.zip")?;
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let limit = package::ARCHIVE_LIMIT as usize;
    let mut output = StagedWriter {
        file: options.open(&stage.file).map_err(|_| BAD)?,
        hash: Sha256::new(),
        bytes: 0,
        limit,
        stop,
    };
    let mut last = None;
    let mut known = None;
    let response = receive(
        &channel.member(offer.engine, &format!("{}/models.zip", offer.manifest)),
        stop,
        http::Sink {
            output: &mut output,
            progress: &mut |bytes, total| {
                known = total;
                if last.is_none_or(|old: usize| bytes.saturating_sub(old) >= 256 * 1024)
                    || total == Some(bytes) && last != Some(bytes)
                {
                    report(&super::receive_label(bytes, total));
                    last = Some(bytes);
                }
            },
        },
    );
    cancel(stop)?;
    let (reply, count) = response?;
    if reply.status != 200
        || count == 0
        || count > limit
        || count != output.bytes
        || !reply.body.is_empty()
        || known.is_some_and(|n| n != count)
    {
        return Err(BAD.into());
    }
    if last != Some(count) {
        report(&super::receive_label(count, known));
    }
    output.file.sync_all().map_err(|_| BAD)?;
    let received_hash = output.hash.finish();
    drop(output.file);
    directory.check()?;
    stage.check()?;
    destination(&target)?;
    cancel(stop)?;
    report(&format!("link-progress=validate;bytes={count}"));
    let raw = verify::read_stable_limited(
        &probe(stage.file.clone(), "model-channel-zip"),
        count as u64,
    )?;
    if raw.len() != count {
        return Err(BAD.into());
    }
    let archive = Archive::authenticate(&raw);
    cancel(stop)?;
    let archive = archive?;
    let hash = hex(&received_hash);
    if ChannelOffer::from_package(archive.package()) != *offer || archive.digest() != hash {
        return Err("Пакет канала изменился после проверки. Повторите проверку обновлений.".into());
    }
    drop(archive);
    drop(raw);
    let observed = verify::with_stable_file(
        &probe(stage.file.clone(), "model-channel-zip"),
        count as u64,
        |file: &File, size| {
            if size != count as u64 {
                return Err(BAD);
            }
            sha256_reader(file, stop).map_err(|_| BAD)
        },
    );
    cancel(stop)?;
    if observed? != received_hash {
        return Err(BAD.into());
    }
    directory.check()?;
    stage.check()?;
    destination(&target)?;
    cancel(stop)?;
    report(&format!("link-progress=publish;bytes={count}"));
    publication::move_new(&stage.file, &target)?;
    publication::sync_dir(parent)?;
    directory.check()?;
    Ok(archive_receipt(offer, &target, &hash))
}

pub(super) fn run_check(args: &[OsString]) -> Result<()> {
    if args.len() != 2 {
        return Err(BAD.into());
    }
    let channel = Channel::configured()?;
    let offer = fetch_offer(&channel, engine(&args[1])?, &AtomicBool::new(false))?;
    print!("{}", offer.encode());
    Ok(())
}

pub(super) fn run_download(args: &[OsString]) -> Result<()> {
    if args.len() != 5 {
        return Err(BAD.into());
    }
    let channel = Channel::configured()?;
    let engine = engine(&args[1])?;
    let sequence = args[2].to_str().ok_or(BAD)?;
    let manifest = args[3].to_str().filter(|s| digest(s)).ok_or(BAD)?;
    // No path or network operation before explicit private authorization.
    authorize(std::io::stdin()).map_err(|_| CANCELLED)?;
    let stop = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&stop);
    std::thread::Builder::new()
        .name("model-channel-cancel".into())
        .spawn(move || watch_cancel(std::io::stdin(), &flag))
        .map_err(|_| CANCELLED)?;
    let result = fetch_offer(&channel, engine, &stop);
    cancel(&stop)?;
    let offer = result?;
    if sequence != offer.sequence.to_string() || manifest != offer.manifest {
        return Err("Подписанное предложение изменилось. Проверьте обновления заново.".into());
    }
    let result = download(
        &channel,
        &offer,
        Path::new(&args[4]),
        &stop,
        receive,
        super::emit_progress,
    )?;
    print!("{result}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pianino_neon::model_package::Receipt;
    use std::fs;

    #[test]
    fn compiled_channel_origin_and_routes_never_accept_redirect_or_user_url() {
        let channel = Channel::new("https://updates.example.org/pianino/models/").unwrap();
        let url = channel.member(Engine::Dettato, package::MANIFEST_FILE);
        assert_eq!(url.host, "updates.example.org");
        assert_eq!(url.path, "/pianino/models/dettato-native/models.manifest");
        for bad in [
            "http://updates.example.org/pianino",
            "https://updates.example.org/",
            "https://updates.example.org/pianino?key=x",
            "https://updates.example.org/../models",
            "https://updates.example.org/%2e%2e/models",
            "https://user@updates.example.org/models",
            "https://localhost.local/models",
            "https://updates.example.org//models",
        ] {
            assert!(Channel::new(bad).is_err());
        }
        let stop = AtomicBool::new(false);
        assert!(
            read_offer(&channel, Engine::BasicPitch, &stop, |_, _| {
                Ok(http::response(302, Vec::new()))
            })
            .is_err()
        );
    }

    #[test]
    #[ignore = "fixture-trusted CNG build and exact author model ZIP supplied by dedicated CI"]
    fn real_signed_fixture_channel_stream_authentication_and_cancellation() {
        let fixture = PathBuf::from(std::env::var_os("PIANINO_TEST_MODEL_CHANNEL_ZIP").unwrap());
        let raw = fs::read(&fixture).unwrap();
        let archive = Archive::authenticate(&raw).unwrap();
        let expected = ChannelOffer::from_package(archive.package());
        let channel = Channel::configured().unwrap();
        let stop = AtomicBool::new(false);
        let found = read_offer(&channel, expected.engine, &stop, |url, limit| {
            let name = url.path.rsplit('/').next().unwrap();
            let bytes = archive
                .package()
                .metadata()
                .into_iter()
                .find(|(n, _)| *n == name)
                .unwrap()
                .1;
            assert!(bytes.len() <= limit);
            Ok(http::response(200, bytes.to_vec()))
        })
        .unwrap();
        assert_eq!(found, expected);
        assert!(
            read_offer(&channel, Engine::Dettato, &stop, |url, _| {
                let name = url.path.rsplit('/').next().unwrap();
                let bytes = archive
                    .package()
                    .metadata()
                    .into_iter()
                    .find(|(n, _)| *n == name)
                    .unwrap()
                    .1;
                Ok(http::response(200, bytes.to_vec()))
            })
            .is_err()
        );
        let base = fixture.parent().unwrap().join("native-channel");
        fs::create_dir(&base).unwrap();
        let target = base.join("model.zip");
        let transfer = |url: &Address, _: &AtomicBool, sink: http::Sink<'_>| {
            assert!(
                url.path
                    .ends_with(&format!("{}/models.zip", expected.manifest))
            );
            (sink.progress)(0, Some(raw.len()));
            sink.output.write_all(&raw).unwrap();
            (sink.progress)(raw.len(), Some(raw.len()));
            Ok((http::response(200, Vec::new()), raw.len()))
        };
        let receipt = download(&channel, &expected, &target, &stop, transfer, |_| {}).unwrap();
        let receipt = Receipt::parse(&receipt).unwrap();
        assert!(expected.matches_archive(&receipt));
        assert_eq!(fs::read(&target).unwrap(), raw);
        assert!(
            download(
                &channel,
                &expected,
                &target,
                &stop,
                |_, _, _| panic!("no fetch on collision"),
                |_| {}
            )
            .is_err()
        );
        let wrong = base.join("wrong.zip");
        let mut changed = raw.clone();
        let last = changed.len() - 1;
        changed[last] ^= 1;
        assert!(
            download(
                &channel,
                &expected,
                &wrong,
                &stop,
                |_, _, sink| {
                    (sink.progress)(0, None);
                    sink.output.write_all(&changed).unwrap();
                    (sink.progress)(changed.len(), None);
                    Ok((http::response(200, Vec::new()), changed.len()))
                },
                |_| {}
            )
            .is_err()
        );
        assert!(!wrong.exists());
        let cancelled = base.join("cancel.zip");
        assert_eq!(
            download(&channel, &expected, &cancelled, &stop, transfer, |line| {
                if line.starts_with("link-progress=validate;") {
                    stop.store(true, Ordering::Release);
                }
            })
            .unwrap_err(),
            CANCELLED
        );
        assert!(!cancelled.exists());
        assert_eq!(fs::read_dir(&base).unwrap().count(), 1);
    }
}
