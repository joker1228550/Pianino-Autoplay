use pianino_midi::{Project, legacy_export, legacy_stream, project_file};
use std::path::Path;

fn stream(project: &Project, kind: legacy_stream::Stream) -> String {
    let count = legacy_stream::count(project, kind);
    if count == 0 { return "absent".into(); }
    match legacy_stream::encode(project, kind)
        .and_then(|bytes| Project::new(&bytes).map_err(String::from)) {
        Ok(parsed) => format!("ok:events={count}:notes={}", parsed.song().notes.len()),
        Err(reason) => format!("refused:{reason}"),
    }
}

fn run(path: &Path) -> Result<(), String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let project = Project::open(&bytes)?;
    let sheet = project.sheet().ok_or("missing legacy sheet")?;
    let name = path.file_name().unwrap().to_str().unwrap();
    let saved = path.with_extension("pianino");
    project_file::save(&saved, &project, name, None)?;
    let loaded = project_file::load(&saved)?;
    if loaded.project.bytes() != bytes || loaded.project.sheet() != project.sheet()
        || loaded.project.song() != project.song() {
        return Err("project reload changed source or prepared semantics".into());
    }
    let exported = path.with_extension("source.autoplay");
    project_file::export_original(&exported, &loaded.project)?;
    if std::fs::read(&exported).map_err(|e| e.to_string())? != bytes
        || legacy_export::encode(&loaded.project)? != bytes {
        return Err("unedited export differs from original bytes".into());
    }
    println!("sample={name}\tformat={}\tbytes={}\tprepared_notes={}\tkeyboard_duration_us={}\tchannel_events={}\tworkspace={}\tprofile={}\tsustain={}\tsustain_invalid={}\tsustain_removed={}\tnotation_only={}\troundtrip=true\toriginal_export=true\tunedited_autoplay_export=true\tmidi_events_stream={}\tsource_data_stream={}",
        sheet.version, bytes.len(), project.song().notes.len(), project.song().duration_us,
        sheet.events.len(), sheet.workspace.is_some(), sheet.profile.is_some(),
        sheet.sustain.is_some(), sheet.sustain_invalid, sheet.sustain_removed, sheet.notation_only,
        stream(&project, legacy_stream::Stream::MidiEvents),
        stream(&project, legacy_stream::Stream::SourceData));
    Ok(())
}

fn main() {
    let mut failures=0;
    for name in std::env::args_os().skip(1) {
        let path=Path::new(&name);
        if let Err(reason)=run(path) {
            println!("sample={}\terror={reason}", path.file_name().unwrap().to_string_lossy());
            failures+=1;
        }
    }
    std::process::exit(if failures==0 {0} else {1});
}
