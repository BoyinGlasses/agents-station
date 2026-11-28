use crate::canvas::RgbaSurface;
use anyhow::{Context, Result, bail};
use resvg::usvg::{Options, Tree};
use std::collections::HashMap;
use std::path::PathBuf;
use tiny_skia::{Pixmap, Transform};

pub const BRAND_SVG_FILES: &[&str] = &[
    "7-eleven.svg",
    "circle-k.svg",
    "grab.svg",
    "gs25.svg",
    "ministop.svg",
    "xanh-sm.svg",
];

pub const BRAND_PNG_FILES: &[&str] = &["bach-hoa-xanh.png", "winmart.png"];

pub struct BrandRegistry {
    assets_dir: PathBuf,
    cache: HashMap<(String, u32, u32), RgbaSurface>,
}

impl BrandRegistry {
    pub fn new(assets_dir: PathBuf) -> Self {
        Self {
            assets_dir,
            cache: HashMap::new(),
        }
    }

    /// Drops all cached brand RGBA surfaces to free CPU RAM after GPU upload.
    pub fn clear(&mut self) {
        self.cache.clear();
    }

    pub fn cached_count(&self) -> usize {
        self.cache.len()
    }

    /// Rasterizes a brand SVG (via `resvg`) or decodes a brand PNG into an RGBA surface
    /// fitting within `(max_w, max_h)` while preserving aspect ratio.
    pub fn load_brand_rgba(
        &mut self,
        file: &str,
        max_w: u32,
        max_h: u32,
    ) -> Result<RgbaSurface> {
        let key = (file.to_owned(), max_w, max_h);
        if let Some(hit) = self.cache.get(&key) {
            return Ok(hit.clone());
        }
        let path = self.assets_dir.join("brands").join(file);
        let surf = if file.ends_with(".svg") {
            rasterize_svg(&path, max_w, max_h)?
        } else {
            decode_image_rgba(&path)?
        };
        if self.cache.len() < 32 {
            self.cache.insert(key, surf.clone());
        }
        Ok(surf)
    }

    pub fn load_thumb_rgba(&self, layout: &str) -> Result<RgbaSurface> {
        let fname = match layout {
            "cozy" => "layout-cozy.jpg",
            "pro" => "layout-pro.jpg",
            "hq" => "layout-hq.jpg",
            other => bail!("unknown layout thumb: {other}"),
        };
        decode_image_rgba(&self.assets_dir.join("thumbs").join(fname))
    }

    pub fn load_app_icon(&self) -> Result<RgbaSurface> {
        decode_image_rgba(&self.assets_dir.join("icon-512.png"))
    }

    pub fn load_vehicle_catalog(&self) -> Result<serde_json::Value> {
        let path = self.assets_dir.join("vehicles").join("cars.json");
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("read {}", path.display()))?;
        serde_json::from_str(&text).with_context(|| format!("parse {}", path.display()))
    }

    /// Rasterizes a ride-hailing decal SVG (`"grab"` -> `grab.svg`, `"xanh-sm"` -> `xanh-sm.svg`).
    pub fn load_vehicle_decal(&mut self, brand: &str, w: u32, h: u32) -> Result<RgbaSurface> {
        let file = match brand.to_ascii_lowercase().as_str() {
            "grab" | "grab-food" | "grabfood" => "grab.svg",
            "xanh" | "xanh-sm" | "xanhsm" | "xsm" => "xanh-sm.svg",
            other => bail!("unknown vehicle decal brand: {other}"),
        };
        self.load_brand_rgba(file, w, h)
    }

    /// Packs a single 512×256 decal atlas (`xanh-sm` doors `[0,0,256,128]`, `xanh-sm` jacket `[256,0,256,128]`,
    /// `grab` jacket `[0,128,256,128]`, `grab` top-box `[256,128,256,128]`) matching `street-life.js:204-225`.
    pub fn load_vehicle_decal_sheet(&mut self) -> RgbaSurface {
        use crate::canvas::{Canvas2d, hex};
        let mut c = Canvas2d::new(512, 256);
        let slots: [(&str, f32, f32, &str, u32, u32); 4] = [
            ("#22B8BE", 0.0, 0.0, "xanh-sm", 216, 92),
            ("#1FA9AF", 256.0, 0.0, "xanh-sm", 220, 96),
            ("#00B14F", 0.0, 128.0, "grab", 230, 106),
            ("#00B14F", 256.0, 128.0, "grab", 206, 92),
        ];
        for (bg, sx, sy, brand, mw, mh) in slots {
            c.fill_rect(sx, sy, 256.0, 128.0, hex(bg));
            if let Ok(mut surf) = self.load_vehicle_decal(brand, mw, mh) {
                for px in surf.rgba.chunks_exact_mut(4) {
                    if px[3] > 20 {
                        px[0] = 255;
                        px[1] = 255;
                        px[2] = 255;
                    }
                }
                let dx = sx as i32 + (256 - surf.width as i32) / 2;
                let dy = sy as i32 + (128 - surf.height as i32) / 2;
                c.blit_rgba(&surf, dx, dy, surf.width, surf.height);
            }
        }
        c.into_surface()
    }
}

