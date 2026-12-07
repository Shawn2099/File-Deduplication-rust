//! Fonts for the PDF: Windows system fonts first, then bundled Noto fonts (SIL OFL, see
//! `crates/reporting/fonts`) as fallback. A system font is used only when its `fsType` allows
//! embedding with subsetting.

use krilla::text::Font;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Script slots, in fallback order. Slot 0 is the primary (Latin, Greek, Cyrillic, Arabic,
/// Hebrew, digits and punctuation).
const SYSTEM_SLOTS: usize = 5;

/// Bundled fonts (Regular only). They fill the slots after the system ones, so they are used
/// only for characters no system font has, and as slot 0 when Segoe UI is missing.
const BUNDLED: [&[u8]; 12] = [
    include_bytes!("../../fonts/NotoSans-Regular.ttf"),
    include_bytes!("../../fonts/NotoSansArabic-Regular.ttf"),
    include_bytes!("../../fonts/NotoSansHebrew-Regular.ttf"),
    include_bytes!("../../fonts/NotoSansDevanagari-Regular.ttf"),
    include_bytes!("../../fonts/NotoSansBengali-Regular.ttf"),
    include_bytes!("../../fonts/NotoSansGujarati-Regular.ttf"),
    include_bytes!("../../fonts/NotoSansGurmukhi-Regular.ttf"),
    include_bytes!("../../fonts/NotoSansOriya-Regular.ttf"),
    include_bytes!("../../fonts/NotoSansTamil-Regular.ttf"),
    include_bytes!("../../fonts/NotoSansTelugu-Regular.ttf"),
    include_bytes!("../../fonts/NotoSansKannada-Regular.ttf"),
    include_bytes!("../../fonts/NotoSansMalayalam-Regular.ttf"),
];

pub const SLOT_COUNT: usize = SYSTEM_SLOTS + BUNDLED.len();

fn bundled(i: usize) -> Option<FontFile> {
    let data = BUNDLED[i].to_vec();
    ttf_parser::Face::parse(&data, 0).ok()?;
    Some(FontFile {
        data: Arc::new(data),
        index: 0,
    })
}

struct SlotDef {
    regular: (&'static str, u32),
    bold: (&'static str, u32),
}

const SLOTS: [SlotDef; SYSTEM_SLOTS] = [
    SlotDef {
        regular: ("segoeui.ttf", 0),
        bold: ("seguisb.ttf", 0),
    },
    SlotDef {
        regular: ("Nirmala.ttc", 0),
        bold: ("Nirmala.ttc", 1),
    },
    SlotDef {
        regular: ("msyh.ttc", 0),
        bold: ("msyhbd.ttc", 0),
    },
    SlotDef {
        regular: ("YuGothR.ttc", 0),
        bold: ("YuGothB.ttc", 0),
    },
    SlotDef {
        regular: ("malgun.ttf", 0),
        bold: ("malgunbd.ttf", 0),
    },
];

/// Embedding is allowed unless the font is restricted-licence (bit 1), forbids subsetting
/// (bit 8) or allows bitmaps only (bit 9). Everything else (installable, preview and print,
/// editable) may be embedded in a read-only document.
pub fn fs_type_allows_subsetting(fs_type: u16) -> bool {
    fs_type & 0x0002 == 0 && fs_type & 0x0100 == 0 && fs_type & 0x0200 == 0
}

/// `fsType` of the font's OS/2 table; 0 (installable) when there is no table.
fn fs_type_of(face: &ttf_parser::Face) -> u16 {
    face.raw_face()
        .table(ttf_parser::Tag::from_bytes(b"OS/2"))
        .filter(|t| t.len() >= 10)
        .map(|t| u16::from_be_bytes([t[8], t[9]]))
        .unwrap_or(0)
}

#[derive(Clone)]
pub struct FontFile {
    pub data: Arc<Vec<u8>>,
    pub index: u32,
}

/// The font files read from disk (owned bytes). Build a [`FontSet`] over them.
pub struct FontFiles {
    regular: Vec<Option<FontFile>>,
    bold: Vec<Option<FontFile>>,
}

fn read_font(dir: &Path, file: &str, index: u32) -> Option<FontFile> {
    let data = std::fs::read(dir.join(file)).ok()?;
    let face = ttf_parser::Face::parse(&data, index).ok()?;
    if !fs_type_allows_subsetting(fs_type_of(&face)) {
        return None;
    }
    Some(FontFile {
        data: Arc::new(data),
        index,
    })
}

/// `%SystemRoot%\Fonts`, falling back to `C:\Windows\Fonts`.
pub fn system_fonts_dir() -> PathBuf {
    std::env::var_os("SystemRoot")
        .or_else(|| std::env::var_os("windir"))
        .map(|r| PathBuf::from(r).join("Fonts"))
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows\Fonts"))
}

impl FontFiles {
    pub fn load_system() -> Result<FontFiles, String> {
        Self::load_from(&system_fonts_dir())
    }

    pub fn load_from(dir: &Path) -> Result<FontFiles, String> {
        let mut regular: Vec<_> = SLOTS
            .iter()
            .map(|s| read_font(dir, s.regular.0, s.regular.1))
            .collect();
        let mut bold: Vec<_> = SLOTS
            .iter()
            .map(|s| read_font(dir, s.bold.0, s.bold.1))
            .collect();
        // Bundled fallbacks (Regular only; bold text uses them in regular weight).
        regular.extend((0..BUNDLED.len()).map(bundled));
        bold.extend((0..BUNDLED.len()).map(|_| None));
        if regular[0].is_none() {
            // No Segoe UI: Noto Sans is the primary font.
            regular[0] = regular[SYSTEM_SLOTS].clone();
        }
        if regular[0].is_none() {
            return Err("The report fonts were not found.".into());
        }
        Ok(FontFiles { regular, bold })
    }
}

pub struct LoadedFont<'a> {
    pub krilla: Font,
    pub shaper: rustybuzz::Face<'a>,
    pub ttf: ttf_parser::Face<'a>,
    pub upem: f32,
}

impl LoadedFont<'_> {
    pub fn has(&self, c: char) -> bool {
        self.ttf.glyph_index(c).is_some()
    }
}

pub struct FontSet<'a> {
    regular: Vec<Option<LoadedFont<'a>>>,
    bold: Vec<Option<LoadedFont<'a>>>,
}

