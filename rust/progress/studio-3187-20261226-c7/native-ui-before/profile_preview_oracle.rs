use pianino_preview::practice::Session;
fn main() {
    let root=std::path::PathBuf::from(std::env::args().nth(1).expect("original artifact personal-assist directory"));
    let project=pianino_midi::Project::new(&std::fs::read(root.join("original.mid")).unwrap()).unwrap();
    let skill=pianino_assist::fixed::Skill::decode(&std::fs::read(root.join("skill-initial.json")).unwrap()).unwrap();
    let mut layout=[None;128];
    let mut pitch=36usize;
    for (position,key) in b"1234567890QWERTYUIOPASDFGHJKLZXCVBNM".iter().enumerate() {
        layout[pitch]=Some((i32::from(*key),0,position as i32)); pitch+=1;
        if pitch<=96 && matches!(pitch%12,1|3|6|8|10) { layout[pitch]=Some((i32::from(*key),1,position as i32));pitch+=1; }
    }
    for (name,level,speed) in [("cancel-adaptive-base","medium",85),("adaptive-expert","expert",85)] {
        let base=Session::new(project.song(),level,speed).unwrap();
        let measured=Session::with_skill(project.song(),level,speed,&skill,&layout).unwrap();
        println!("{}: base={}, measured={}, total={}",name,base.assigned().iter().filter(|&&x|x).count(),measured.assigned().iter().filter(|&&x|x).count(),project.song().notes.len());
    }
    let voices:Vec<_>=project.song().notes.iter().enumerate().map(|(i,n)| {
        let (key,modifier,key_position)=layout[n.pitch as usize].unwrap();
        pianino_assist::fixed::Assignment{id:i as i64,pitch:i32::from(n.pitch),key,modifier,key_position,
            start_ms:n.start_us as f64/1000.,duration_ms:(n.end_us-n.start_us) as f64/1000.,owner:1,auto_supported:true}
    }).collect();
    for (name,selected) in [("fixed-base",pianino_assist::fixed::Skill::default()),("fixed-selected",skill)] {
        let mut assigned=voices.clone();
        pianino_assist::fixed::with_skill(&mut assigned,4,85,&selected).unwrap();
        println!("{}: human={}, backing={}",name,assigned.iter().filter(|n|n.owner==0).count(),assigned.iter().filter(|n|n.owner==1).count());
    }

}
