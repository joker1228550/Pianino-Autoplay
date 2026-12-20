use super::*;

fn document(engine: Engine) -> Manifest {
    let mut entries: Vec<_> = engine
        .pins()
        .into_iter()
        .map(|(name, bytes, hash)| Entry {
            name,
            bytes,
            sha256: hash.into(),
        })
        .collect();
    entries.extend(
        engine
            .licenses()
            .into_iter()
            .map(|(name, _, sha256)| Entry {
                name,
                bytes: 32,
                sha256,
            }),
    );
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    Manifest {
        engine,
        sequence: 7,
        publisher: "1".repeat(64),
        entries,
    }
}

#[test]
fn current_native_inventory_is_the_only_accepted_graph_set() {
    for engine in [Engine::BasicPitch, Engine::Dettato] {
        let m = document(engine);
        assert_eq!(
            Manifest::parse(m.encode().as_bytes(), &m.publisher).unwrap(),
            m
        );
        assert!(m.total_bytes() < TOTAL_LIMIT);
        let mut missing = m.clone();
        missing.entries.pop();
        assert!(Manifest::parse(missing.encode().as_bytes(), &m.publisher).is_err());
        for i in 0..m.entries.len() {
            let mut changed = m.clone();
            changed.entries[i].sha256 = "2".repeat(64);
            assert!(Manifest::parse(changed.encode().as_bytes(), &m.publisher).is_err());
        }
    }
    assert_eq!(
        Engine::Dettato
            .pins()
            .iter()
            .map(|(_, n, _)| *n)
            .sum::<u64>(),
        112_763_490
    );
    assert_eq!(Engine::BasicPitch.pins()[0].1, 230_444);
}

#[test]
fn signature_domain_version_purpose_and_canonical_bounds_are_strict() {
    let m = document(Engine::BasicPitch);
    let good = m.encode();
    for bad in [
        good.replace("PNMODEL1", "PNUP4"),
        good.replace("PianinoStudio.Rust.Models", "PianinoStudio.Rust"),
        good.replace("windows-x86_64", "linux-x86_64"),
        good.replace("3.18.7", "3.18.8"),
        good.replace("RSA3072-SHA256-PKCS1", "none"),
        good.replace("basic-pitch\n", "dettato-native\n"),
        good.replace("\n7\n", "\n07\n"),
        good.replace("\n7\n", "\n0\n"),
        good.replace("\n7\n", "\n18446744073709551616\n"),
        good.replace('\n', "\r\n"),
        good.replace("LICENSE.txt", "../LICENSE.txt"),
        good.replace("LICENSE.txt", "license.txt"),
        good.replace(";230444;", ";230445;"),
        good.replace("file=LICENSE.txt;32;", "file=LICENSE.txt;65537;"),
        format!("{good}\n"),
        good.trim_end().into(),
        format!("\u{feff}{good}"),
    ] {
        assert!(
            Manifest::parse(bad.as_bytes(), &m.publisher).is_err(),
            "{bad}"
        );
    }
    assert!(Manifest::parse(good.as_bytes(), &"2".repeat(64)).is_err());
    assert!(Manifest::parse(&vec![b'a'; MANIFEST_LIMIT + 1], &m.publisher).is_err());
}

#[test]
fn unsigned_runtime_keys_and_changed_repair_engine_cannot_authorize_a_package() {
    let m = document(Engine::BasicPitch);
    let key = vec![128; 384];
    assert!(
        Package::authenticate_with(
            &hex(&sha256(&key)),
            m.encode().as_bytes(),
            &key,
            &vec![0; 384]
        )
        .is_err()
    );
    assert!(
        Package::authenticate_with(&"0".repeat(64), m.encode().as_bytes(), &key, &vec![0; 384])
            .is_err()
    );
    let old = Package::storage_fixture(m.entries.clone());
    let mut next = old.clone();
    next.manifest.sequence = 2;
    assert!(old.accepts_repair(&next));
    next.manifest.sequence = 0;
    assert!(!old.accepts_repair(&next));
    next.manifest.sequence = 2;
    next.manifest.engine = Engine::Dettato;
    assert!(!old.accepts_repair(&next));
    next.manifest.engine = Engine::BasicPitch;
    next.manifest.publisher = "2".repeat(64);
    assert!(!old.accepts_repair(&next));
}

#[cfg(windows)]
#[test]
fn actual_cng_signature_checks_exact_signed_fixture_and_changed_inputs() {
    let raw = include_bytes!("fixtures/models.manifest");
    let public = include_bytes!("fixtures/publisher.rsa");
    let signature = include_bytes!("fixtures/models.sig");
    let anchor = hex(&sha256(public));
    let result = Package::authenticate_with(&anchor, raw, public, signature).unwrap();
    assert_eq!(result.manifest().engine(), Engine::BasicPitch);
    assert_eq!(result.manifest().entries().len(), 3);
    let mut changed = raw.to_vec();
    changed[0] ^= 1;
    assert!(Package::authenticate_with(&anchor, &changed, public, signature).is_err());
    let mut changed = signature.to_vec();
    changed[77] ^= 1;
    assert!(Package::authenticate_with(&anchor, raw, public, &changed).is_err());
    assert!(Package::authenticate_with(&"0".repeat(64), raw, public, signature).is_err());
    assert!(Package::authenticate_with(&anchor, raw, &public[..383], signature).is_err());
    if option_env!("PN_MODEL_ANCHOR").is_none() {
        assert_eq!(
            Package::authenticate(raw, public, signature)
                .err()
                .as_deref(),
            Some(NO_PUBLISHER)
        );
    }
}
