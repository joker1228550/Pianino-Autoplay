fn main() {
    let mut resume = 0;
    let mut sizes = 0;
    let mut music = 0;
    let mut history = 0;
    let mut playlist = 0;
    let mut cards = 0;
    let mut sets = 0;
    let mut audit = 0;
    let mut transfer = 0;
    for w in [
        850, 880, 931, 932, 982, 983, 1000, 1080, 1280, 1600, 1920, 2560,
    ] {
        for h in [500, 520, 548, 600, 679, 680, 681, 720, 900, 1080, 1440] {
            for dpi in [96, 120, 144, 168, 192, 240] {
                let l = Layout::new(w, h, dpi);
                sizes += 1;
                resume += resume::check(&l);
                music += music::check(&l);
                history += versions::check(&l);
                playlist += playlist::check(&l);
                cards += music::check_card(&l);
                sets += sets::check(&l);
                audit += audit::check(&l);
                transfer += transfer::check(&l);
            }
        }
    }
    println!(
        "layouts={sizes} library={music} versions={history} queue={playlist} cards={cards} sets={sets} transfer={transfer} audit={audit} resume={resume}"
    );
}
