//! The selected live WebView2 profile owns its disk cache. No cache filename,
//! Chromium layout, recursive deletion or filesystem fallback is used here.
use super::*;
use std::{fs::File, path::Component};

const UNAVAILABLE: &str = "Установленный WebView2 Runtime не предоставляет безопасную очистку дискового кэша. Обновите Microsoft WebView2 Runtime и откройте сайт снова.";
const BOUNDARY: &str =
    "Профиль браузера не подтверждён внутри отдельной папки этого сайта. Очистка не запущена.";

/// Immutable preview plus a lease on the exact profile returned by WebView2.
/// Directory handles deny replacement while the preview or API is active.
pub(crate) struct Plan {
    pub(crate) preview: String,
    generation: u64,
    user_data: PathBuf,
    profile: Com<ffi::Profile2>,
    _directories: Vec<File>,
    // A forced owner teardown can end the native modal loop. Release the COM
    // profile before releasing its STA/loader lease even on that path.
    _runtime: Rc<runtime::Runtime>,
}

fn guard_profile(user_data: &Path, profile: &Path) -> Result<Vec<File>, String> {
    if !user_data.is_absolute()
        || !profile.is_absolute()
        || profile
            .components()
            .any(|part| matches!(part, Component::ParentDir | Component::CurDir))
    {
        return Err(format!("{BOUNDARY} Runtime вернул неполный путь профиля."));
    }
    let root = runtime::sdk_profile_path(user_data)?;
    let target = runtime::sdk_profile_path(profile)?;
    let base: Vec<_> = root.components().collect();
    let parts: Vec<_> = target.components().collect();
    // Profile storage is a bounded descendant of this provider's checked UDF.
    // The SDK chooses its names; only identity, depth and directory type matter.
    if parts.len() <= base.len()
        || parts.len() > base.len() + 8
        || !base.iter().zip(&parts).all(|(a, b)| {
            a.as_os_str()
                .as_encoded_bytes()
                .eq_ignore_ascii_case(b.as_os_str().as_encoded_bytes())
        })
    {
        return Err(format!(
            "{BOUNDARY} Каталог сайта: {}; каталог Runtime: {}.",
            root.display(),
            target.display()
        ));
    }
    let mut path = root.clone();
    let mut pinned = Vec::new();
    for part in std::iter::once(None).chain(parts[base.len()..].iter().map(Some)) {
        if let Some(part) = part {
            let Component::Normal(name) = part else {
                return Err(BOUNDARY.into());
            };
            path.push(name);
        }
        pinned.push(runtime::pin_directory(&path).map_err(|error| format!("{BOUNDARY} {error}"))?);
    }
    Ok(pinned)
}

impl Host {
    pub(crate) fn cache_plan(&self) -> Result<Plan, String> {
        let core = self.core()?;
        let (generation, runtime, provider) = {
            let state = self.state.borrow();
            if state.view.navigating || state.view.capture_pending || state.cache.status().pending {
                return Err("Дождитесь завершения загрузки и чтения этого сайта.".into());
            }
            (
                state.view.generation,
                state.runtime.clone(),
                state.policy.provider,
            )
        };
        let user_data = runtime.profile.clone();
        let core13 = core
            .query::<ffi::WebView13>(&ffi::WEBVIEW13)
            .ok_or(UNAVAILABLE)?;
        let profile: Com<ffi::Profile> =
            unsafe { com::receive(|out| (core13.table().profile)(core13.raw(), out))? };
        let name = com::string(128, |out| unsafe {
            (profile.table().name)(profile.raw(), out)
        })?;
        let path = com::string(2048, |out| unsafe {
            (profile.table().path)(profile.raw(), out)
        })?;
        let mut private = -1;
        com::checked(
            unsafe { (profile.table().private)(profile.raw(), &mut private) },
            BOUNDARY,
        )?;
        let name = cache_policy::profile_label(&name, private)
            .map_err(|reason| format!("{BOUNDARY} {reason}"))?;
        if path.chars().any(char::is_control) {
            return Err(format!(
                "{BOUNDARY} Runtime вернул путь профиля с управляющими символами."
            ));
        }
        let directories = guard_profile(&user_data, Path::new(&path))?;
        let profile = profile
            .query::<ffi::Profile2>(&ffi::PROFILE2)
            .ok_or(UNAVAILABLE)?;
        let site = match provider {
            SourceId::OnlineSequencer => "Online Sequencer",
            SourceId::VirtualPiano => "Virtual Piano",
            _ => return Err(BOUNDARY.into()),
        };
        Ok(Plan {
            preview: format!(
                "Сайт: {site}\nПрофиль WebView2: {name}\nПапка: {path}\n\nОчистить дисковый кэш страниц и ресурсов этого сайта?\n\nCookies, вход на сайт, история, пароли, localStorage и service workers сохраняются. Музыка, проекты, обложки, распознавание, модели и другие профили не входят в эту область.\n\nWebView2 не сообщает число файлов и освобождённые байты. Результат будет показан после ответа Runtime. Открытая страница может снова наполнить кэш. Во время очистки дождитесь результата перед закрытием окна."
            ),
            generation,
            user_data,
            profile,
            _directories: directories,
            _runtime: runtime,
        })
    }

