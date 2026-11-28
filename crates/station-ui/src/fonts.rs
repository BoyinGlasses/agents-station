use anyhow::{Context, Result, bail};
use std::path::Path;
use ttf_parser::Face;

#[derive(Debug, Clone)]
pub struct FontBundle {
    pub ui_regular: Vec<Vec<u8>>,
    pub ui_medium: Vec<Vec<u8>>,
    pub ui_semibold: Vec<Vec<u8>>,
    pub ui_bold: Vec<Vec<u8>>,
    pub ui_extrabold: Vec<Vec<u8>>,
    pub mono_regular: Vec<Vec<u8>>,
    pub mono_semibold: Vec<Vec<u8>>,
    pub thai_regular: Vec<u8>,
    pub thai_medium: Vec<u8>,
    pub thai_semibold: Vec<u8>,
    pub thai_bold: Vec<u8>,
}

const UI_REGULAR_FILES: [&str; 3] = [
    "fonts/BeVietnamPro-400-latin.ttf",
    "fonts/BeVietnamPro-400-latin-ext.ttf",
    "fonts/BeVietnamPro-400-vietnamese.ttf",
];

const UI_MEDIUM_FILES: [&str; 3] = [
    "fonts/BeVietnamPro-500-latin.ttf",
    "fonts/BeVietnamPro-500-latin-ext.ttf",
    "fonts/BeVietnamPro-500-vietnamese.ttf",
];

const UI_SEMIBOLD_FILES: [&str; 3] = [
    "fonts/BeVietnamPro-600-latin.ttf",
    "fonts/BeVietnamPro-600-latin-ext.ttf",
    "fonts/BeVietnamPro-600-vietnamese.ttf",
];

const UI_BOLD_FILES: [&str; 3] = [
    "fonts/BeVietnamPro-700-latin.ttf",
    "fonts/BeVietnamPro-700-latin-ext.ttf",
    "fonts/BeVietnamPro-700-vietnamese.ttf",
];

const UI_EXTRABOLD_FILES: [&str; 3] = [
    "fonts/BeVietnamPro-800-latin.ttf",
    "fonts/BeVietnamPro-800-latin-ext.ttf",
    "fonts/BeVietnamPro-800-vietnamese.ttf",
];

const MONO_REGULAR_FILES: [&str; 3] = [
    "fonts/JetBrainsMono-400-latin.ttf",
    "fonts/JetBrainsMono-400-latin-ext.ttf",
    "fonts/JetBrainsMono-400-vietnamese.ttf",
];

const MONO_SEMIBOLD_FILES: [&str; 3] = [
    "fonts/JetBrainsMono-600-latin.ttf",
    "fonts/JetBrainsMono-600-latin-ext.ttf",
    "fonts/JetBrainsMono-600-vietnamese.ttf",
];

const THAI_REGULAR_FILE: &str = "fonts/PlexThaiLooped-400-thai.ttf";
const THAI_MEDIUM_FILE: &str = "fonts/PlexThaiLooped-500-thai.ttf";
const THAI_SEMIBOLD_FILE: &str = "fonts/PlexThaiLooped-600-thai.ttf";
const THAI_BOLD_FILE: &str = "fonts/PlexThaiLooped-700-thai.ttf";

fn load_single(assets_dir: &Path, rel: &str) -> Result<Vec<u8>> {
    let p = assets_dir.join(rel);
    std::fs::read(&p).with_context(|| format!("missing bundled font {}", p.display()))
}

fn load_chain(assets_dir: &Path, files: &[&str]) -> Result<Vec<Vec<u8>>> {
    files.iter().map(|rel| load_single(assets_dir, rel)).collect()
}

pub fn load_font_bundle(assets_dir: &Path) -> Result<FontBundle> {
    Ok(FontBundle {
        ui_regular: load_chain(assets_dir, &UI_REGULAR_FILES)?,
        ui_medium: load_chain(assets_dir, &UI_MEDIUM_FILES)?,
        ui_semibold: load_chain(assets_dir, &UI_SEMIBOLD_FILES)?,
        ui_bold: load_chain(assets_dir, &UI_BOLD_FILES)?,
        ui_extrabold: load_chain(assets_dir, &UI_EXTRABOLD_FILES)?,
        mono_regular: load_chain(assets_dir, &MONO_REGULAR_FILES)?,
        mono_semibold: load_chain(assets_dir, &MONO_SEMIBOLD_FILES)?,
        thai_regular: load_single(assets_dir, THAI_REGULAR_FILE)?,
        thai_medium: load_single(assets_dir, THAI_MEDIUM_FILE)?,
        thai_semibold: load_single(assets_dir, THAI_SEMIBOLD_FILE)?,
        thai_bold: load_single(assets_dir, THAI_BOLD_FILE)?,
    })
}

