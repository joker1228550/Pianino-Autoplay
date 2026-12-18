//! Exact source directory from the pinned SheetSources3170.cs reference.
//! Access notes are the recorded 2026-11-29 review, not a live availability
//! claim or a license for individual compositions.

pub const REVIEWED_ON: &str = "2026-11-29";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum SourceId {
    #[default]
    OnlineSequencer,
    BitMidi,
    VgMusic,
    Mutopia,
    KunstDerFuge,
    ClassicalArchives,
    VirtualPiano,
    TowerUniteForum,
}

impl SourceId {
    pub const ALL: [Self; 8] = [
        Self::OnlineSequencer,
        Self::BitMidi,
        Self::VgMusic,
        Self::Mutopia,
        Self::KunstDerFuge,
        Self::ClassicalArchives,
        Self::VirtualPiano,
        Self::TowerUniteForum,
    ];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub fn from_index(index: usize) -> Option<Self> {
        Self::ALL.get(index).copied()
    }

    pub fn source(self) -> &'static Source {
        &SOURCES[self.index()]
    }

    pub fn as_str(self) -> &'static str {
        self.source().key
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|source| source.as_str() == id)
    }

    pub const fn supports_search(self) -> bool {
        matches!(self, Self::OnlineSequencer | Self::VirtualPiano)
    }

    pub(crate) fn host(self) -> &'static str {
        match self {
            Self::OnlineSequencer => "onlinesequencer.net",
            Self::BitMidi => "bitmidi.com",
            Self::VgMusic => "www.vgmusic.com",
            Self::Mutopia => "www.mutopiaproject.org",
            Self::KunstDerFuge => "www.kunstderfuge.com",
            Self::ClassicalArchives => "www.classicalarchives.com",
            Self::VirtualPiano => "virtualpiano.net",
            Self::TowerUniteForum => "forums.pixeltailgames.com",
        }
    }

    /// Canonical HTTPS page on this exact source. This validates an address,
    /// not remote content; callers still enforce transfer size, DNS and TLS.
    pub fn page_url(self, raw: &str) -> Result<String, &'static str> {
        let path = super::query::source_path(self, raw)?;
        let path = match self {
            Self::OnlineSequencer => {
                let digits = path.trim_matches('/');
                if path.contains('?')
                    || digits.is_empty()
                    || digits.len() > 9
                    || !digits.bytes().all(|b| b.is_ascii_digit())
                    || path != format!("/{digits}") && path != format!("/{digits}/")
                {
                    return Err("Нужна ссылка на композицию Online Sequencer.");
                }
                let id = digits.parse::<u32>().map_err(|_| super::query::BAD_URL)?;
                if id == 0 {
                    return Err(super::query::BAD_URL);
                }
                format!("/{id}")
            }
            Self::VirtualPiano => {
                let slug = path
                    .strip_prefix("/music-sheet/")
                    .map(|s| s.strip_suffix('/').unwrap_or(s))
                    .ok_or("Нужна ссылка на страницу буквенных нот Virtual Piano.")?;
                if slug.is_empty()
                    || slug.len() > 512
                    || !slug
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
                {
                    return Err(super::query::BAD_URL);
                }
                format!("/music-sheet/{slug}/")
            }
            _ => path,
        };
        Ok(format!("https://{}{path}", self.host()))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Format {
    #[default]
    All,
    Midi,
    TextNotes,
    ScorePdf,
}

impl Format {
    pub const ALL: [Self; 4] = [Self::All, Self::Midi, Self::TextNotes, Self::ScorePdf];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub fn from_index(index: usize) -> Option<Self> {
        Self::ALL.get(index).copied()
    }