fn rasterize_svg(path: &std::path::Path, max_w: u32, max_h: u32) -> Result<RgbaSurface> {
    let data = std::fs::read(path).with_context(|| format!("read svg {}", path.display()))?;
    let opt = Options::default();
    let tree = Tree::from_data(&data, &opt)
        .with_context(|| format!("parse svg {}", path.display()))?;
    let size = tree.size();
    let sw = size.width().max(1.0);
    let sh = size.height().max(1.0);
    let scale = (max_w.max(1) as f32 / sw).min(max_h.max(1) as f32 / sh);
    let pw = ((sw * scale).round() as u32).max(1);
    let ph = ((sh * scale).round() as u32).max(1);

    let mut pixmap = Pixmap::new(pw, ph).context("alloc svg pixmap")?;
    let ts = Transform::from_scale(pw as f32 / sw, ph as f32 / sh);
    resvg::render(&tree, ts, &mut pixmap.as_mut());

    // Un-premultiply straight RGBA
    let raw = pixmap.take();
    let mut rgba = Vec::with_capacity(raw.len());
    for px in raw.chunks_exact(4) {
        let a = px[3];
        if a == 0 {
            rgba.extend_from_slice(&[0, 0, 0, 0]);
        } else if a == 255 {
            rgba.extend_from_slice(px);
        } else {
            let af = a as f32 / 255.0;
            rgba.push(((px[0] as f32 / af).round()).min(255.0) as u8);
            rgba.push(((px[1] as f32 / af).round()).min(255.0) as u8);
            rgba.push(((px[2] as f32 / af).round()).min(255.0) as u8);
            rgba.push(a);
        }
    }
    Ok(RgbaSurface {
        width: pw,
        height: ph,
        rgba,
    })
}

fn decode_image_rgba(path: &std::path::Path) -> Result<RgbaSurface> {
    let img = image::open(path)
        .with_context(|| format!("decode image {}", path.display()))?
        .to_rgba8();
    let (width, height) = img.dimensions();
    Ok(RgbaSurface {
        width,
        height,
        rgba: img.into_raw(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assets_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets")
    }

    #[test]
    fn loads_all_brand_svgs_pngs_thumbs_icon_and_vehicle_catalog_and_clears() {
        let mut reg = BrandRegistry::new(assets_dir());

        for svg in BRAND_SVG_FILES {
            let surf = reg.load_brand_rgba(svg, 256, 128).unwrap();
            assert!(surf.width > 0 && surf.width <= 256, "{svg} width={}", surf.width);
            assert!(surf.height > 0 && surf.height <= 128, "{svg} height={}", surf.height);
            assert!(surf.non_background_ratio([0, 0, 0, 0]) > 0.05, "{svg} empty");
        }
        for png in BRAND_PNG_FILES {
            let surf = reg.load_brand_rgba(png, 256, 128).unwrap();
            assert!(surf.width > 0 && surf.height > 0, "{png} empty");
        }
        assert!(reg.cached_count() >= 8);
        reg.clear();
        assert_eq!(reg.cached_count(), 0);

        for lay in ["cozy", "pro", "hq"] {
            let thumb = reg.load_thumb_rgba(lay).unwrap();
            assert!(thumb.width >= 64 && thumb.height >= 64, "thumb {lay}");
        }
        let icon = reg.load_app_icon().unwrap();
        assert_eq!(icon.width, 512);
        assert_eq!(icon.height, 512);

        let cars = reg.load_vehicle_catalog().unwrap();
        assert!(cars.is_object() || cars.is_array());

        let grab = reg.load_vehicle_decal("grab", 128, 64).unwrap();
        let xsm = reg.load_vehicle_decal("xanh-sm", 128, 64).unwrap();
        assert!(grab.width > 0 && xsm.width > 0);
        let sheet = reg.load_vehicle_decal_sheet();
        assert_eq!((sheet.width, sheet.height), (512, 256));
    }

    #[test]
    fn loads_ministop_svg_and_brand_pack() {
        use crate::text::FontEngine;
        use crate::vn_shop_brands::{VnShopBrand, crop_surface, draw_brand_pack, draw_painted_chain_front};
        use chrono::NaiveDate;

        let dir = assets_dir();
        let mut reg = BrandRegistry::new(dir.clone());
        let svg = reg
            .load_brand_rgba("ministop.svg", 256, 128)
            .expect("ministop.svg must rasterize");
        assert!(svg.width > 0 && svg.height > 0);
        assert!(svg.non_background_ratio([0, 0, 0, 0]) > 0.05);

        let brand = VnShopBrand::from_chain_id("ministop")
            .expect("VnShopBrand must recognize 'ministop'");
        assert!(brand.is_24h());

        let mut fonts = FontEngine::from_assets_dir(&dir);
        let date = NaiveDate::from_ymd_opt(2026, 11, 28).unwrap();
        let pack = draw_brand_pack(brand, Some(&mut reg), &mut fonts, date);
        assert_eq!((pack.cell.width, pack.cell.height), (1024, 512));
        assert_eq!((pack.fascia.width, pack.fascia.height), (1024, 140));

        // Painted distant chain front must paint a 2D interior scene instead of raw-blitting the UV decal sheet
        let painted = draw_painted_chain_front(brand, Some(&mut reg), &mut fonts, date, false);
        let raw_lower = crop_surface(&pack.cell, 0, 140, 1024, 372);
        let painted_lower = crop_surface(&painted, 0, 140, 1024, 372);
        let matching_px = raw_lower
            .rgba
            .chunks_exact(4)
            .zip(painted_lower.rgba.chunks_exact(4))
            .filter(|(a, b)| a[0] == b[0] && a[1] == b[1] && a[2] == b[2])
            .count();
        let total_px = (1024 * 372) as usize;
        assert!(
            (matching_px as f32 / total_px as f32) < 0.65,
            "draw_painted_chain_front must paint a 2D interior scene instead of raw-blitting the UV decal sheet"
        );
    }
}
