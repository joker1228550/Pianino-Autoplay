//! Ordered instrument vocabulary from Dettato 2.0.1, grouper/instruments.py,
//! KobiMusic 097b0bd, Apache-2.0. Program and family credit are part of
//! the pinned model contract, not names inferred from MIDI programs.
use super::INVALID;
use pianino_midi::legacy::JsonReader;

pub const COUNT: usize = 73;
pub const TABLE: [(&str, u8, u16); COUNT] = [
    ("piano", 0, 1),
    ("electric_piano", 4, 1),
    ("harpsichord", 6, 1),
    ("clavinet", 7, 1),
    ("harp", 46, 3),
    ("celesta", 8, 5),
    ("glockenspiel", 9, 4),
    ("music_box", 10, 4),
    ("vibraphone", 11, 4),
    ("marimba", 12, 4),
    ("xylophone", 13, 4),
    ("tubular_bells", 14, 4),
    ("dulcimer", 15, 6),
    ("kalimba", 108, 4),
    ("tinkle_bell", 112, 4),
    ("steel_drums", 114, 4),
    ("organ", 16, 8),
    ("church_organ", 19, 8),
    ("reed_organ", 20, 8),
    ("accordion", 21, 8),
    ("harmonica", 22, 24),
    ("acoustic_guitar", 24, 2),
    ("electric_guitar", 26, 2),
    ("sitar", 104, 2),
    ("banjo", 105, 2),
    ("shamisen", 106, 2),
    ("koto", 107, 2),
    ("double_bass", 32, 96),
    ("electric_bass", 33, 32),
    ("synth_bass", 38, 160),
    ("violin", 40, 64),
    ("viola", 41, 64),
    ("cello", 42, 64),
    ("string_ensemble", 44, 64),
    ("synth_strings", 50, 192),
    ("voice", 52, 256),
    ("synth_voice", 54, 384),
    ("trumpet", 56, 512),
    ("trombone", 57, 512),
    ("tuba", 58, 512),
    ("french_horn", 60, 512),
    ("brass_section", 61, 512),
    ("synth_brass", 62, 640),
    ("soprano_sax", 64, 16),
    ("alto_sax", 65, 16),
    ("tenor_sax", 66, 16),
    ("baritone_sax", 67, 16),
    ("oboe", 68, 16),
    ("english_horn", 69, 16),
    ("bassoon", 70, 16),
    ("clarinet", 71, 16),
    ("bagpipe", 109, 16),
    ("shanai", 111, 16),
    ("piccolo", 72, 1024),
    ("flute", 73, 1024),
    ("recorder", 74, 1024),
    ("pan_flute", 75, 1024),
    ("blown_bottle", 76, 1024),
    ("shakuhachi", 77, 1024),
    ("whistle", 78, 1024),
    ("ocarina", 79, 1024),
    ("orchestra_hit", 55, 128),
    ("synth_lead", 80, 128),
    ("synth_pad", 88, 128),
    ("synth_fx", 96, 128),
    ("timpani", 47, 2048),
    ("agogo", 113, 2048),
    ("woodblock", 115, 2048),
    ("taiko", 116, 2048),
    ("melodic_tom", 117, 2048),
    ("synth_drum", 118, 2176),
    ("reverse_cymbal", 119, 2048),
    ("sound_effect", 120, 4096),
];

pub(super) fn read(r: &mut JsonReader<'_>) -> Result<(), &'static str> {
    let mut i = 0;
    r.array(|r| {
        let name = r.string()?;
        if TABLE.get(i).map(|t| t.0) != Some(name.as_ref()) {
            return Err(INVALID);
        }
        i += 1;
        Ok(())
    })?;
    if i != COUNT {
        return Err(INVALID);
    }
    Ok(())
}

pub fn credit(predicted: usize, actual: usize) -> Option<f64> {
    let a = TABLE.get(predicted)?;
    let b = TABLE.get(actual)?;
    Some(if predicted == actual {
        1.
    } else if a.2 & b.2 != 0 {
        0.5
    } else {
        0.
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // Diagnostic-only compiled native vocabulary receipt. No runtime
    // selector or writer is changed; CI independently compares upstream.
    #[test]
    fn diagnostic_taxonomy_receipt() {
        let programs: std::collections::BTreeSet<_> = TABLE.iter().map(|t| t.1).collect();
        assert_eq!(programs.len(), COUNT);
        assert_eq!(TABLE[22], ("electric_guitar", 26, 2));
        assert_eq!(TABLE[28], ("electric_bass", 33, 32));
        assert!(!programs.contains(&29));
        assert_eq!(TABLE[22].2 & TABLE[28].2, 0);
        let rows = TABLE
            .iter()
            .enumerate()
            .map(|(index, &(name, program, family))| {
                format!(
                    r#"{{"index":{index},"name":"{name}","program":{program},"family":{family}}}"#
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        println!(r#"TAXONOMY_NATIVE_V1 {{"rows":[{rows}],"production_changed":false}}"#);
    }

    #[test]
    fn vocabulary_is_ordered_and_credit_is_symmetric() {
        assert_eq!(TABLE[0].0, "piano");
        assert_eq!(TABLE[72].0, "sound_effect");
        assert_eq!(TABLE[72].1, 120);
        assert_eq!(credit(0, 1), Some(0.5));
        assert_eq!(credit(0, 0), Some(1.));
        assert_eq!(credit(0, 72), Some(0.));
        for i in 0..COUNT {
            for j in 0..COUNT {
                assert_eq!(credit(i, j), credit(j, i));
            }
        }
    }
}