fn load<'a>(f: &'a Option<FontFile>) -> Option<LoadedFont<'a>> {
    let f = f.as_ref()?;
    let krilla = Font::new(f.data.clone().into(), f.index)?;
    let shaper = rustybuzz::Face::from_slice(&f.data, f.index)?;
    let ttf = ttf_parser::Face::parse(&f.data, f.index).ok()?;
    let upem = f32::from(ttf.units_per_em());
    Some(LoadedFont {
        krilla,
        shaper,
        ttf,
        upem,
    })
}

impl<'a> FontSet<'a> {
    pub fn new(files: &'a FontFiles) -> FontSet<'a> {
        FontSet {
            regular: files.regular.iter().map(load).collect(),
            bold: files.bold.iter().map(load).collect(),
        }
    }

    /// The font of a slot in the wanted weight (regular when there is no bold face).
    pub fn get(&self, slot: usize, bold: bool) -> Option<&LoadedFont<'a>> {
        if bold {
            if let Some(Some(f)) = self.bold.get(slot) {
                return Some(f);
            }
        }
        self.regular.get(slot).and_then(|f| f.as_ref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) const SAMPLES: [&str; 12] = [
        "Latin Report 123",
        "\u{0939}\u{093f}\u{0928}\u{094d}\u{0926}\u{0940}",
        "\u{09ac}\u{09be}\u{0982}\u{09b2}\u{09be}",
        "\u{0ba4}\u{0bae}\u{0bbf}\u{0bb4}\u{0bcd}",
        "\u{0c24}\u{0c46}\u{0c32}\u{0c41}\u{0c17}\u{0c41}",
        "\u{0c95}\u{0ca8}\u{0ccd}\u{0ca8}\u{0ca1}",
        "\u{0d2e}\u{0d32}\u{0d2f}\u{0d3e}\u{0d33}\u{0d02}",
        "\u{0a97}\u{0ac1}\u{0a9c}\u{0ab0}\u{0abe}\u{0aa4}\u{0ac0}",
        "\u{0a2a}\u{0a70}\u{0a1c}\u{0a3e}\u{0a2c}\u{0a40}",
        "\u{0b13}\u{0b21}\u{0b3c}\u{0b3f}\u{0b06}",
        "\u{0627}\u{0644}\u{0639}\u{0631}\u{0628}\u{064a}\u{0629}",
        "\u{05e2}\u{05d1}\u{05e8}\u{05d9}\u{05ea}",
    ];

    #[test]
    fn bundled_fonts_cover_the_scripts_without_system_fonts() {
        let dir = tempfile::tempdir().unwrap();
        let files = FontFiles::load_from(dir.path()).unwrap();
        let set = FontSet::new(&files);
        assert!(set.get(0, false).is_some());
        for text in SAMPLES {
            for c in text.chars() {
                let found = (0..SLOT_COUNT).any(|s| set.get(s, false).is_some_and(|f| f.has(c)));
                assert!(found, "no bundled font has {c:?}");
            }
        }
    }

    #[test]
    fn fs_type_gate() {
        assert!(fs_type_allows_subsetting(0x0000)); // installable
        assert!(fs_type_allows_subsetting(0x0008)); // editable (the Windows fonts)
        assert!(fs_type_allows_subsetting(0x0004)); // preview and print
        assert!(!fs_type_allows_subsetting(0x0002)); // restricted licence
        assert!(!fs_type_allows_subsetting(0x0108)); // no subsetting
        assert!(!fs_type_allows_subsetting(0x0208)); // bitmaps only
    }
}
