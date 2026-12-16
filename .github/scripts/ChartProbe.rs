//! Compiled only by the offline compatibility workflow, never packaged.
#[path = "../src/keys.rs"]
mod keys;
#[path = "../src/keys/score.rs"]
mod virtual_score;

use pianino_assist::Level;
use pianino_assist::fixed::{Skill, conservative, identity, with_skill};
use pianino_midi::Project;
use std::path::PathBuf;

fn main() {
    let skills = ["precise", "chord", "wide", "bounded", "stable", "rolled", "noisy"].map(|name| {
        let data = std::fs::read(format!("{name}.json")).unwrap();
        Skill::decode(&data).unwrap()
    });
    for path in std::env::args_os().skip(1).map(PathBuf::from) {
        let name = path.file_name().unwrap().to_str().unwrap();
        let data = std::fs::read(&path).unwrap();
        let project = Project::open(&data).unwrap();
        let clock = virtual_score::sheet_clock(&project);
        let voices = virtual_score::voices(project.song(), clock.as_deref()).unwrap();
        for speed in [100, 85, 70, 50] {
            for level in Level::ALL.map(|v| v as i32) {
                for (i, skill) in skills.iter().enumerate() {
                    let mut notes = voices.clone();
                    with_skill(&mut notes, level, speed, skill).unwrap();
                    let played = notes.iter().filter(|n| n.owner == 0).count();
                    let piano = notes.len() - played;
                    let owners: String = notes.iter()
                        .map(|n| if n.owner == 0 { 'U' } else { 'P' }).collect();
                    let result = identity(&notes, level, skill.offset_ms());
                    let key = if played == 0 || piano == 0 {
                        assert!(result.is_err());
                        "EXCLUDED".to_string()
                    } else {
                        result.unwrap().hash
                    };
                    println!("SKILL {name} {speed} {level} {i} {key} {played} {piano} {owners}");
                }
                let mut notes = voices.clone();
                conservative(&mut notes, level, speed).unwrap();
                let played = notes.iter().filter(|n| n.owner == 0).count();
                let piano = notes.len() - played;
                let result = identity(&notes, level, 0.0);
                let key = if played == 0 || piano == 0 {
                    assert!(result.is_err());
                    "EXCLUDED".to_string()
                } else {
                    result.unwrap().hash
                };
                println!("LEVEL {name} {speed} {level} {key} {played} {piano}");
            }
        }
        assert_eq!(project.bytes(), data);
    }
}
