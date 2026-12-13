//! Run the production importer and both lossless export paths on one input.
//! Only the temporary working directory receives files.
use pianino_midi::{Project, legacy_export, project_file};
use std::{env, io::Read, path::Path};

fn main() {
    let name = env::args().nth(1).unwrap();
    let mut bytes = Vec::new();
    std::io::stdin().read_to_end(&mut bytes).unwrap();
    let project = match Project::open(&bytes) {
        Ok(value) => value,
        Err(message) => {
            println!("error\t{message}");
            return;
        }
    };
    let sheet = project.sheet().unwrap();
    assert_eq!(sheet.version, "3.1");
    assert!(sheet.events.is_empty());
    assert_eq!(project.bytes(), bytes);
    assert_eq!(legacy_export::encode(&project).unwrap(), bytes);

    let path = Path::new("round.pianino");
    let revision = project_file::save(path, &project, &name, None).unwrap();
    let restored = project_file::load(path).unwrap();
    assert_eq!(restored.name, name);
    assert_eq!(restored.revision, revision);
    let copy = restored.project;
    assert_eq!(copy.bytes(), bytes);
    assert_eq!(copy.sheet(), Some(sheet));
    assert_eq!(copy.song(), project.song());
    project_file::export_original(Path::new("original.autoplay"), &copy).unwrap();
    legacy_export::save(Path::new("score.autoplay"), &copy).unwrap();

    // Keep the source projection in milliseconds separate from the editor's
    // tick-rounded timestamps. Report the key by scalar value to preserve it.
    let song = copy.song();
    assert_eq!(sheet.notes.len(), song.notes.len());
    println!(
        "{}\t{}\t{}",
        sheet.version, sheet.duration_ms, song.duration_us
    );
    for (raw, rendered) in sheet.notes.iter().zip(&song.notes) {
        assert_eq!(
            (raw.pitch, raw.velocity),
            (rendered.pitch, rendered.velocity)
        );
        println!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}",
            u32::from(raw.character),
            raw.pitch,
            raw.velocity,
            raw.start_ms,
            raw.duration_ms,
            rendered.start_us,
            rendered.end_us,
        );
    }
}
