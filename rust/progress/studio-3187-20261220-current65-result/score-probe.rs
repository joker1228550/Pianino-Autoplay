#![allow(dead_code)]
#[path = "/workspace/scratch/18ee926994bb/Pianino-Autoplay/rust/crates/neon/src/bundle/manifest.rs"]
mod manifest;
#[path = "/workspace/scratch/18ee926994bb/Pianino-Autoplay/rust/crates/neon/src/bundle/image.rs"]
mod image;
use pianino_midi::{Project, legacy_export, project_file};
use std::{collections::BTreeMap, fs, path::Path, io::Write};

fn hex(bytes: &[u8]) -> String { bytes.iter().map(|b| format!("{b:02x}")).collect() }
fn create(path: &Path, bytes: &[u8]) -> Result<(), String> {
 let mut file=fs::OpenOptions::new().write(true).create_new(true).open(path).map_err(|e| e.to_string())?;
 file.write_all(bytes).map_err(|e|e.to_string())
}
fn run(root: &Path) -> Result<(), String> {
 let raw=fs::read(root.join("input/library.json")).map_err(|e|e.to_string())?;
 let library=manifest::parse(&raw)?;
 let canonical=manifest::encode(&library)?;
 let canonical_again=manifest::encode(&manifest::parse(&canonical)?)?;
 if canonical_again!=canonical { return Err("non-idempotent canonical encoder".into()); }
 create(&root.join("library.canonical.aggregate.json"), &canonical)?;
 let mut versions=BTreeMap::<String,usize>::new();
 let mut notes=0usize; let mut events=0usize; let mut bytes=0usize;
 let mut workspaces=0usize; let mut profiles=0usize; let mut sustain=0usize;
 let mut failures=0usize; let mut original_bytes=0usize; let mut originals=0usize;
 let mut original_notes=0usize; let mut covers=0usize; let mut missing_covers=0usize;
 let mut original_errors=BTreeMap::<String,usize>::new(); let mut originals_playable=0usize;
 let rounds=root.join("roundtrip-aggregate"); fs::create_dir(&rounds).map_err(|e|e.to_string())?;
 for (i,track) in library.tracks.iter().enumerate() {
  let source=root.join("input/songs").join(format!("{}.{}",track.id,track.ext));
  let raw=fs::read(&source).map_err(|e|e.to_string())?;
  if project_file::sha256(&raw)!=track.digest { return Err("track hash mismatch".into()); }
  match Project::open(&raw) {
   Ok(project) => {
    let sheet=project.sheet().ok_or("missing keyboard sheet")?;
    if project.bytes()!=raw || legacy_export::encode(&project)?!=raw { return Err("source bytes changed".into()); }
    if project.song().notes.is_empty() { return Err("empty prepared song".into()); }
    bytes+=raw.len();notes+=project.song().notes.len();events+=sheet.events.len();
    workspaces+=usize::from(sheet.workspace.is_some());profiles+=usize::from(sheet.profile.is_some());sustain+=usize::from(sheet.sustain.is_some());
    *versions.entry(sheet.version.to_string()).or_default()+=1;
    let path=rounds.join(format!("{i:03}.pianino"));
    project_file::save(&path,&project,"source.autoplay",None)?;
    let loaded=project_file::load(&path)?;
    if loaded.project.bytes()!=raw || loaded.project.sheet()!=project.sheet() || loaded.project.song()!=project.song() {
     return Err("project roundtrip changed semantics".into());
    }
    if let Some(hash)=track.original {
     let original=fs::read(root.join("input/originals").join(format!("{}.mid",hex(&hash)))).map_err(|e|e.to_string())?;
     if project_file::sha256(&original)!=hash { return Err("original hash mismatch".into()); }
     let workspace=sheet.workspace.as_ref().ok_or("original missing workspace link")?;
     if workspace.original_midi_sha256!=hex(&hash) { return Err("workspace original mismatch".into()); }
     originals+=1; original_bytes+=original.len();
     match pianino_midi::parse(&original) {
      Ok(parsed)=>{originals_playable+=1;original_notes+=parsed.notes.len();},
      Err(error)=>{*original_errors.entry(error.to_string()).or_default()+=1;},
     }
    }
    if let Some(hash)=track.cover {
     let cover=fs::read(root.join("input/covers").join(format!("{}.image",track.id))).map_err(|e|e.to_string())?;
     if project_file::sha256(&cover)!=hash || !image::valid(&cover) { return Err("cover mismatch or invalid".into()); }
     covers+=1;
    } else if track.required_cover() { missing_covers+=1; }
   },
   Err(_) => failures+=1,
  }
 }
 println!("{{\"tracks\":{},\"decoded\":{},\"decode_failures\":{},\"song_bytes\":{},\"prepared_notes\":{},\"channel_events\":{},\"workspaces\":{},\"profiles\":{},\"sustain\":{},\"roundtrip_equal\":{},\"source_export_equal\":{},\"originals_hash_linked\":{},\"originals_playable\":{},\"original_bytes\":{},\"original_notes\":{},\"covers_valid\":{},\"unresolved_cover_claims\":{},\"canonical_source_equal\":{},\"canonical_bytes\":{},\"canonical_sha256\":\"{}\",\"canonical_idempotent\":true,\"versions\":{:?},\"original_parse_errors\":{:?}}}",
 library.tracks.len(),library.tracks.len()-failures,failures,bytes,notes,events,workspaces,profiles,sustain,library.tracks.len()-failures,library.tracks.len()-failures,originals,originals_playable,original_bytes,original_notes,covers,missing_covers,canonical==raw,canonical.len(),hex(&project_file::sha256(&canonical)),versions,original_errors);
 if failures>0 { return Err("some records could not decode".into()); }
 Ok(())
}
fn main() {
 let root=std::env::args_os().nth(1).expect("private audit root");
 if let Err(error)=run(Path::new(&root)) { eprintln!("{error}"); std::process::exit(1); }
}

