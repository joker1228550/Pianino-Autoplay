use crate::{catalog_project, catalog_queue::Job, catalog_virtual_fetch};
use pianino_midi::{Project, project_file};
use std::sync::{Arc, atomic::AtomicBool};

pub(crate) const VP_ONE: &str = "https://virtualpiano.net/music-sheet/fixture-vp-one/";
pub(crate) const VP_TWO: &str = "https://virtualpiano.net/music-sheet/fixture-vp-two/";
pub(crate) const OS_URL: &str = "https://onlinesequencer.net/318701";
pub(crate) const HTML_ONE: &[u8] =
    include_bytes!("../catalog_virtual_fetch/fixtures/virtual-piano-fixture-vp-one.html");
pub(crate) const HTML_TWO: &[u8] =
    include_bytes!("../catalog_virtual_fetch/fixtures/virtual-piano-fixture-vp-two.html");

pub(crate) fn job(url: &str) -> Job {
    let mut job = Job::default();
    job.id = "prepared-vp-test".into();
    job.url = url.into();
    job.title = Some("Captured title".into());
    job.collection_id = Some("neon:all".into());
    job.collection_name = Some("All".into());
    job.attempts = 1;
    job.created_utc_ticks = 638_000_000_000_000_000;
    job
}

pub(crate) fn vp(requested: &str, final_url: &str) -> Vec<u8> {
    let cancel = AtomicBool::new(false);
    let material =
        catalog_virtual_fetch::parse(HTML_ONE.into(), requested, final_url, &cancel).unwrap();
    catalog_project::prepare_virtual_piano(&material, &cancel)
        .unwrap()
        .snapshot
}

pub(crate) fn os() -> Vec<u8> {
    let cancel = AtomicBool::new(false);
    let bytes: Arc<[u8]> =
        include_bytes!("../catalog_material/fixtures/online-sequencer-318701-r7.sequence")
            .as_slice()
            .into();
    let sequence = pianino_neon::catalog_sequence::decode(bytes, &cancel).unwrap();
    catalog_project::prepare(&sequence, OS_URL, &cancel)
        .unwrap()
        .snapshot
}

pub(crate) fn replace(snapshot: &[u8], from: &str, to: &str) -> Vec<u8> {
    let (loaded, _, _) = project_file::decode_layers(snapshot).unwrap();
    let text = std::str::from_utf8(loaded.project.bytes()).unwrap();
    assert!(text.contains(from), "missing mutation target: {from}");
    let changed = text.replacen(from, to, 1);
    let project = Project::open(changed.as_bytes()).unwrap();
    project_file::encode_layers(&project, [None, None], 0, &loaded.name).unwrap()
}
