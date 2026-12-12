use pianino_midi::{
    Project,
    notation::{MAX_BYTES, compile, plain_text},
};

fn encodings(s: &str) -> [Vec<u8>; 6] {
    let marked = format!("\u{feff}{s}");
    [
        s.as_bytes().to_vec(),
        marked.as_bytes().to_vec(),
        marked.encode_utf16().flat_map(u16::to_le_bytes).collect(),
        marked.encode_utf16().flat_map(u16::to_be_bytes).collect(),
        marked
            .chars()
            .flat_map(|c| (c as u32).to_le_bytes())
            .collect(),
        marked
            .chars()
            .flat_map(|c| (c as u32).to_be_bytes())
            .collect(),
    ]
}

#[test]
fn plain_scores_preserve_exact_input_in_all_unicode_forms() {
    let phrase = "; Этюд 🎹 е\u{301}\r\nt<1000,7000,81>\tu<6000,250,72>\r; конец\n";
    let expected = compile(phrase).unwrap();
    for bytes in encodings(phrase) {
        let raw = plain_text(&bytes).unwrap().unwrap();
        assert_eq!(raw, phrase);
        assert_eq!(compile(&raw).unwrap().bytes(), expected.bytes());
    }
    for draft in ["", "; Version: 3.0", "\t[tu", "q\n;🎵\r\n[we", "q\tx<"] {
        for bytes in encodings(draft) {
            assert_eq!(plain_text(&bytes).unwrap().as_deref(), Some(draft));
        }
    }
}

#[test]
fn recognized_containers_stay_with_their_own_reader_even_if_damaged() {
    for header in ["MThd", "PNPROJ", "Version:", "Version: 9.5\n"] {
        for mut bytes in encodings(header) {
            assert_eq!(plain_text(&bytes), Ok(None));
            bytes.extend([255, 0, 222]);
            assert_eq!(plain_text(&bytes), Ok(None));
        }
    }
    let sheet = include_str!("../../../fixtures/t05-chords.txt");
    for bytes in encodings(sheet) {
        assert_eq!(plain_text(&bytes), Ok(None));
        assert_eq!(Project::open(&bytes).unwrap().bytes(), bytes);
    }
    for raw in [
        include_bytes!("../../../fixtures/neon-etude.mid").as_slice(),
        include_bytes!("../../../fixtures/p06-dusk.pianino"),
        include_bytes!("../../../fixtures/t05-dusk.autoplay"),
    ] {
        assert_eq!(plain_text(raw), Ok(None));
    }
}

#[test]
fn malformed_unicode_and_embedded_control_codes_are_never_replaced_or_trimmed() {
    for invalid in [
        &[0xc0, 0x80][..],
        &[0xf0, 0x9f],
        &[255, 254, 3],
        &[254, 255, 216, 0],
        &[255, 254, 0, 0, 0, 0, 32, 0],
        &[0, 0, 254, 255, 0, 0, 0],
    ] {
        assert!(plain_text(invalid).is_err());
    }
    for bad in ["q\0we", "\u{1b}tu", "; hi\u{7f}", "qw\u{85}"] {
        for bytes in encodings(bad) {
            assert!(plain_text(&bytes).is_err());
        }
    }
}

#[test]
fn size_limit_counts_decoded_utf8_bytes_and_excludes_the_bom() {
    let mut text = b"\xef\xbb\xbf".to_vec();
    text.resize(MAX_BYTES + 3, b'q');
    assert_eq!(plain_text(&text).unwrap().unwrap().len(), MAX_BYTES);
    text.push(b'q');
    assert!(plain_text(&text).is_err());
    text[..8].copy_from_slice(b"Version:");
    assert_eq!(plain_text(&text), Ok(None));
    // Each BMP symbol uses two bytes in UTF-16 and three in UTF-8.
    let mut utf16 = vec![255, 254];
    utf16.extend(std::iter::repeat_n('音' as u16, MAX_BYTES / 3 + 1).flat_map(u16::to_le_bytes));
    assert!(utf16.len() < MAX_BYTES);
    assert!(plain_text(&utf16).is_err());
}