    pub(crate) fn clear_cache(&self, plan: Plan) -> Result<(), String> {
        let request = {
            let mut state = self.state.borrow_mut();
            let idle = state.runtime.apartment.check()
                && state.view.phase == Phase::Ready
                && !state.view.navigating
                && !state.view.capture_pending;
            if state.view.generation != plan.generation || state.runtime.profile != plan.user_data {
                return Err(
                    "Окно или профиль сайта изменились. Снова откройте просмотр очистки кэша."
                        .into(),
                );
            }
            let request = state.cache.begin(plan.generation, idle)?;
            state.view.cache = state.cache.status();
            // Maintenance owns the next status line. Preserve the actual HTTP
            // status/capture eligibility, but do not overwrite its completion
            // with an older navigation error on the next UI poll.
            state.view.error = None;
            state.cache_started = Some(Instant::now());
            state.cache_wait_reported = false;
            state.cache_target = Some(plan);
            state.changed();
            request
        };
        let callback =
            handlers::Callback::create(&self.state, handlers::Kind::CacheCleared(request));
        let profile = self
            .state
            .borrow()
            .cache_target
            .as_ref()
            .unwrap()
            .profile
            .clone();
        // Never widen this mask. In particular ALL_SITE / ALL_PROFILE include
        // authentication and persistent site data, and CACHE_STORAGE is DOM data.
        let hr = unsafe {
            (profile.table().clear_data)(profile.raw(), cache_policy::DISK_CACHE, callback.raw())
        };
        if hr != ffi::S_OK {
            self.state.borrow_mut().finish_cache(request, hr);
            return Err(com::error("WebView2 не принял очистку кэша", hr));
        }
        Ok(())
    }
}

impl State {
    pub(super) fn finish_cache(&mut self, request: cache_policy::Request, hr: ffi::Hr) {
        if !self.cache.complete(request, hr) {
            return;
        }
        self.view.cache = self.cache.status();
        self.cache_target = None;
        self.cache_started = None;
        self.emit(Event::CacheFinished(if hr == ffi::S_OK {
            Ok(())
        } else {
            Err(com::error(
                "WebView2 не подтвердил очистку кэша; освобождённый объём неизвестен",
                hr,
            ))
        }));
        self.changed();
    }

