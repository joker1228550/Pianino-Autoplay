//! Exact preview-bank admission. Ordinary launches retain the stock bank pin;
//! the existing tiny synthetic fixture needs both CI mode and a named opt-in.
use pianino_midi::project_file::sha256;
use pianino_preview::bank::Bank;

pub const CI_FIXTURE: &str = "pianino-preview-bank-v1";
const STOCK: [u8; 32] = [
    50, 147, 94, 118, 71, 89, 189, 150, 232, 81, 49, 136, 63, 97, 55, 111, 203, 78, 105, 100, 207,
    232, 189, 114, 214, 184, 209, 204, 81, 202, 205, 182,
];
const FIXTURE: [u8; 32] = [
    221, 70, 65, 93, 10, 197, 120, 37, 34, 89, 3, 145, 165, 191, 88, 74, 33, 136, 219, 22, 92, 168,
    140, 208, 199, 117, 82, 157, 127, 194, 158, 178,
];

pub fn decode(bytes: &[u8], ci: bool, fixture: Option<&str>) -> Result<Bank, &'static str> {
    let identity = sha256(bytes);
    if identity != STOCK
        && !(ci && fixture == Some(CI_FIXTURE) && bytes.len() == 3984 && identity == FIXTURE)
    {
        return Err("Файл не совпадает со штатным банком Pianino 3.18.7");
    }
    // The named fixture has no separate parser or permissive decode route.
    Bank::decode(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Vec<u8> {
        // Match preview::bank::fixture and the local-only Windows UI inputs.
        let mut bytes = b"PNPIANO1".to_vec();
        bytes.extend(44_100_i32.to_le_bytes());
        bytes.extend(66_i32.to_le_bytes());
        bytes.extend(0.6_f64.to_le_bytes());
        for (low, high, polarity) in [(1, 80, 1_i16), (81, 127, -1_i16)] {
            for region in 0..33_i32 {
                let first = 21 + region * 88 / 33;
                let last = 20 + (region + 1) * 88 / 33;
                let (start, end) = if last == 108 { (-1, -1) } else { (1, 5) };
                for value in [first, last, first, low, high, start, end, 6] {
                    bytes.extend(value.to_le_bytes());
                }
                bytes.extend(0.0_f64.to_le_bytes());
                bytes.extend(1.0_f64.to_le_bytes());
                for value in [4096_i16, 8192, 16384, -8192, -16384, 24576] {
                    bytes.extend((value * polarity).to_le_bytes());
                }
            }
        }
        bytes
    }

    #[test]
    fn synthetic_bank_needs_ci_and_the_exact_named_opt_in() {
        let bytes = fixture();
        assert_eq!(bytes.len(), 3984);
        assert_eq!(sha256(&bytes), FIXTURE);
        assert!(decode(&bytes, true, Some(CI_FIXTURE)).is_ok());
        for (ci, name) in [
            (false, None),
            (false, Some(CI_FIXTURE)),
            (true, None),
            (true, Some("")),
            (true, Some("pianino-preview-bank-v2")),
        ] {
            assert!(decode(&bytes, ci, name).is_err());
        }
    }

    #[test]
    fn ci_fixture_route_rejects_changed_decodable_and_malformed_banks() {
        let original = fixture();
        let mut changed = original.clone();
        // Another valid PCM value still decodes, but is not the admitted bank.
        changed[72] ^= 1;
        assert!(Bank::decode(&changed).is_ok());
        for bytes in [
            changed,
            original[..3983].to_vec(),
            [original, vec![0]].concat(),
            vec![0; 3984],
        ] {
            assert!(decode(&bytes, true, Some(CI_FIXTURE)).is_err());
        }
    }
}
