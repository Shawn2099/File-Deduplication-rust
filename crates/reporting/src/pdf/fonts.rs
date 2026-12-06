//! Fonts for the PDF: Windows system fonts only (nothing is shipped). A font is used only when
//! its `fsType` allows embedding with subsetting.

use krilla::text::Font;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Script slots, in fallback order. Slot 0 is the primary (Latin, Greek, Cyrillic, Arabic,
/// Hebrew, digits and punctuation).
pub const SLOT_COUNT: usize = 5;

struct SlotDef {
    regular: (&'static str, u32),
    bold: (&'static str, u32),
}

const SLOTS: [SlotDef; SLOT_COUNT] = [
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
        let regular: Vec<_> = SLOTS
            .iter()
            .map(|s| read_font(dir, s.regular.0, s.regular.1))
            .collect();
        let bold: Vec<_> = SLOTS
            .iter()
            .map(|s| read_font(dir, s.bold.0, s.bold.1))
            .collect();
        if regular[0].is_none() {
            return Err("The report fonts (Segoe UI) were not found on this PC.".into());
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
