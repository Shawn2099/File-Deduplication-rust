//! File-type categories: ONE table shared by the results filter (storage), the report and the
//! Excel export, so a number on screen is the same number in the report.
//!
//! The lists are deliberately short and best-effort. Extensions are lower case, no dot.
//! Numeric extensions such as `.001` are never classified: they are very common split-archive
//! parts and not specific to accounting software. Disk images (`iso`, `img`, `vhd`, `vhdx`)
//! count as "Archives & backups", not Images.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Documents,
    Images,
    Videos,
    Audio,
    Archives,
    Email,
    Accounting,
    Other,
}

/// Display order of the categories (also the order of the filter drop-down).
pub const ALL_CATEGORIES: [Category; 8] = [
    Category::Documents,
    Category::Images,
    Category::Videos,
    Category::Audio,
    Category::Archives,
    Category::Email,
    Category::Accounting,
    Category::Other,
];

const DOCUMENTS: &[&str] = &[
    "pdf", "doc", "docx", "docm", "dot", "dotx", "xls", "xlsx", "xlsm", "xlsb", "xlt", "xltx",
    "csv", "txt", "rtf", "odt", "ods", "odp", "ppt", "pptx", "pptm", "pps", "ppsx",
];
const IMAGES: &[&str] = &[
    "jpg", "jpeg", "png", "gif", "bmp", "tif", "tiff", "webp", "heic", "heif", "svg", "ico", "psd",
    "raw", "dng", "cr2", "nef", "arw",
];
const VIDEOS: &[&str] = &[
    "mp4", "mov", "avi", "mkv", "wmv", "flv", "webm", "m4v", "mpg", "mpeg", "3gp", "mts",
];
const AUDIO: &[&str] = &[
    "mp3", "wav", "aac", "flac", "ogg", "wma", "m4a", "opus", "amr",
];
const ARCHIVES: &[&str] = &[
    "zip", "rar", "7z", "tar", "gz", "tgz", "bz2", "xz", "cab", "bak", "bkf", "iso", "img", "vhd",
    "vhdx",
];
const EMAIL: &[&str] = &["pst", "ost", "msg", "eml", "mbox", "emlx"];
/// Tally: `tbk` (backup), `900` (Tally.ERP 9 data), `tdl` (customisation). QuickBooks: `qbw`
/// (company), `qbb` (backup), `qbm` (portable), `qbx`, `qbo`, `qba`, `tlg` (transaction log), `nd`.
const ACCOUNTING: &[&str] = &[
    "tbk", "900", "tdl", "qbw", "qbb", "qbm", "qbx", "qbo", "qba", "tlg", "nd",
];

impl Category {
    /// Stable key sent to and from the UI.
    pub fn key(self) -> &'static str {
        match self {
            Category::Documents => "documents",
            Category::Images => "images",
            Category::Videos => "videos",
            Category::Audio => "audio",
            Category::Archives => "archives",
            Category::Email => "email",
            Category::Accounting => "accounting",
            Category::Other => "other",
        }
    }

    pub fn from_key(key: &str) -> Option<Category> {
        ALL_CATEGORIES.into_iter().find(|c| c.key() == key)
    }

    pub fn label(self) -> &'static str {
        match self {
            Category::Documents => "Documents",
            Category::Images => "Images",
            Category::Videos => "Videos",
            Category::Audio => "Audio",
            Category::Archives => "Archives & backups",
            Category::Email => "Email",
            Category::Accounting => "Accounting data",
            Category::Other => "Other",
        }
    }

    /// The extensions of this category; empty for `Other` (everything not listed elsewhere).
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Category::Documents => DOCUMENTS,
            Category::Images => IMAGES,
            Category::Videos => VIDEOS,
            Category::Audio => AUDIO,
            Category::Archives => ARCHIVES,
            Category::Email => EMAIL,
            Category::Accounting => ACCOUNTING,
            Category::Other => &[],
        }
    }
}

/// Category of a lower-case extension without the dot (the empty string is `Other`).
pub fn category_of_ext(ext: &str) -> Category {
    ALL_CATEGORIES
        .into_iter()
        .find(|c| c.extensions().contains(&ext))
        .unwrap_or(Category::Other)
}

/// Category of a file name: the text after its last dot, case-folded. A name with no dot, or
/// only a leading one (`.bashrc`), is `Other`.
pub fn category_of_name(file_name: &str) -> Category {
    category_of_ext(&ext_of_name(file_name))
}

/// Lower-case extension of a file name without the dot; empty when there is none.
pub fn ext_of_name(file_name: &str) -> String {
    match file_name.rfind('.') {
        Some(i) if i > 0 && i + 1 < file_name.len() => file_name[i + 1..].to_lowercase(),
        _ => String::new(),
    }
}

/// Every extension that belongs to a named category (used to express "Other" as NOT IN).
pub fn all_known_extensions() -> Vec<&'static str> {
    ALL_CATEGORIES
        .into_iter()
        .flat_map(|c| c.extensions().iter().copied())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_common_extensions() {
        assert_eq!(category_of_name("Invoice.PDF"), Category::Documents);
        assert_eq!(category_of_name("a.XLSX"), Category::Documents);
        assert_eq!(category_of_name("photo.JPeG"), Category::Images);
        assert_eq!(category_of_name("clip.mp4"), Category::Videos);
        assert_eq!(category_of_name("song.mp3"), Category::Audio);
        assert_eq!(category_of_name("backup.bak"), Category::Archives);
        assert_eq!(category_of_name("disk.iso"), Category::Archives);
        assert_eq!(category_of_name("mail.pst"), Category::Email);
        assert_eq!(category_of_name("company.qbw"), Category::Accounting);
        assert_eq!(category_of_name("data.TBK"), Category::Accounting);
        assert_eq!(category_of_name("00001.900"), Category::Accounting);
        assert_eq!(category_of_name("x.7z.001"), Category::Other);
        assert_eq!(category_of_name("notes"), Category::Other);
        assert_eq!(category_of_name(".bashrc"), Category::Other);
        assert_eq!(category_of_name("trailing."), Category::Other);
        assert_eq!(
            category_of_name("\u{0d15}\u{0d23}\u{0d15}\u{0d4d}\u{0d15}\u{0d4d}.pdf"),
            Category::Documents
        );
    }

    #[test]
    fn lists_are_lower_case_and_do_not_overlap() {
        let mut seen = std::collections::HashSet::new();
        for c in ALL_CATEGORIES {
            for e in c.extensions() {
                assert_eq!(*e, e.to_lowercase());
                assert!(!e.starts_with('.'));
                assert!(seen.insert(*e), "{e} is listed twice");
            }
            assert_eq!(Category::from_key(c.key()), Some(c));
        }
        assert_eq!(all_known_extensions().len(), seen.len());
    }
}