fn check_sample_covered(label: &str, faces: &[Face<'_>], sample: &str) -> Result<()> {
    for ch in sample.chars().filter(|c| !c.is_whitespace()) {
        let found = faces
            .iter()
            .any(|f| f.glyph_index(ch).is_some_and(|gid| gid.0 != 0));
        if !found {
            bail!("{label}: missing glyph for '{ch}' (U+{:04X})", ch as u32);
        }
    }
    Ok(())
}

fn parse_faces(bufs: &[Vec<u8>]) -> Result<Vec<Face<'_>>> {
    bufs.iter()
        .enumerate()
        .map(|(i, b)| Face::parse(b, 0).with_context(|| format!("invalid TTF face #{i}")))
        .collect()
}

pub fn verify_required_glyphs(bundle: &FontBundle) -> Result<()> {
    let ui_reg = parse_faces(&bundle.ui_regular)?;
    let ui_med = parse_faces(&bundle.ui_medium)?;
    let ui_semi = parse_faces(&bundle.ui_semibold)?;
    let ui_bold = parse_faces(&bundle.ui_bold)?;
    let ui_xbold = parse_faces(&bundle.ui_extrabold)?;
    let mono = parse_faces(&bundle.mono_regular)?;
    let mono_semi = parse_faces(&bundle.mono_semibold)?;
    let thai = Face::parse(&bundle.thai_regular, 0).context("invalid Thai TTF face")?;
    let thai_med = Face::parse(&bundle.thai_medium, 0).context("invalid Thai 500 TTF face")?;
    let thai_semi = Face::parse(&bundle.thai_semibold, 0).context("invalid Thai 600 TTF face")?;
    let thai_bold = Face::parse(&bundle.thai_bold, 0).context("invalid Thai bold TTF face")?;

    let ascii = "Hello 0123456789";
    let vi = "Tiếng Việt: Ă Ắ Ặ Đ Ơ Ư Ỹ ệ ổ";
    let th = "ภาษาไทย";

    for (lbl, faces) in [
        ("ui_regular", &ui_reg),
        ("ui_medium", &ui_med),
        ("ui_semibold", &ui_semi),
        ("ui_bold", &ui_bold),
        ("ui_extrabold", &ui_xbold),
        ("mono_regular", &mono),
        ("mono_semibold", &mono_semi),
    ] {
        check_sample_covered(&format!("{lbl} ascii"), faces, ascii)?;
        check_sample_covered(&format!("{lbl} vietnamese"), faces, vi)?;
    }
    check_sample_covered("thai_regular thai", &[thai], th)?;
    check_sample_covered("thai_medium thai", &[thai_med], th)?;
    check_sample_covered("thai_semibold thai", &[thai_semi], th)?;
    check_sample_covered("thai_bold thai", &[thai_bold], th)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn bundled_fonts_cover_vietnamese_thai_and_ascii_glyphs() {
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let bundle = load_font_bundle(&assets).expect("load_font_bundle must succeed");
        verify_required_glyphs(&bundle)
            .expect("all Vietnamese, Thai, and ASCII glyphs must exist");
        assert!(assets.join("i18n").exists());
        assert!(assets.join("brands/grab.svg").exists());
        assert!(assets.join("vehicles/cars.json").exists());
        assert!(!bundle.thai_bold.is_empty(), "thai_bold 700 weight must be loaded");
    }

    #[test]
    fn loads_all_five_ui_weights_and_mono_600() {
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let bundle = load_font_bundle(&assets).expect("load_font_bundle must succeed");
        assert_eq!(bundle.ui_regular.len(), 3);
        assert_eq!(bundle.ui_medium.len(), 3);
        assert_eq!(bundle.ui_semibold.len(), 3);
        assert_eq!(bundle.ui_bold.len(), 3);
        assert_eq!(bundle.ui_extrabold.len(), 3);
        assert_eq!(bundle.mono_regular.len(), 3);
        assert_eq!(bundle.mono_semibold.len(), 3);
        assert!(!bundle.thai_medium.is_empty());
        assert!(!bundle.thai_semibold.is_empty());
        let defs = crate::build_egui_font_definitions(&bundle);
        for fam in [
            crate::theme::FONT_MEDIUM,
            crate::theme::FONT_SEMIBOLD,
            crate::theme::FONT_BOLD,
            crate::theme::FONT_EXTRABOLD,
            crate::theme::FONT_MONO_SEMIBOLD,
        ] {
            let key = bevy_egui::egui::FontFamily::Name(fam.into());
            let entries = defs.families.get(&key).expect("font family must be registered");
            assert!(!entries.is_empty(), "font family {fam} must be non-empty");
        }
    }
}