    pub fn next(self) -> Self {
        Self::ALL[(self.index() + 1) % Self::ALL.len()]
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "Все форматы",
            Self::Midi => "MIDI",
            Self::TextNotes => "Буквенные ноты",
            Self::ScorePdf => "Партитуры PDF",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Source {
    pub id: SourceId,
    pub key: &'static str,
    pub name: &'static str,
    pub address: &'static str,
    pub format_caption: &'static str,
    pub description: &'static str,
    pub access_note: &'static str,
    pub search_terms: &'static str,
    pub evidence: &'static [&'static str],
    formats: u8,
}

impl Source {
    pub const fn supports(self, format: Format) -> bool {
        match format {
            Format::All => true,
            Format::Midi => self.formats & 1 != 0,
            Format::TextNotes => self.formats & 2 != 0,
            Format::ScorePdf => self.formats & 4 != 0,
        }
    }
}

pub const SOURCES: [Source; 8] = [
    Source {
        id: SourceId::OnlineSequencer,
        key: "online-sequencer",
        name: "Online Sequencer",
        address: "https://onlinesequencer.net/sequences",
        formats: 1,
        format_caption: "MIDI · .sequence",
        description: "Композиции сообщества и редактор. Доступен также встроенный «Каталог MIDI».",
        access_note: "На сайте выберите Export MIDI или сохраните файл .sequence.",
        search_terms: "поп игры кино аранжировки секвенсор онлайн",
        evidence: &["https://onlinesequencer.net/"],
    },
    Source {
        id: SourceId::BitMidi,
        key: "bitmidi",
        name: "BitMidi",
        address: "https://bitmidi.com/",
        formats: 1,
        format_caption: "MIDI",
        description: "Архив популярных мелодий с поиском и прослушиванием на сайте.",
        access_note: "Ссылка Download MIDI находится на странице композиции.",
        search_terms: "поп песни популярное архив",
        evidence: &["https://bitmidi.com/about", "https://bitmidi.com/help-mid"],
    },
    Source {
        id: SourceId::VgMusic,
        key: "vgmusic",
        name: "VGMusic",
        address: "https://www.vgmusic.com/",
        formats: 1,
        format_caption: "MIDI · музыка из игр",
        description: "Аранжировки игровых мелодий по платформам. Есть раздел Piano Only.",
        access_note: "Выберите и сохраните файл на сайте; условия использования указаны авторами.",
        search_terms: "игры саундтрек пианино фортепиано",
        evidence: &[
            "https://www.vgmusic.com/music/",
            "https://www.vgmusic.com/faq/faq-gen.shtml",
        ],
    },
    Source {
        id: SourceId::Mutopia,
        key: "mutopia",
        name: "Mutopia Project",
        address: "https://www.mutopiaproject.org/",
        formats: 5,
        format_caption: "MIDI · партитуры PDF",
        description: "Классическая музыка и учебные произведения. Для Pianino выберите MIDI file.",
        access_note: "Лицензия указана у произведения. PDF — для чтения; Pianino его не импортирует.",
        search_terms: "классика обучение ноты печать партитура lilypond",
        evidence: &[
            "https://www.mutopiaproject.org/index.html",
            "https://www.mutopiaproject.org/legal.html",
            "https://www.mutopiaproject.org/cgibin/piece-info.cgi?id=37",
        ],
    },
    Source {
        id: SourceId::KunstDerFuge,
        key: "kunst-der-fuge",
        name: "Kunst der Fuge",
        address: "https://www.kunstderfuge.com/midi.htm",
        formats: 1,
        format_caption: "MIDI · классика",
        description: "Классические произведения, сгруппированные по композиторам.",
        access_note: "До 5 бесплатных файлов в день; подписка расширяет доступ. Для личного использования.",
        search_terms: "классика композиторы бах бетховен шопен",
        evidence: &[
            "https://www.kunstderfuge.com/-/subscription.htm",
            "https://kunstderfuge.com/notes.htm",
        ],
    },
    Source {
        id: SourceId::ClassicalArchives,
        key: "classical-archives",
        name: "Classical Archives",
        address: "https://www.classicalarchives.com/midi.html",
        formats: 1,
        format_caption: "MIDI · классика",
        description: "Классический MIDI-каталог с поиском по композиторам и произведениям.",
        access_note: "Для MIDI нужен вход на сайте. Загрузки — через Download Queue; у MP3 другие условия.",
        search_terms: "классика архив композиторы",
        evidence: &[
            "https://www.classicalarchives.com/midi.html",
            "https://www.classicalarchives.com/help.html",
            "https://www.classicalarchives.com/midi/composer/212.html",
        ],
    },
    Source {
        id: SourceId::VirtualPiano,
        key: "virtual-piano",
        name: "Virtual Piano",
        address: "https://virtualpiano.net/music-sheets/",
        formats: 2,
        format_caption: "Буквенные ноты",
        description: "Записи клавиш для виртуального пианино. Есть встроенный «Каталог нот».",
        access_note: "Вставьте ссылку на страницу нот или скопированный текст в раздел «Импорт».",
        search_terms: "виртуальное пианино текст клавиши песни",
        evidence: &[
            "https://virtualpiano.net/music-sheets/",
            "https://virtualpiano.net/",
        ],
    },
    Source {
        id: SourceId::TowerUniteForum,
        key: "tower-unite-forum",
        name: "Форум Tower Unite",
        address: "https://forums.pixeltailgames.com/t/piano-lessons-sharing-thread/1941",
        formats: 2,
        format_caption: "Буквенные ноты · сообщество",
        description: "Тема сообщества с записями клавиш для пианино Tower Unite.",
        access_note: "Копируйте только ноты в раздел «Импорт». Паузы и повторы могут потребовать правки.",
        search_terms: "игра текст клавиши уроки форум",
        evidence: &["https://forums.pixeltailgames.com/t/piano-lessons-sharing-thread/1941"],
    },
];

/// Every word must match this local directory entry, as in the legacy UI.
pub fn find(query: &str, format: Format) -> Vec<&'static Source> {
    let words: Vec<_> = query.split_whitespace().map(str::to_lowercase).collect();
    SOURCES
        .iter()
        .filter(|source| {
            source.supports(format)
                && words.iter().all(|word| {
                    [
                        source.name,
                        source.format_caption,
                        source.description,
                        source.access_note,
                        source.search_terms,
                    ]
                    .iter()
                    .any(|field| field.to_lowercase().contains(word))
                })
        })
        .collect()
}
