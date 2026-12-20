#![allow(dead_code)]
#[path = "/workspace/scratch/18ee926994bb/Pianino-Autoplay/rust/crates/neon/src/bundle.rs"] mod bundle;
#[path = "/workspace/scratch/18ee926994bb/Pianino-Autoplay/rust/crates/neon/src/library.rs"] mod library;
#[path = "/workspace/scratch/18ee926994bb/Pianino-Autoplay/rust/crates/neon/src/notes.rs"] mod notes;
#[path = "/workspace/scratch/18ee926994bb/Pianino-Autoplay/rust/crates/neon/src/catalog_project.rs"] mod catalog_project;
#[path = "/workspace/scratch/18ee926994bb/Pianino-Autoplay/rust/crates/neon/src/shortcuts.rs"] mod shortcuts;
#[path = "/workspace/scratch/18ee926994bb/Pianino-Autoplay/rust/crates/neon/src/shortcut_bindings.rs"] mod shortcut_bindings;
#[path = "/workspace/scratch/18ee926994bb/Pianino-Autoplay/rust/crates/neon/src/text_commands.rs"] mod text_commands;
use pianino_midi::project_file::sha256;
use std::{collections::{BTreeMap,BTreeSet},fs,path::Path,sync::atomic::AtomicBool};
fn hex(bytes: &[u8]) -> String {bytes.iter().map(|b|format!("{b:02x}")).collect()}
fn run(root:&Path,source:&Path)->Result<(),String>{
 let raw=fs::read(source).map_err(|e|e.to_string())?;
 let initial=sha256(&raw);
 let files=bundle::zip::read(&raw)?;
 let doc=bundle::manifest::parse(&files["library.json"])?;
 let expected:BTreeMap<_,_>=doc.tracks.iter().map(|track|(track.digest,track)).collect();
 let target=root.join("ordinary-library");
 if target.exists(){return Err("private new library already exists".into());}
 let mut lib=library::Library::open(target.clone())?;
 let stop=AtomicBool::new(false);
 let plan=bundle::import(&lib,source.to_owned(),&stop)?;
 let preview=plan.summary.clone();
 if preview.count!=doc.tracks.len()||preview.added!=expected.len()||preview.existing!=0||preview.conflicts!=0||target.exists(){
  return Err("ordinary preview differs or wrote a library".into());
 }
 let applied=plan.apply(&mut lib)?;
 if applied.incomplete()||lib.songs().len()!=expected.len(){return Err("ordinary import incomplete".into());}
 drop(lib);
 let mut lib=library::Library::open(target.clone())?;
 let actual:BTreeSet<_>=lib.songs().iter().map(|song|song.digest).collect();
 if actual!=expected.keys().copied().collect(){return Err("reopened library identities differ".into());}
 for song in lib.songs(){
  if sha256(&fs::read(&song.path).map_err(|e|e.to_string())?)!=song.digest{return Err("stored song bytes differ".into());}
 }
 let output=root.join("ordinary-export.pianino.zip");
 let plan=bundle::export(&lib,None,output.clone(),&stop)?;
 let exported=plan.apply(&mut lib)?;
 let after=bundle::zip::read(&fs::read(&output).map_err(|e|e.to_string())?)?;
 let index=bundle::manifest::parse(&after["library.json"])?;
 if index.tracks.len()!=doc.tracks.len(){return Err("exported song count differs".into());}
 let mut scores=0;let mut originals=0;let mut covers=0;let mut exact_metadata=0;
 let mut score_bytes=0;let mut original_bytes=0;let mut cover_bytes=0;
 for track in &index.tracks{
  let before=expected.get(&track.digest).ok_or("unexpected exported song")?;
  let a=&files[&format!("songs/{}.{}",before.id,before.ext)];
  let b=&after[&format!("songs/{}.{}",track.id,track.ext)];
  if a!=b{return Err("exported score source changed".into());}
  scores+=1;score_bytes+=b.len();
  if let Some(hash)=before.original{
   let key=format!("originals/{}.mid",hex(&hash));
   if files[&key]!=after[&key]||track.original!=Some(hash){return Err("exported original changed".into());}
   originals+=1;original_bytes+=after[&key].len();
  }
  if let Some(hash)=before.cover{
   let a=&files[&format!("covers/{}.image",before.id)];
   let b=&after[&format!("covers/{}.image",track.id)];
   if a!=b||track.cover!=Some(hash){return Err("exported cover changed".into());}
   covers+=1;cover_bytes+=b.len();
  }
  let mut aligned=track.clone();aligned.id=before.id.clone();
  let a=bundle::manifest::encode(&bundle::manifest::Manifest{tracks:vec![(*before).clone()],groups:vec![]})?;
  let b=bundle::manifest::encode(&bundle::manifest::Manifest{tracks:vec![aligned],groups:vec![]})?;
  if a==b{exact_metadata+=1;}
 }
 if sha256(&fs::read(source).map_err(|e|e.to_string())?)!=initial{return Err("input archive changed".into());}
 println!("{{\"preview_count\":{},\"preview_added\":{},\"preview_existing\":{},\"preview_conflicts\":{},\"applied_incomplete\":{},\"reopened_tracks\":{},\"exported_tracks\":{},\"score_sources_exact\":{},\"original_sources_exact\":{},\"cover_sources_exact\":{},\"score_bytes\":{},\"original_bytes\":{},\"cover_bytes\":{},\"metadata_exact_after_id_alignment\":{},\"source_archive_unchanged\":true,\"playback_started\":false}}",preview.count,preview.added,preview.existing,preview.conflicts,applied.incomplete(),lib.songs().len(),exported.count,scores,originals,covers,score_bytes,original_bytes,cover_bytes,exact_metadata);
 Ok(())
}
fn main(){let args:Vec<_>=std::env::args_os().collect();if args.len()!=3{std::process::exit(2);}
 if let Err(error)=run(Path::new(&args[1]),Path::new(&args[2])){eprintln!("{error}");std::process::exit(1);}
}

