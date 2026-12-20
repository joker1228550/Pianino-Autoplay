//! One render route for Studio playback and P04 measurements. The caller
//! captures the owner-thread selection before moving a request to a worker.
use pianino_output::latency::BufferProfile;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Route {
    pub endpoint: Option<String>,
    pub profile: BufferProfile,
}

#[cfg(windows)]
pub(crate) fn open_stereo(route: &Route) -> Result<pianino_output::wasapi::Wasapi, String> {
    use pianino_output::wasapi::Wasapi;
    open_with(
        route,
        Wasapi::open_stereo_profile,
        Wasapi::open_endpoint_stereo_profile,
    )
}

// An explicit endpoint is never converted to a default-device request,
// including when its open fails or the stored identifier is empty.
fn open_with<S>(
    route: &Route,
    default: impl FnOnce(BufferProfile) -> Result<S, String>,
    exact: impl FnOnce(&str, BufferProfile) -> Result<S, String>,
) -> Result<S, String> {
    match route.endpoint.as_deref() {
        Some(id) => exact(id, route.profile),
        None => default(route.profile),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn default_and_explicit_routes_keep_the_opened_stream_identity() {
        let default_key = ("default endpoint | source stereo".to_owned(), 960_u32);
        let explicit_key = ("selected endpoint | source stereo".to_owned(), 480_u32);
        for (selected, profile) in [None, Some("headphones-id")]
            .into_iter()
            .flat_map(|endpoint| {
                [BufferProfile::Stable, BufferProfile::LowLatency]
                    .map(|profile| (endpoint, profile))
            })
        {
            let default_calls = Cell::new(0);
            let exact_calls = Cell::new(0);
            let actual = open_with(
                &Route {
                    endpoint: selected.map(str::to_owned),
                    profile,
                },
                |captured| {
                    assert_eq!(captured, profile);
                    default_calls.set(default_calls.get() + 1);
                    Ok(default_key.clone())
                },
                |id, captured| {
                    assert_eq!(captured, profile);
                    assert_eq!(id, "headphones-id");
                    exact_calls.set(exact_calls.get() + 1);
                    Ok(explicit_key.clone())
                },
            )
            .unwrap();
            if selected.is_none() {
                assert_eq!(actual, default_key);
                assert_eq!((default_calls.get(), exact_calls.get()), (1, 0));
            } else {
                assert_eq!(actual, explicit_key);
                assert_eq!((default_calls.get(), exact_calls.get()), (0, 1));
            }
        }
    }

    #[test]
    fn missing_or_invalid_selected_endpoint_never_falls_back() {
        for (selected, profile) in ["disconnected-headphones", "", "invalid\0id"]
            .into_iter()
            .flat_map(|endpoint| {
                [BufferProfile::Stable, BufferProfile::LowLatency]
                    .map(|profile| (endpoint, profile))
            })
        {
            let calls = Cell::new(0);
            let result = open_with(
                &Route {
                    endpoint: Some(selected.into()),
                    profile,
                },
                |_| -> Result<(), String> { panic!("explicit route fell back to default") },
                |id, captured| {
                    assert_eq!(captured, profile);
                    assert_eq!(id, selected);
                    calls.set(calls.get() + 1);
                    Err("selected endpoint unavailable".into())
                },
            );
            assert_eq!(result, Err("selected endpoint unavailable".into()));
            assert_eq!(calls.get(), 1);
        }
        let result = open_with(
            &Route {
                endpoint: None,
                profile: BufferProfile::LowLatency,
            },
            |captured| -> Result<(), String> {
                assert_eq!(captured, BufferProfile::LowLatency);
                Err("default endpoint unavailable".into())
            },
            |_, _| panic!("default route opened an arbitrary endpoint"),
        );
        assert_eq!(result, Err("default endpoint unavailable".into()));
    }
}
