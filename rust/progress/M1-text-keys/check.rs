//! Build via check.py in a temporary tree using the real Neon editor and profiles.
#![allow(dead_code)]
mod latency;
mod notes;
mod shortcuts;
use shortcuts::{ACTIONS, Bindings, Editor};
use std::io::Write;
use std::path::Path;

fn verify(path: &Path, bindings: Bindings) {
    shortcuts::save(path, &bindings).unwrap();
    assert_eq!(shortcuts::load(path).unwrap(), bindings);
    for (a, &vk) in ACTIONS.iter().zip(&bindings.0) {
        for bit in 0..12 {
            let scope = 1 << bit;
            if a.scope & scope == 0 {
                continue;
            }
            assert_eq!(bindings.label(scope, a.command), shortcuts::name(vk));
            if vk != 0 {
                assert_eq!(bindings.resolve(scope, vk), Some(a.command));
            }
        }
    }
}

fn matrix(dir: &Path) {
    let file = dir.join("bindings.v1");
    let mut csv = std::fs::File::create(dir.join("profiles.csv")).unwrap();
    writeln!(csv,"index,group,action,allowed_without_peers,direct_in_extended,confirmed_swaps,declined_conflicts,file_checks").unwrap();
    let mut total = [0; 5];
    for (i, a) in ACTIONS.iter().enumerate() {
        let mut row = [0; 5];
        let base = Bindings::extended();
        for vk in (1u16..=512).chain([u16::MAX]) {
            let mut single = Bindings::empty();
            let valid = single.set(i, vk).is_ok();
            if !valid {
                assert_eq!(single, Bindings::empty());
            }
            let mut ui = Editor::new(base);
            ui.listening = Some(i);
            ui.bind(i, vk);
            if !valid {
                assert_eq!(ui.draft, base);
                assert!(ui.swap.is_none());
                continue;
            }
            row[0] += 1;
            if let Some(j) = ui.swap {
                assert_eq!(ui.draft, base);
                assert_eq!(base.0[j], vk);
                ui.cancel_capture();
                ui.confirm_swap();
                assert_eq!(ui.draft, base);
                ui.listening = Some(i);
                ui.bind(i, vk);
                ui.confirm_swap();
                let mut expected = base;
                expected.0.swap(i, j);
                assert_eq!(ui.draft, expected);
                row[2] += 1;
            } else if ui.listening.is_some() {
                assert_eq!(ui.draft, base);
                assert!(!ui.notice.is_empty());
                row[3] += 1;
                continue;
            } else {
                let mut expected = base;
                expected.0[i] = vk;
                assert_eq!(ui.draft, expected);
                row[1] += 1;
            }
            verify(&file, ui.draft);
            row[4] += 1;
        }
        let mut cleared = base;
        cleared.set(i, 0).unwrap();
        verify(&file, cleared);
        row[4] += 1;
        assert_eq!(row[0], row[1] + row[2] + row[3]);
        writeln!(
            csv,
            "{i},{},{},{},{},{},{},{}",
            a.group, a.name, row[0], row[1], row[2], row[3], row[4]
        )
        .unwrap();
        for (sum, addition) in total.iter_mut().zip(row) {
            *sum += addition;
        }
    }
    println!("Actions={} totals={total:?}", ACTIONS.len());
}

fn unicode(path: &Path) {
    use notes::pad::{Motion, Pad};
    let (mut cases, mut positions) = (0, 0);
    for line in std::fs::read_to_string(path).unwrap().lines() {
        let test = line.split('#').next().unwrap().trim();
        if test.is_empty() {
            continue;
        }
        let mut s = String::new();
        let mut bounds = Vec::new();
        for token in test.split_whitespace() {
            match token {
                "÷" => bounds.push((s.len(), s.encode_utf16().count())),
                "×" => {}
                hex => s.push(char::from_u32(u32::from_str_radix(hex, 16).unwrap()).unwrap()),
            }
        }
        let mut p = Pad::new(s.clone());
        // UAX #29 graphemes govern caret movement, including CRLF.
        for &(b, u) in bounds.iter().skip(1) {
            p.move_caret(Motion::Right, false);
            assert_eq!((p.caret(), p.to_utf16(p.caret())), (b, u), "{test} right");
        }
        for &(b, u) in bounds.iter().rev().skip(1) {
            p.move_caret(Motion::Left, false);
            assert_eq!((p.caret(), p.to_utf16(p.caret())), (b, u), "{test} left");
        }
        // Byte/UTF-16 conversion preserves every scalar boundary, even
        // inside one grapheme. Round down only within a scalar.
        let scalars = (0..=s.len())
            .filter(|&n| s.is_char_boundary(n))
            .map(|n| (n, s[..n].encode_utf16().count()))
            .collect::<Vec<_>>();
        for i in 0..=s.len() {
            let &(b, u) = scalars.iter().rev().find(|(b, _)| *b <= i).unwrap();
            assert_eq!(p.to_utf16(i), u, "{test} at byte {i}");
            assert_eq!(p.from_utf16(u), b);
            positions += 1;
        }
        for i in 0..=s.encode_utf16().count() {
            let &(b, _) = scalars.iter().rev().find(|(_, u)| *u <= i).unwrap();
            assert_eq!(p.from_utf16(i), b, "{test} at unit {i}");
            positions += 1;
        }
        cases += 1;
    }
    assert_eq!(cases, 1187);
    println!("Unicode 15.1: {cases} cases, {positions} positions");
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    if let Some(fixture) = args.next() {
        unicode(Path::new(&fixture))
    }
    matrix(Path::new("."));
    if std::env::var_os("PIANINO_TEXT_LATENCY").is_some() {
        latency::run();
    }
}
