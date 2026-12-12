//! Supply the verified playlist in the order used by M1-sheets/catalog.csv.
use pianino_midi::{Edit, Project, legacy_export::encode, project_file::sha256};
fn hash(bytes: &[u8]) -> String {
    sha256(bytes).iter().map(|v| format!("{v:02x}")).collect()
}
fn main() {
    let mut count = 0;
    println!("id,sha256,notes,events,old_velocity,new_velocity,edited_sha256");
    for (i, line) in include_str!("../M1-sheets/catalog.csv")
        .lines()
        .skip(1)
        .enumerate()
    {
        let mut fields = line.split(',');
        let id = fields.next().unwrap();
        let digest = fields.next().unwrap();
        let path = std::path::PathBuf::from(std::env::args_os().nth(1).unwrap())
            .join(format!("{id}-{digest}.txt"));
        let b = std::fs::read(path).unwrap();
        assert_eq!(hash(&b), digest);
        assert_eq!(i + 1, id.parse::<usize>().unwrap());
        let mut p = Project::open(&b).unwrap();
        assert_eq!(encode(&p).unwrap(), b);
        let old = p.original().notes[0].velocity;
        let new = if old == 127 { 126 } else { old + 1 };
        p.set(&[(
            p.ids()[0],
            Edit {
                velocity: Some(new),
                ..Default::default()
            },
        )])
        .unwrap();
        let before = p.sheet().unwrap();
        let n = before.notes.len();
        let m = before.events.len();
        if before.version != "3.2" {
            assert!(encode(&p).is_err());
            println!("{id},{digest},{n},{m},{old},,");
            continue;
        }
        let changed = encode(&p).unwrap();
        let q = Project::open(&changed).unwrap();
        assert_eq!(q.song(), p.song());
        let after = q.sheet().unwrap();
        assert_eq!(before.events, after.events);
        assert_eq!(&before.notes[1..], &after.notes[1..]);
        let mut note = before.notes[0].clone();
        note.velocity = new;
        assert_eq!(note, after.notes[0]);
        println!("{id},{digest},{n},{m},{old},{new},{}", hash(&changed));
        count += 1;
    }
    assert_eq!(count, 98);
}