    pub(super) fn interrupt_cache(&mut self) {
        if self.cache.interrupted() {
            self.view.cache = self.cache.status();
            self.cache_target = None;
            self.cache_started = None;
            self.emit(Event::CacheFinished(Err(
                "Работа браузера прервалась. Результат очистки кэша не подтверждён.".into(),
            )));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs::{self, OpenOptions},
        os::windows::fs::OpenOptionsExt,
        sync::atomic::{AtomicU64, Ordering},
    };
    static NEXT: AtomicU64 = AtomicU64::new(0);

    #[test]
    fn profile_guard_rejects_siblings_parent_missing_file_and_excess_depth() {
        let root = std::env::temp_dir().join(format!(
            "pianino-cache-boundary-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let selected = root.join("online-sequencer");
        let profile = selected.join("opaque-runtime-name").join("Default");
        let other = root.join("virtual-piano").join("Default");
        fs::create_dir_all(&profile).unwrap();
        fs::create_dir_all(&other).unwrap();
        fs::write(selected.join("not-directory"), b"protected").unwrap();
        let pinned = guard_profile(&selected, &profile).unwrap();
        assert!(guard_profile(&root.join("ONLINE-SEQUENCER"), &profile).is_ok());
        assert!(fs::rename(&profile, selected.join("swapped")).is_err());
        assert!(fs::rename(profile.parent().unwrap(), selected.join("swapped-parent")).is_err());
        assert!(fs::rename(&selected, root.join("swapped-site")).is_err());
        assert!(fs::remove_dir(&profile).is_err());
        // Pinning directory identity must not freeze the browser's child data.
        let child = profile.join("runtime-resource");
        fs::write(&child, b"cache resource").unwrap();
        let moved = profile.join("runtime-resource-moved");
        fs::rename(&child, &moved).unwrap();
        assert_eq!(fs::read(&moved).unwrap(), b"cache resource");
        fs::remove_file(moved).unwrap();
        assert!(guard_profile(&selected, &other).is_err());
        assert!(guard_profile(&selected, &selected).is_err());
        assert!(guard_profile(&selected, &selected.join("..\\virtual-piano\\Default")).is_err());
        assert!(guard_profile(&selected, &selected.join("absent")).is_err());
        assert!(guard_profile(&selected, &selected.join("not-directory")).is_err());
        assert!(guard_profile(&selected, &selected.join("a\\b\\c\\d\\e\\f\\g\\h\\i")).is_err());
        assert_eq!(
            fs::read(selected.join("not-directory")).unwrap(),
            b"protected"
        );
        assert!(other.is_dir());
        drop(pinned);
        // Positive release control: the same rename is allowed after the
        // actual handles are gone; an unrelated ACL cannot satisfy refusal.
        let swapped = selected.join("swapped");
        fs::rename(&profile, &swapped).unwrap();
        fs::rename(&swapped, &profile).unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn busy_profile_directory_refuses_until_the_other_lease_is_released() {
        let root = std::env::temp_dir().join(format!(
            "pianino-cache-busy-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let profile = root.join("profile");
        fs::create_dir_all(&profile).unwrap();
        fs::write(profile.join("keep"), b"protected existing bytes").unwrap();
        // A concurrent operation with DELETE access (rename/replacement) is
        // incompatible with the preview's no-replacement directory lease.
        let lease = OpenOptions::new()
            .access_mode(0x10000)
            .share_mode(7)
            .custom_flags(0x02000000 | 0x00200000)
            .open(&profile)
            .unwrap();
        assert!(guard_profile(&root, &profile).is_err());
        assert_eq!(
            fs::read(profile.join("keep")).unwrap(),
            b"protected existing bytes"
        );
        drop(lease);
        assert!(guard_profile(&root, &profile).is_ok());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn junction_profile_cannot_redirect_maintenance() {
        let root = std::env::temp_dir().join(format!(
            "pianino-cache-junction-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let selected = root.join("selected");
        let outside = root.join("other-profile");
        fs::create_dir_all(&selected).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("keep.mid"), b"source music").unwrap();
        let link = selected.join("profile-link");
        let result = std::process::Command::new("cmd.exe")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(&link)
            .arg(&outside)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(guard_profile(&selected, &link).is_err());
        assert_eq!(fs::read(outside.join("keep.mid")).unwrap(), b"source music");
        fs::remove_dir(link).unwrap();
        fs::remove_dir_all(root).unwrap();
    }
}
