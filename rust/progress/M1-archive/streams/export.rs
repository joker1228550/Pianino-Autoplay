//! Input arguments are a fresh export directory and identified source files.
//! The evidence contains only hashes and measurements, no archived songs.
use pianino_midi::{
    Project,
    legacy_stream::{Stream, count, save},
};
use std::{env, fs, path::PathBuf};

fn main() {
    let mut args = env::args_os().skip(1).map(PathBuf::from);
    let dir = args.next().unwrap();
    println!("id,stream,messages,notes,smf_us");
    for path in args {
        let id = path.file_stem().unwrap().to_str().unwrap();
        let project = Project::open(&fs::read(&path).unwrap()).unwrap();
        for stream in [Stream::MidiEvents, Stream::SourceData] {
            let messages = count(&project, stream);
            if messages == 0 {
                continue;
            }
            let output = dir.join(format!("{id}-{stream:?}.mid"));
            save(&output, &project, stream).unwrap();
            let data = fs::read(output).unwrap();
            let imported = Project::new(&data).unwrap();
            assert_eq!(imported.bytes(), data);
            let song = imported.original();
            assert_eq!((song.format, song.track_count, song.ppq), (0, 1, 25000));
            let raw = project.sheet().unwrap();
            let events = match stream {
                Stream::MidiEvents => &raw.events,
                Stream::SourceData => &raw.workspace.as_ref().unwrap().source_events,
            };
            let mut notes = song.notes.iter();
            for event in events.iter().filter(|e| e.status >> 4 == 9 && e.data2 > 0) {
                let n = notes.next().unwrap();
                assert_eq!(
                    (n.pitch, n.velocity, n.channel),
                    (event.data1, event.data2, event.status & 15)
                );
                assert!((n.start_us as f64 - event.time_ms * 1000.).abs() <= 10.00001);
            }
            assert!(notes.next().is_none());
            println!(
                "{id},{stream:?},{messages},{},{}",
                song.notes.len(),
                song.duration_us
            );
        }
    }
}
