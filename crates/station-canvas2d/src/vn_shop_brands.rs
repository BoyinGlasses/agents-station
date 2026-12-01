//! Bespoke Vietnamese commercial shop brand packs, painted storefronts & 13 regional eateries
//! (`shops.js`, `shop-mixue.js`, `shop-highlands.js`, `shop-tgdd.js`, `shop-dmx.js`,
//! `shop-cong.js`, `shop-katinat.js`, `shop-phuclong.js`, `shop-longchau.js`, `shop-paint.js`).

use crate::brands::BrandRegistry;
use crate::canvas::{Canvas2d, RgbaSurface, hex, hex_rgba};
use crate::street_surfaces::draw_qr_block;
use crate::text::{FontEngine, TextAlign};
use chrono::{Datelike, NaiveDate};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VnShopBrand {
    Mixue,
    Highlands,
    Tgdd,
    DienMayXanh,
    CongCaPhe,
    Katinat,
    PhucLong,
    LongChau,
    CircleK,
    Gs25,
    SevenEleven,
    Ministop,
    WinMartPlus,
    BachHoaXanh,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RegionalEateryKind {
    Pho,
    BunCha,
    BanhDaCua,
    HaiSan,
    MiQuang,
    BanhXeo,
    BunBo,
    ComHen,
    BunChaCa,
    BanhCan,
    SuaDau,
    HuTieu,
    LauMam,
    ChoThue,
}

#[derive(Debug, Clone)]
pub struct ShopBrandTextures {
    pub cell: RgbaSurface,
    pub fascia: RgbaSurface,
}

/// Exact `[x, y, w, h]` UV sub-rects inside each 1024×512 shop brand cell.
#[derive(Debug, Clone, Copy)]
pub struct ShopCellRects {
    pub sign: [f32; 4],
    pub poster_a: [f32; 4],
    pub poster_b: [f32; 4],
    pub menu: Option<[f32; 4]>,
    pub panel: [f32; 4],
    pub hours: [f32; 4],
    pub band: Option<[f32; 4]>,
    pub extra: Option<[f32; 4]>,
}

impl VnShopBrand {
    pub fn from_chain_id(chain_id: &str) -> Option<Self> {
        match chain_id {
            "mixue" => Some(Self::Mixue),
            "highlands" => Some(Self::Highlands),
            "tgdd" => Some(Self::Tgdd),
            "dmx" => Some(Self::DienMayXanh),
            "cong" => Some(Self::CongCaPhe),
            "katinat" => Some(Self::Katinat),
            "phuclong" => Some(Self::PhucLong),
            "longchau" => Some(Self::LongChau),
            "circlek" => Some(Self::CircleK),
            "gs25" => Some(Self::Gs25),
            "seven" => Some(Self::SevenEleven),
            "ministop" => Some(Self::Ministop),
            "winmart" => Some(Self::WinMartPlus),
            "bhx" => Some(Self::BachHoaXanh),
            _ => None,
        }
    }

    pub fn chain_id(self) -> &'static str {
        match self {
            Self::Mixue => "mixue",
            Self::Highlands => "highlands",
            Self::Tgdd => "tgdd",
            Self::DienMayXanh => "dmx",
            Self::CongCaPhe => "cong",
            Self::Katinat => "katinat",
            Self::PhucLong => "phuclong",
            Self::LongChau => "longchau",
            Self::CircleK => "circlek",
            Self::Gs25 => "gs25",
            Self::SevenEleven => "seven",
            Self::Ministop => "ministop",
            Self::WinMartPlus => "winmart",
            Self::BachHoaXanh => "bhx",
        }
    }

    pub fn is_24h(self) -> bool {
        matches!(
            self,
            Self::CircleK | Self::Gs25 | Self::SevenEleven | Self::Ministop
        )
    }

    pub fn hours_range(self) -> Option<(f32, f32)> {
        match self {
            Self::CircleK | Self::Gs25 | Self::SevenEleven | Self::Ministop => None,
            Self::WinMartPlus => Some((6.0, 22.0)),
            Self::BachHoaXanh => Some((6.5, 21.5)),
            Self::Mixue => Some((9.0, 22.0)),
            Self::Highlands | Self::CongCaPhe | Self::Katinat => Some((7.0, 23.0)),
            Self::PhucLong => Some((7.0, 22.5)),
            Self::Tgdd | Self::DienMayXanh => Some((8.0, 22.0)),
            Self::LongChau => Some((6.0, 22.0)),
        }
    }
}

impl RegionalEateryKind {
    pub fn from_chain_id(chain_id: &str) -> Option<Self> {
        match chain_id {
            "pho" => Some(Self::Pho),
            "buncha" => Some(Self::BunCha),
            "banhdacua" => Some(Self::BanhDaCua),
            "haisan" => Some(Self::HaiSan),
            "miquang" => Some(Self::MiQuang),
            "banhxeo" => Some(Self::BanhXeo),
            "bunbo" => Some(Self::BunBo),
            "comhen" => Some(Self::ComHen),
            "bunchaca" => Some(Self::BunChaCa),
            "banhcan" => Some(Self::BanhCan),
            "suadau" => Some(Self::SuaDau),
            "hutieu" => Some(Self::HuTieu),
            "laumam" => Some(Self::LauMam),
            "rent" => Some(Self::ChoThue),
            _ => None,
        }
    }
}

pub fn brand_cell_rects(brand: VnShopBrand) -> ShopCellRects {
    match brand {
        VnShopBrand::Mixue => ShopCellRects {
            sign: [0.0, 0.0, 1024.0, 140.0],
            poster_a: [560.0, 320.0, 150.0, 192.0],
            poster_b: [710.0, 320.0, 150.0, 192.0],
            menu: Some([0.0, 140.0, 1024.0, 180.0]),
            panel: [0.0, 320.0, 560.0, 110.0],
            hours: [860.0, 484.0, 164.0, 28.0],
            band: Some([0.0, 430.0, 560.0, 82.0]),
            extra: Some([860.0, 320.0, 164.0, 164.0]),
        },
        VnShopBrand::Highlands | VnShopBrand::Katinat | VnShopBrand::PhucLong => ShopCellRects {
            sign: [0.0, 0.0, 1024.0, 140.0],
            poster_a: [560.0, 320.0, 150.0, 192.0],
            poster_b: [710.0, 320.0, 150.0, 192.0],
            menu: Some([0.0, 140.0, 1024.0, 180.0]),
            panel: [0.0, 320.0, 560.0, 110.0],
            hours: [860.0, 484.0, 164.0, 28.0],
            band: Some([0.0, 430.0, 560.0, 82.0]),
            extra: Some([860.0, 320.0, 164.0, 164.0]),
        },
        VnShopBrand::CongCaPhe => ShopCellRects {
            sign: [0.0, 0.0, 1024.0, 140.0],
            poster_a: [520.0, 320.0, 140.0, 192.0],
            poster_b: [660.0, 320.0, 140.0, 192.0],
            menu: Some([0.0, 140.0, 1024.0, 180.0]),
            panel: [0.0, 320.0, 520.0, 100.0],
            hours: [800.0, 320.0, 112.0, 112.0],
            band: Some([0.0, 420.0, 520.0, 92.0]),
            extra: Some([800.0, 432.0, 224.0, 80.0]),
        },
        VnShopBrand::Tgdd => ShopCellRects {
            sign: [0.0, 0.0, 1024.0, 140.0],
            poster_a: [0.0, 210.0, 200.0, 260.0],
            poster_b: [200.0, 210.0, 200.0, 260.0],
            menu: None,
            panel: [400.0, 210.0, 420.0, 110.0],
            hours: [400.0, 330.0, 200.0, 30.0],
            band: Some([0.0, 140.0, 1024.0, 70.0]),
            extra: Some([400.0, 400.0, 624.0, 70.0]),
        },
        VnShopBrand::DienMayXanh => ShopCellRects {
            sign: [0.0, 0.0, 1024.0, 140.0],
            poster_a: [0.0, 210.0, 200.0, 260.0],
            poster_b: [200.0, 210.0, 200.0, 260.0],
            menu: None,
            panel: [400.0, 210.0, 420.0, 110.0],
            hours: [400.0, 330.0, 200.0, 30.0],
            band: Some([0.0, 140.0, 1024.0, 70.0]),
            extra: Some([820.0, 210.0, 204.0, 180.0]),
        },
        VnShopBrand::LongChau => ShopCellRects {
            sign: [0.0, 0.0, 1024.0, 140.0],
            poster_a: [560.0, 252.0, 150.0, 192.0],
            poster_b: [710.0, 252.0, 150.0, 192.0],
            menu: None,
            panel: [0.0, 252.0, 560.0, 110.0],
            hours: [860.0, 252.0, 164.0, 120.0],
            band: Some([0.0, 140.0, 1024.0, 56.0]),
            extra: Some([0.0, 196.0, 1024.0, 56.0]),
        },
        VnShopBrand::CircleK
        | VnShopBrand::Gs25
        | VnShopBrand::SevenEleven
        | VnShopBrand::Ministop
        | VnShopBrand::WinMartPlus
        | VnShopBrand::BachHoaXanh => ShopCellRects {
            sign: [0.0, 0.0, 1024.0, 140.0],
            poster_a: [0.0, 140.0, 200.0, 290.0],
            poster_b: [200.0, 140.0, 200.0, 290.0],
            menu: Some([400.0, 140.0, 420.0, 200.0]),
            panel: [400.0, 340.0, 420.0, 90.0],
            hours: [820.0, 140.0, 204.0, 204.0],
            band: Some([0.0, 432.0, 1024.0, 80.0]),
            extra: Some([830.0, 346.0, 84.0, 84.0]),
        },
    }
}

pub fn crop_surface(src: &RgbaSurface, rx: u32, ry: u32, rw: u32, rh: u32) -> RgbaSurface {
    if !src.has_valid_len() || rx >= src.width || ry >= src.height {
        return RgbaSurface {
            width: 1,
            height: 1,
            rgba: vec![0, 0, 0, 0],
        };
    }
    let rw = rw.min(src.width.saturating_sub(rx)).max(1);
    let rh = rh.min(src.height.saturating_sub(ry)).max(1);
    let mut out = vec![0u8; (rw * rh * 4) as usize];
    for row in 0..rh {
        let src_start = (((ry + row) * src.width + rx) * 4) as usize;
        let src_end = src_start + (rw * 4) as usize;
        let dst_start = (row * rw * 4) as usize;
        out[dst_start..dst_start + (rw * 4) as usize].copy_from_slice(&src.rgba[src_start..src_end]);
    }
    RgbaSurface {
        width: rw,
        height: rh,
        rgba: out,
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_slanted_text(
    c: &mut Canvas2d,
    fonts: &mut FontEngine,
    text: &str,
    x: f32,
    top_y: f32,
    size_px: f32,
    color: [u8; 4],
    align: TextAlign,
    max_width: Option<f32>,
    bold: bool,
    slant: f32,
) {
    let w_pad = 40.0;
    let raw_w = fonts.measure_width(text, size_px, bold, false).max(20.0);
    let eff_w = max_width.map_or(raw_w, |m| m.min(raw_w).max(20.0));
    let tmp_w = (eff_w + w_pad * 2.0).ceil() as u32;
    let tmp_h = (size_px * 1.5 + 16.0).ceil() as u32;
    let mut tmp = Canvas2d::new(tmp_w, tmp_h);
    fonts.draw_text(
        &mut tmp,
        text,
        w_pad,
        4.0,
        size_px,
        color,
        TextAlign::Left,
        max_width,
        bold,
        false,
    );
    let surf = tmp.into_surface();
    let ox = match align {
        TextAlign::Left => x - w_pad,
        TextAlign::Center => x - eff_w * 0.5 - w_pad,
        TextAlign::Right => x - eff_w - w_pad,
    };
    let h_f = tmp_h as f32;
    for sy in 0..surf.height {
        let shift = (h_f * 0.5 - sy as f32) * slant;
        for sx in 0..surf.width {
            let idx = ((sy * surf.width + sx) * 4) as usize;
            let a = surf.rgba[idx + 3];
            if a == 0 {
                continue;
            }
            c.blend_pixel(
                (ox + sx as f32 + shift).round() as i32,
                (top_y + sy as f32 - 4.0).round() as i32,
                [surf.rgba[idx], surf.rgba[idx + 1], surf.rgba[idx + 2], a],
            );
        }
    }
}

fn fill_trapezoid(
    c: &mut Canvas2d,
    cx: f32,
    top_y: f32,
    top_hw: f32,
    bot_hw: f32,
    h: f32,
    col: [u8; 4],
) {
    c.fill_polygon(
        &[
            (cx - top_hw, top_y),
            (cx + top_hw, top_y),
            (cx + bot_hw, top_y + h),
            (cx - bot_hw, top_y + h),
        ],
        col,
    );
}

fn draw_snow_king(c: &mut Canvas2d, cx: f32, cy: f32, s: f32) {
    let red = hex("#E50914");
    let snow = hex("#FBFBF8");
    let gold = hex("#F6C343");
    c.fill_ellipse(cx, cy + s * 1.5, s * 1.08, s * 0.92, red);
    c.fill_ellipse(cx, cy + s * 1.62, s * 0.8, s * 0.74, snow);
    c.fill_circle(cx, cy, s, snow);
    c.fill_ellipse(cx, cy + s * 0.92, s * 0.62, s * 0.16, red);
    let cw = s * 0.95;
    let top = cy - s * 0.78;
    c.fill_polygon(
        &[
            (cx - cw * 0.5, top),
            (cx - cw * 0.5, top - s * 0.46),
            (cx - cw * 0.25, top - s * 0.2),
            (cx, top - s * 0.58),
            (cx + cw * 0.25, top - s * 0.2),
            (cx + cw * 0.5, top - s * 0.46),
            (cx + cw * 0.5, top),
        ],
        gold,
    );
    c.fill_circle(cx, top - s * 0.13, s * 0.09, red);
    for sx in [-1.0_f32, 1.0] {
        c.fill_ellipse(cx + sx * s * 0.33, cy - s * 0.04, s * 0.11, s * 0.15, hex("#2B6CD8"));
        c.fill_circle(cx + sx * s * 0.33 + s * 0.03, cy - s * 0.09, s * 0.04, hex("#FFFFFF"));
        c.fill_ellipse(cx + sx * s * 0.58, cy + s * 0.26, s * 0.14, s * 0.09, hex("#F7A1B5"));
    }
    c.stroke_line(cx - s * 0.16, cy + s * 0.24, cx + s * 0.16, cy + s * 0.24, (s * 0.08).max(1.5), hex("#C8102E"));
    let hx = cx + s * 1.12;
    let hy = cy + s * 0.78;
    c.fill_polygon(&[(hx - s * 0.24, hy), (hx + s * 0.24, hy), (hx, hy + s * 0.72)], hex("#F2B33D"));
    c.fill_ellipse(hx, hy - s * 0.06, s * 0.27, s * 0.16, snow);
    c.fill_ellipse(hx, hy - s * 0.24, s * 0.19, s * 0.13, snow);
    c.fill_ellipse(hx, hy - s * 0.38, s * 0.10, s * 0.08, snow);
    c.fill_circle(hx - s * 0.16, hy + s * 0.2, s * 0.14, snow);
}

fn draw_highlands_emblem(c: &mut Canvas2d, cx: f32, cy: f32, s: f32, col: [u8; 4], bg: [u8; 4]) {
    c.fill_ellipse(cx, cy, s * 0.78, s, col);
    c.fill_ellipse(cx, cy, s * 0.64, s * 0.86, bg);
    c.fill_polygon(
        &[
            (cx - s * 0.60, cy + s * 0.12),
            (cx - s * 0.20, cy - s * 0.48),
            (cx + s * 0.05, cy - s * 0.16),
            (cx + s * 0.30, cy - s * 0.40),
            (cx + s * 0.60, cy + s * 0.08),
        ],
        col,
    );
    for k in [0.28, 0.52] {
        c.stroke_line(
            cx - s * 0.56,
            cy + s * k,
            cx + s * 0.56,
            cy + s * k,
            (s * 0.11).max(2.0),
            col,
        );
    }
}

fn draw_tgdd_mark(c: &mut Canvas2d, cx: f32, cy: f32, s: f32, fg: [u8; 4], ring_bg: [u8; 4]) {
    c.fill_circle(cx, cy, s, fg);
    c.fill_circle(cx, cy, s * 0.86, ring_bg);
    c.fill_circle(cx + s * 0.12, cy - s * 0.46, s * 0.17, fg);
    c.stroke_line(cx + s * 0.02, cy - s * 0.22, cx - s * 0.30, cy + s * 0.52, (s * 0.16).max(2.0), fg);
    c.stroke_line(cx - s * 0.10, cy + s * 0.18, cx + s * 0.26, cy + s * 0.58, (s * 0.15).max(2.0), fg);
    c.stroke_line(cx - s * 0.56, cy - s * 0.34, cx + s * 0.56, cy - s * 0.04, (s * 0.13).max(2.0), fg);
}

fn draw_dmx_mark(c: &mut Canvas2d, cx: f32, cy: f32, r: f32, disc: [u8; 4], ink: [u8; 4]) {
    c.fill_circle(cx, cy, r, disc);
    c.fill_circle(cx + 0.124 * r, cy - 0.564 * r, 0.164 * r, ink);
    let cells = [
        (0.578, -0.444),
        (-0.178, -0.244),
        (0.067, -0.244),
        (0.311, -0.244),
        (-0.422, -0.044),
        (0.0, -0.02),
        (-0.289, 0.236),
        (0.187, 0.236),
        (-0.547, 0.436),
        (0.333, 0.436),
    ];
    let hw = 0.10 * r;
    let hh = 0.095 * r;
    let sk = 0.05 * r;
    for (u, v) in cells {
        let x = cx + u * r;
        let y = cy + v * r;
        c.fill_polygon(
            &[
                (x - hw - sk, y + hh),
                (x + hw - sk, y + hh),
                (x + hw + sk, y - hh),
                (x - hw + sk, y - hh),
            ],
            ink,
        );
    }
}

fn draw_dmx_screen(c: &mut Canvas2d, fonts: &mut FontEngine, x: f32, y: f32, w: f32, h: f32, k: usize) {
    match k % 6 {
        0 => {
            c.linear_gradient_rect(x, y, w, h, (x, y), (x, y + h), &[(0.0, hex("#3C8DDE")), (0.6, hex("#BFE2FF")), (1.0, hex("#E8F4FF"))]);
            c.fill_polygon(&[(x, y + h), (x + w * 0.3, y + h * 0.35), (x + w * 0.55, y + h * 0.7), (x + w * 0.75, y + h * 0.3), (x + w, y + h * 0.6), (x + w, y + h)], hex("#3F6E4A"));
        }
        1 => {
            for i in 0..6 {
                c.fill_rect(x + i as f32 * w / 6.0, y, w / 6.0, h, if i % 2 == 1 { hex("#2A7F38") } else { hex("#319443") });
            }
            c.stroke_rect(x + w * 0.04, y + h * 0.1, w * 0.92, h * 0.8, 1.5, hex_rgba("#FFFFFF", 210));
            c.stroke_line(x + w * 0.5, y + h * 0.1, x + w * 0.5, y + h * 0.9, 1.5, hex_rgba("#FFFFFF", 210));
            c.fill_rect(x + w * 0.04, y + h * 0.05, w * 0.36, h * 0.18, [0, 0, 0, 150]);
            fonts.draw_text(c, "VIE 2-1 THA", x + w * 0.22, y + h * 0.07, (h * 0.14).max(7.0), hex("#FFFFFF"), TextAlign::Center, Some(w * 0.34), true, false);
        }
        2 => {
            c.fill_rect(x, y, w, h, hex("#0B0B14"));
            let cols = ["#FF2D55", "#FF9500", "#FFCC00", "#34C759", "#00C7BE", "#007AFF", "#AF52DE"];
            for (i, ch) in cols.iter().enumerate() {
                c.fill_ellipse(x + w * (0.1 + i as f32 * 0.13), y + h * 0.45, w * 0.08, h * 0.28, hex(ch));
            }
            fonts.draw_text(c, "4K UHD", x + w * 0.5, y + h * 0.72, (h * 0.2).max(8.0), hex("#FFFFFF"), TextAlign::Center, Some(w * 0.8), true, false);
        }
        3 => {
            c.linear_gradient_rect(x, y, w, h, (x, y), (x, y + h), &[(0.0, hex("#33B5E5")), (1.0, hex("#063A6B"))]);
            for (u, v, col) in [(0.3, 0.45, "#FF8A00"), (0.62, 0.6, "#FFD400"), (0.45, 0.72, "#FF5A5F")] {
                c.fill_ellipse(x + w * u, y + h * v, w * 0.07, h * 0.08, hex(col));
            }
            for i in 0..5 {
                c.fill_rect(x + w * (0.08 + i as f32 * 0.2), y + h * 0.75, w * 0.03, h * 0.25, hex("#2F7D4A"));
            }
        }
        4 => {
            c.linear_gradient_rect(x, y, w, h * 0.62, (x, y), (x, y + h * 0.62), &[(0.0, hex("#2B1E5C")), (0.55, hex("#E8603C")), (1.0, hex("#FFC46B"))]);
            c.fill_circle(x + w * 0.62, y + h * 0.6, h * 0.14, hex("#FFE1A0"));
            c.linear_gradient_rect(x, y + h * 0.62, w, h * 0.38, (x, y + h * 0.62), (x, y + h), &[(0.0, hex("#E07A4E")), (1.0, hex("#2B2F5C"))]);
        }
        _ => {
            c.fill_rect(x, y, w, h, hex("#00AEEF"));
            draw_dmx_mark(c, x + h * 0.36, y + h * 0.5, h * 0.28, hex("#FFF200"), hex("#111111"));
            fonts.draw_text(c, "GIÁ RẺ QUÁ!", x + h * 0.72, y + h * 0.36, (h * 0.24).max(7.0), hex("#FFF200"), TextAlign::Left, Some(w * 0.6), true, false);
        }
    }
}

fn draw_fpt_tiles(c: &mut Canvas2d, x: f32, y: f32, s: f32) {
    let draw_tile = |c: &mut Canvas2d, x0: f32, y0: f32, w: f32, h: f32, col: &str| {
        let k = h * 0.3;
        c.fill_polygon(&[(x0, y0 + h), (x0 + k, y0), (x0 + k + w, y0), (x0 + w, y0 + h)], hex(col));
    };
    draw_tile(c, x, y + s * 0.2, s * 0.62, s, "#034EA2");
    draw_tile(c, x + s * 0.6, y - s * 0.02, s * 0.56, s * 1.44, "#F37021");
    draw_tile(c, x + s * 1.25, y + s * 0.2, s * 0.62, s, "#51B848");
}

fn draw_phuclong_crest(c: &mut Canvas2d, fonts: &mut FontEngine, cx: f32, cy: f32, s: f32, ink: [u8; 4], paper: [u8; 4], band: bool) {
    c.round_rect(cx - s * 0.95, cy - s * 0.85, s * 1.9, s * 1.68, s * 0.45, paper);
    c.stroke_round_rect(cx - s * 0.95, cy - s * 0.85, s * 1.9, s * 1.68, s * 0.45, (s * 0.07).max(2.0), ink);
    c.fill_ellipse(cx, cy - s * 0.32, s * 0.36, s * 0.22, ink);
    c.fill_rect(cx - s * 0.12, cy - s * 0.16, s * 0.24, s * 0.06, ink);
    c.fill_ellipse(cx + s * 0.04, cy - s * 0.58, s * 0.24, s * 0.12, ink);
    if band {
        c.fill_rect(cx - s * 1.05, cy - s * 0.12, s * 2.1, s * 0.42, ink);
        fonts.draw_text(c, "PHUC LONG", cx, cy - s * 0.04, (s * 0.30).max(8.0), paper, TextAlign::Center, Some(s * 1.9), true, false);
        fonts.draw_text(c, "SINCE 1968", cx, cy + s * 0.44, (s * 0.15).max(6.0), ink, TextAlign::Center, Some(s * 1.4), true, false);
    }
}

fn draw_cong_peacock(c: &mut Canvas2d, x: f32, y: f32, w: f32, h: f32) {
    c.fill_rect(x, y, w, h, hex("#C8202A"));
    for (fx, fy, rf) in [(0.25, 0.3, 0.20), (0.75, 0.7, 0.22), (0.8, 0.15, 0.12), (0.2, 0.85, 0.13)] {
        let cx = x + w * fx;
        let cy = y + h * fy;
        let r = w * rf;
        c.fill_circle(cx, cy, r, hex("#F2C230"));
        for k in 0..8 {
            let a = (k as f32 / 8.0) * std::f32::consts::TAU;
            c.fill_ellipse(cx + a.cos() * r * 0.92, cy + a.sin() * r * 0.92, r * 0.35, r * 0.18, hex("#1E7A4A"));
        }
        c.fill_circle(cx, cy, r * 0.45, hex("#F4EFE2"));
        c.fill_circle(cx, cy, r * 0.20, hex("#2B4FA0"));
    }
}

/// Paints the full bespoke `1024x512` sprite atlas + cropped `[0,0,1024,140]` fascia for any VN chain.
pub fn draw_brand_pack(
    brand: VnShopBrand,
    mut brands: Option<&mut BrandRegistry>,
    fonts: &mut FontEngine,
    today: NaiveDate,
) -> ShopBrandTextures {
    let mut c = Canvas2d::new(1024, 512);
    c.fill(hex("#F6F5F1"));

    match brand {
        VnShopBrand::Mixue => {
            c.fill_rect(0.0, 0.0, 1024.0, 140.0, hex("#E50914"));
            draw_snow_king(&mut c, 110.0, 44.0, 29.0);
            fonts.draw_text(&mut c, "MIXUE", 516.0, 22.0, 92.0, hex("#141414"), TextAlign::Center, Some(480.0), true, false);
            fonts.draw_text(&mut c, "MIXUE", 510.0, 18.0, 92.0, hex("#FFFFFF"), TextAlign::Center, Some(480.0), true, false);
            fonts.draw_text(&mut c, "ICE CREAM", 790.0, 26.0, 28.0, hex("#FFFFFF"), TextAlign::Left, Some(210.0), true, false);
            fonts.draw_text(&mut c, "& TEA", 790.0, 62.0, 28.0, hex("#FFFFFF"), TextAlign::Left, Some(210.0), true, false);
            draw_slanted_text(&mut c, fonts, "Since 1997", 790.0, 98.0, 20.0, hex("#FFFFFF"), TextAlign::Left, Some(200.0), true, 0.22);

            // 8-cell menu board [0, 140, 1024, 180]
            c.fill_rect(0.0, 140.0, 1024.0, 180.0, hex("#1A1A1A"));
            let items: [(&str, &str, &str, bool); 8] = [
                ("Kem ốc quế", "10.000đ", "#F2B33D", false),
                ("Sundae dâu", "25.000đ", "#E2475E", true),
                ("Chanh tươi", "15.000đ", "#F3E58A", true),
                ("Trà lô hội", "17.000đ", "#E9E3A8", true),
                ("Trà đào", "22.000đ", "#F3A65C", true),
                ("Trà sữa TT", "25.000đ", "#CFA57C", true),
                ("Sữa bá vương", "30.000đ", "#B98A5E", true),
                ("Dương chi cam", "30.000đ", "#F6C76E", true),
            ];
            let tw = 1024.0 / 8.0;
            for (k, (name, price, drink_hex, is_cup)) in items.iter().enumerate() {
                let bx = k as f32 * tw + 3.0;
                let bw = tw - 6.0;
                let mx = bx + bw * 0.5;
                c.fill_rect(bx, 143.0, bw, 174.0, hex("#FFFFFF"));
                c.fill_rect(bx, 143.0, bw, 94.0, hex("#FFE9EA"));
                if *is_cup {
                    fill_trapezoid(&mut c, mx, 162.0, 21.0, 15.0, 62.0, hex("#E2EBF2"));
                    fill_trapezoid(&mut c, mx, 172.0, 20.0, 15.0, 52.0, hex(drink_hex));
                    c.fill_rect(mx - 19.0, 190.0, 38.0, 12.0, hex("#E50914"));
                } else {
                    c.fill_polygon(&[(mx - 16.0, 194.0), (mx + 16.0, 194.0), (mx, 232.0)], hex("#F2B33D"));
                    c.fill_ellipse(mx, 188.0, 18.0, 11.0, hex("#FFFDF6"));
                    c.fill_ellipse(mx, 174.0, 13.0, 9.0, hex("#FFFDF6"));
                }
                fonts.draw_text(&mut c, name, mx, 244.0, 14.0, hex("#1C1F24"), TextAlign::Center, Some(bw - 8.0), true, false);
                fonts.draw_text(&mut c, price, mx, 282.0, 19.0, hex("#E50914"), TextAlign::Center, Some(bw - 6.0), true, false);
            }

            // Counter panel [0, 320, 560, 110]
            c.fill_rect(0.0, 320.0, 560.0, 110.0, hex("#E50914"));
            c.round_rect(112.0, 340.0, 336.0, 70.0, 32.0, hex("#FFFFFF"));
            fonts.draw_text(&mut c, "MIXUE", 280.0, 346.0, 38.0, hex("#E50914"), TextAlign::Center, Some(270.0), true, false);
            fonts.draw_text(&mut c, "ICE CREAM & TEA", 280.0, 388.0, 14.0, hex("#E50914"), TextAlign::Center, Some(270.0), true, false);
            draw_snow_king(&mut c, 52.0, 355.0, 17.0);
            draw_snow_king(&mut c, 498.0, 355.0, 17.0);

            // Slogan band [0, 430, 560, 82]
            c.fill_rect(0.0, 430.0, 560.0, 82.0, hex("#E50914"));
            fonts.draw_text(&mut c, "I LOVE YOU  ♥  YOU LOVE ME", 280.0, 452.0, 34.0, hex("#FFFFFF"), TextAlign::Center, Some(530.0), true, false);

            // Posters A [560, 320, 150, 192] & B [710, 320, 150, 192]
            for (px, title, price, col) in [(560.0, "KEM ỐC QUẾ", "10K", "#FFE9EA"), (710.0, "SUPER SUNDAE", "25K", "#E2475E")] {
                c.fill_rect(px + 6.0, 326.0, 138.0, 180.0, hex("#FFFFFF"));
                c.fill_rect(px + 6.0, 326.0, 138.0, 34.0, hex("#E50914"));
                fonts.draw_text(&mut c, title, px + 75.0, 334.0, 15.0, hex("#FFFFFF"), TextAlign::Center, Some(128.0), true, false);
                c.fill_circle(px + 75.0, 412.0, 46.0, hex("#FFE9EA"));
                c.fill_ellipse(px + 75.0, 410.0, 22.0, 24.0, hex(col));
                c.fill_circle(px + 75.0, 476.0, 23.0, hex("#FFD400"));
                fonts.draw_text(&mut c, price, px + 75.0, 465.0, 20.0, hex("#E50914"), TextAlign::Center, None, true, false);
            }

            // Round blade box [860, 320, 164, 164] & hours [860, 484, 164, 28]
            c.fill_rect(860.0, 320.0, 164.0, 192.0, hex("#FFFFFF"));
            c.fill_circle(942.0, 402.0, 80.0, hex("#FFFFFF"));
            c.fill_circle(942.0, 402.0, 71.0, hex("#E50914"));
            draw_snow_king(&mut c, 932.0, 384.0, 23.0);
            fonts.draw_text(&mut c, "MIXUE", 942.0, 444.0, 20.0, hex("#FFFFFF"), TextAlign::Center, Some(110.0), true, false);
            c.round_rect(862.0, 486.0, 160.0, 24.0, 7.0, hex("#E50914"));
            fonts.draw_text(&mut c, "MỞ CỬA 9:00 - 22:00", 942.0, 490.0, 14.0, hex("#FFFFFF"), TextAlign::Center, Some(152.0), true, false);
        }
        VnShopBrand::Highlands => {
            c.fill_rect(0.0, 0.0, 1024.0, 140.0, hex("#9B1C21"));
            c.fill_rect(0.0, 130.0, 1024.0, 10.0, [0, 0, 0, 45]);
            draw_highlands_emblem(&mut c, 150.0, 70.0, 44.0, hex("#FFFFFF"), hex("#9B1C21"));
            fonts.draw_text(&mut c, "HIGHLANDS", 232.0, 24.0, 68.0, [0, 0, 0, 90], TextAlign::Left, Some(620.0), true, false);
            fonts.draw_text(&mut c, "HIGHLANDS", 230.0, 20.0, 68.0, hex("#FFFFFF"), TextAlign::Left, Some(620.0), true, false);
            fonts.draw_text(&mut c, "C O F F E E ®", 236.0, 96.0, 24.0, hex("#FFFFFF"), TextAlign::Left, Some(420.0), true, false);

            // Chalk menu board [0, 140, 1024, 180]
            c.fill_rect(0.0, 140.0, 1024.0, 180.0, hex("#231915"));
            let cols_menu: [(&str, &[(&str, &str)]); 3] = [
                ("CÀ PHÊ PHIN", &[("Phin Sữa Đá", "29.000đ"), ("Phin Đen Đá", "29.000đ"), ("Phindi Hạnh Nhân", "45.000đ")]),
                ("FREEZE", &[("Freeze Trà Xanh", "55.000đ"), ("Caramel Freeze", "55.000đ"), ("Cookies & Cream", "55.000đ")]),
                ("TRÀ & BÁNH", &[("Trà Sen Vàng", "45.000đ"), ("Trà Thạch Đào", "45.000đ"), ("Bánh Mì Que", "19.000đ")]),
            ];
            let cw = 1024.0 / 3.0;
            for (k, (head, rows)) in cols_menu.iter().enumerate() {
                let bx = k as f32 * cw + 14.0;
                c.fill_rect(bx - 6.0, 150.0, cw - 16.0, 32.0, hex("#9B1C21"));
                fonts.draw_text(&mut c, head, bx + 4.0, 156.0, 18.0, hex("#FFFFFF"), TextAlign::Left, Some(cw - 32.0), true, false);
                for (i, (item, price)) in rows.iter().enumerate() {
                    let ry = 194.0 + i as f32 * 36.0;
                    fonts.draw_text(&mut c, item, bx + 4.0, ry, 17.0, hex("#F2EBDF"), TextAlign::Left, Some(cw * 0.58), false, false);
                    fonts.draw_text(&mut c, price, bx + cw - 30.0, ry, 17.0, hex("#F2C14E"), TextAlign::Right, None, true, false);
                }
            }

            // Counter wood + red band [0, 320, 560, 110] + wall text [0, 430, 560, 82]
            c.fill_rect(0.0, 320.0, 560.0, 110.0, hex("#7A4B2E"));
            c.fill_rect(0.0, 353.0, 560.0, 44.0, hex("#9B1C21"));
            draw_highlands_emblem(&mut c, 150.0, 375.0, 15.0, hex("#FFFFFF"), hex("#9B1C21"));
            fonts.draw_text(&mut c, "HIGHLANDS COFFEE", 185.0, 362.0, 24.0, hex("#FFFFFF"), TextAlign::Left, Some(340.0), true, false);
            c.fill_rect(0.0, 430.0, 560.0, 82.0, hex("#9B1C21"));
            draw_slanted_text(&mut c, fonts, "Tự hào cà phê Việt", 280.0, 454.0, 28.0, hex("#FFFFFF"), TextAlign::Center, Some(520.0), true, 0.18);

            // Posters + round emblem + hours
            for (px, title, price, col) in [(560.0, "PHIN SỮA ĐÁ", "29K", "#8A5A3B"), (710.0, "FREEZE TRÀ XANH", "55K", "#7FA350")] {
                c.fill_rect(px + 6.0, 326.0, 138.0, 180.0, hex("#EFE6D8"));
                c.fill_rect(px + 6.0, 326.0, 138.0, 36.0, hex("#9B1C21"));
                fonts.draw_text(&mut c, title, px + 75.0, 334.0, 14.0, hex("#FFFFFF"), TextAlign::Center, Some(128.0), true, false);
                fill_trapezoid(&mut c, px + 75.0, 386.0, 24.0, 18.0, 68.0, hex(col));
                c.fill_rect(px + 54.0, 412.0, 42.0, 16.0, hex("#9B1C21"));
                fonts.draw_text(&mut c, price, px + 75.0, 468.0, 28.0, hex("#9B1C21"), TextAlign::Center, None, true, false);
            }
            c.fill_circle(942.0, 402.0, 80.0, hex("#9B1C21"));
            draw_highlands_emblem(&mut c, 942.0, 402.0, 45.0, hex("#FFFFFF"), hex("#9B1C21"));
            c.round_rect(862.0, 486.0, 160.0, 24.0, 7.0, hex("#9B1C21"));
            fonts.draw_text(&mut c, "MỞ CỬA 7:00 - 23:00", 942.0, 490.0, 14.0, hex("#FFFFFF"), TextAlign::Center, Some(152.0), true, false);
        }
        VnShopBrand::Tgdd => {
            c.fill_rect(0.0, 0.0, 1024.0, 140.0, hex("#FFD400"));
            c.fill_rect(0.0, 0.0, 1024.0, 12.0, [255, 255, 255, 56]);
            c.fill_rect(0.0, 131.0, 1024.0, 9.0, hex("#141414"));
            draw_tgdd_mark(&mut c, 120.0, 66.0, 46.0, hex("#141414"), hex("#FFD400"));
            draw_slanted_text(&mut c, fonts, "thegioididong.com", 200.0, 26.0, 78.0, hex("#141414"), TextAlign::Left, Some(740.0), true, 0.16);

            // Band [0, 140, 1024, 70]
            c.fill_rect(0.0, 140.0, 1024.0, 70.0, hex("#FFD400"));
            c.fill_rect(0.0, 202.0, 1024.0, 8.0, hex("#141414"));
            for k in 0..3 {
                let ox = 44.0 + k as f32 * 340.0;
                draw_tgdd_mark(&mut c, ox, 172.0, 18.0, hex("#141414"), hex("#FFD400"));
                draw_slanted_text(&mut c, fonts, "thegioididong.com", ox + 28.0, 158.0, 28.0, hex("#141414"), TextAlign::Left, Some(250.0), true, 0.16);
            }

            // Phone posters A & B (NO food menu!)
            for (px, top, big, under) in [(0.0, "TRẢ GÓP", "0%", "Duyệt nhanh 15 phút"), (200.0, "THU CŨ", "ĐỔI MỚI", "Lên đời liền tay")] {
                c.fill_rect(px + 6.0, 216.0, 188.0, 248.0, hex("#141414"));
                fonts.draw_text(&mut c, top, px + 100.0, 232.0, 24.0, hex("#FFD400"), TextAlign::Center, Some(176.0), true, false);
                fonts.draw_text(&mut c, big, px + 100.0, 266.0, if big.len() > 3 { 32.0 } else { 54.0 }, hex("#FFD400"), TextAlign::Center, Some(176.0), true, false);
                c.round_rect(px + 66.0, 332.0, 68.0, 96.0, 10.0, hex("#2A2E35"));
                c.linear_gradient_rect(px + 71.0, 338.0, 58.0, 84.0, (px + 71.0, 338.0), (px + 129.0, 422.0), &[(0.0, hex("#5B8DEF")), (0.5, hex("#A66CFF")), (1.0, hex("#FF8A65"))]);
                c.fill_rect(px + 91.0, 342.0, 18.0, 4.0, hex("#111111"));
                fonts.draw_text(&mut c, under, px + 100.0, 438.0, 14.0, hex("#FFFFFF"), TextAlign::Center, Some(176.0), true, false);
            }

            // Counter panel [400, 210, 420, 110]
            c.fill_rect(400.0, 210.0, 420.0, 110.0, hex("#141414"));
            c.fill_rect(400.0, 310.0, 420.0, 10.0, hex("#FFD400"));
            draw_tgdd_mark(&mut c, 452.0, 260.0, 28.0, hex("#FFD400"), hex("#141414"));
            fonts.draw_text(&mut c, "thegioididong.com", 496.0, 232.0, 34.0, hex("#FFD400"), TextAlign::Left, Some(300.0), true, false);
            fonts.draw_text(&mut c, "THU NGÂN", 498.0, 278.0, 16.0, hex("#FFFFFF"), TextAlign::Left, None, true, false);

            // Hours [400, 330, 200, 30], Tag [620, 330, 120, 60], Back wall [400, 400, 624, 70]
            c.round_rect(402.0, 332.0, 196.0, 26.0, 7.0, hex("#FFD400"));
            fonts.draw_text(&mut c, "MỞ CỬA 8:00 - 22:00", 500.0, 337.0, 15.0, hex("#141414"), TextAlign::Center, Some(184.0), true, false);
            c.fill_rect(620.0, 330.0, 120.0, 60.0, hex("#FFD400"));
            fonts.draw_text(&mut c, "GIẢM SỐC", 680.0, 342.0, 14.0, hex("#141414"), TextAlign::Center, Some(110.0), true, false);
            fonts.draw_text(&mut c, "-30%", 680.0, 362.0, 22.0, hex("#D32F2F"), TextAlign::Center, None, true, false);
            c.fill_rect(400.0, 400.0, 624.0, 70.0, hex("#141414"));
            fonts.draw_text(&mut c, "ĐIỆN THOẠI · LAPTOP · PHỤ KIỆN CHÍNH HÃNG", 712.0, 424.0, 24.0, hex("#FFD400"), TextAlign::Center, Some(600.0), true, false);
        }
        VnShopBrand::DienMayXanh => {
            c.fill_rect(0.0, 0.0, 1024.0, 140.0, hex("#00AEEF"));
            c.fill_rect(0.0, 0.0, 1024.0, 12.0, [255, 255, 255, 45]);
            c.fill_rect(0.0, 132.0, 1024.0, 8.0, hex("#0096D1"));
            draw_dmx_mark(&mut c, 210.0, 66.0, 50.0, hex("#FFF200"), hex("#111111"));
            draw_slanted_text(&mut c, fonts, "Điện máy XANH", 286.0, 26.0, 74.0, hex("#FFF200"), TextAlign::Left, Some(650.0), true, 0.20);

            // Band [0, 140, 1024, 70]
            c.fill_rect(0.0, 140.0, 1024.0, 70.0, hex("#00AEEF"));
            c.fill_rect(0.0, 204.0, 1024.0, 6.0, hex("#FFF200"));
            for k in 0..3 {
                let cx = 170.0 + k as f32 * 342.0;
                draw_dmx_mark(&mut c, cx - 108.0, 172.0, 20.0, hex("#FFF200"), hex("#111111"));
                draw_slanted_text(&mut c, fonts, "Điện máy XANH", cx - 78.0, 158.0, 28.0, hex("#FFF200"), TextAlign::Left, Some(220.0), true, 0.20);
            }

            // Poster A: Máy lạnh 40%
            c.fill_rect(6.0, 216.0, 188.0, 248.0, hex("#FFFFFF"));
            c.fill_rect(6.0, 216.0, 188.0, 62.0, hex("#00AEEF"));
            fonts.draw_text(&mut c, "MÁY LẠNH", 100.0, 232.0, 28.0, hex("#FFF200"), TextAlign::Center, Some(170.0), true, false);
            c.round_rect(30.0, 296.0, 140.0, 38.0, 9.0, hex("#F7F8FA"));
            c.stroke_round_rect(30.0, 296.0, 140.0, 38.0, 9.0, 2.0, hex("#C9CED6"));
            c.fill_rect(42.0, 322.0, 116.0, 4.0, hex("#5A6270"));
            fonts.draw_text(&mut c, "GIẢM ĐẾN", 100.0, 360.0, 20.0, hex("#E3262B"), TextAlign::Center, None, true, false);
            fonts.draw_text(&mut c, "40%", 100.0, 384.0, 52.0, hex("#E3262B"), TextAlign::Center, None, true, false);
            fonts.draw_text(&mut c, "Lắp đặt miễn phí", 100.0, 444.0, 13.0, hex("#16181C"), TextAlign::Center, Some(170.0), true, false);

            // Poster B: Trả góp 0% TV
            c.fill_rect(206.0, 216.0, 188.0, 248.0, hex("#FFF200"));
            fonts.draw_text(&mut c, "TRẢ GÓP", 300.0, 232.0, 24.0, hex("#0072BC"), TextAlign::Center, None, true, false);
            fonts.draw_text(&mut c, "0%", 300.0, 256.0, 56.0, hex("#0072BC"), TextAlign::Center, None, true, false);
            c.fill_rect(222.0, 334.0, 156.0, 80.0, hex("#16181C"));
            draw_dmx_screen(&mut c, fonts, 227.0, 339.0, 146.0, 70.0, 0);
            fonts.draw_text(&mut c, "Tivi 4K · Duyệt 15 phút", 300.0, 442.0, 14.0, hex("#0072BC"), TextAlign::Center, Some(176.0), true, false);

            // Panel + hours + tag + 6 TV screens
            c.fill_rect(400.0, 210.0, 420.0, 110.0, hex("#00AEEF"));
            c.fill_rect(400.0, 310.0, 420.0, 10.0, hex("#FFF200"));
            draw_dmx_mark(&mut c, 466.0, 252.0, 22.0, hex("#FFF200"), hex("#111111"));
            fonts.draw_text(&mut c, "Điện máy XANH", 635.0, 236.0, 28.0, hex("#FFF200"), TextAlign::Center, Some(270.0), true, false);
            fonts.draw_text(&mut c, "THU NGÂN", 610.0, 280.0, 16.0, hex("#FFFFFF"), TextAlign::Center, None, true, false);

            c.round_rect(402.0, 332.0, 196.0, 26.0, 7.0, hex("#FFF200"));
            fonts.draw_text(&mut c, "MỞ CỬA 8:00 - 22:00", 500.0, 337.0, 15.0, hex("#0072BC"), TextAlign::Center, Some(184.0), true, false);
            c.fill_rect(620.0, 330.0, 120.0, 60.0, hex("#FFF200"));
            c.fill_rect(620.0, 330.0, 120.0, 16.0, hex("#0072BC"));
            fonts.draw_text(&mut c, "GIÁ SỐC", 680.0, 332.0, 11.0, hex("#FFFFFF"), TextAlign::Center, None, true, false);
            fonts.draw_text(&mut c, "-30%", 680.0, 356.0, 24.0, hex("#E3262B"), TextAlign::Center, None, true, false);

            for k in 0..6 {
                let sx = 823.0 + (k % 2) as f32 * 102.0;
                let sy = 213.0 + (k / 2) as f32 * 60.0;
                draw_dmx_screen(&mut c, fonts, sx, sy, 96.0, 54.0, k);
            }
            c.fill_rect(400.0, 400.0, 624.0, 70.0, hex("#0072BC"));
            fonts.draw_text(&mut c, "Giao hàng · Lắp đặt miễn phí tận nhà", 712.0, 422.0, 26.0, hex("#FFFFFF"), TextAlign::Center, Some(600.0), true, false);
        }
        VnShopBrand::CongCaPhe => {
            c.fill_rect(0.0, 0.0, 1024.0, 140.0, hex("#56663A"));
            for k in 0..70 {
                let col = if k % 2 == 1 { [0, 0, 0, 14] } else { [255, 255, 255, 12] };
                c.fill_rect(((k * 137) % 1000) as f32, ((k * 53) % 130) as f32, 24.0, 3.0, col);
            }
            c.fill_rect(0.0, 130.0, 1024.0, 10.0, [0, 0, 0, 56]);
            fonts.draw_text(&mut c, "CỘNG", 380.0, 22.0, 88.0, [0, 0, 0, 90], TextAlign::Center, None, true, false);
            fonts.draw_text(&mut c, "CỘNG", 376.0, 18.0, 88.0, hex("#F7F1E1"), TextAlign::Center, None, true, false);
            fonts.draw_text(&mut c, "CÀ PHÊ", 660.0, 58.0, 38.0, hex("#F7F1E1"), TextAlign::Left, None, true, false);

            // Ration coupon menu [0, 140, 1024, 180]
            c.fill_rect(0.0, 140.0, 1024.0, 180.0, hex("#4E3422"));
            c.fill_rect(10.0, 150.0, 1004.0, 160.0, hex("#EFE3C4"));
            fonts.draw_text(&mut c, "THỰC ĐƠN", 26.0, 158.0, 18.0, hex("#3B2A1C"), TextAlign::Left, None, true, false);
            let coupons: [(&str, &str, &str); 6] = [
                ("Cốt Dừa Cà Phê", "59.000đ", "#F1E6C8"),
                ("Cốm Xanh", "69.000đ", "#DCE8C8"),
                ("Bạc Xỉu", "45.000đ", "#F3D9CF"),
                ("Nâu Đá", "35.000đ", "#D9E3EC"),
                ("Đen Đá", "35.000đ", "#ECE1C9"),
                ("Sữa Chua Cà Phê", "55.000đ", "#E8D9EA"),
            ];
            let cw = 964.0 / 6.0;
            for (k, (name, price, tint)) in coupons.iter().enumerate() {
                let x = 30.0 + k as f32 * cw;
                c.fill_rect(x, 192.0, cw - 12.0, 114.0, hex(tint));
                c.stroke_rect(x + 5.0, 197.0, cw - 22.0, 104.0, 2.0, hex_rgba("#3C2814", 140));
                fonts.draw_text(&mut c, "PHIẾU MUA HÀNG", x + (cw - 12.0) * 0.5, 204.0, 11.0, hex("#3B2A1C"), TextAlign::Center, Some(cw - 24.0), true, false);
                fonts.draw_text(&mut c, name, x + (cw - 12.0) * 0.5, 234.0, 16.0, hex("#3B2A1C"), TextAlign::Center, Some(cw - 24.0), true, false);
                fonts.draw_text(&mut c, price, x + (cw - 12.0) * 0.5, 272.0, 18.0, hex("#B1181F"), TextAlign::Center, Some(cw - 24.0), true, false);
            }

            // Counter wood + olive panel [0, 320, 520, 100] & plank [0, 420, 520, 92]
            c.fill_rect(0.0, 320.0, 520.0, 100.0, hex("#7A5232"));
            c.fill_rect(0.0, 338.0, 520.0, 64.0, hex("#56663A"));
            c.fill_rect(190.0, 330.0, 140.0, 80.0, hex("#FFFFFF"));
            fonts.draw_text(&mut c, "CỘNG", 260.0, 340.0, 32.0, hex("#4E5E2B"), TextAlign::Center, Some(120.0), true, false);
            c.fill_rect(202.0, 382.0, 116.0, 13.0, hex("#B1181F"));
            c.round_rect(6.0, 428.0, 508.0, 76.0, 6.0, hex("#6B4A32"));
            fonts.draw_text(&mut c, "Ở ĐÂY CÓ BÁN CÀ PHÊ", 260.0, 450.0, 36.0, hex("#F4EFE4"), TextAlign::Center, Some(480.0), true, false);

            // Retro posters A [520, 320, 140, 192] & B [660, 320, 140, 192]
            for (px, title, price, drink) in [(520.0, "CỐT DỪA", "59K", "#F1EADB"), (660.0, "SỮA CHUA", "55K", "#F5F1E8")] {
                c.fill_rect(px + 6.0, 326.0, 128.0, 180.0, hex("#EFE3C4"));
                c.stroke_rect(px + 12.0, 332.0, 116.0, 168.0, 3.0, hex("#B1181F"));
                fonts.draw_text(&mut c, title, px + 70.0, 342.0, 14.0, hex("#4E5E2B"), TextAlign::Center, Some(108.0), true, false);
                fill_trapezoid(&mut c, px + 70.0, 372.0, 22.0, 17.0, 66.0, hex(drink));
                c.fill_rect(px + 50.0, 376.0, 40.0, 12.0, hex("#5A3A22"));
                fonts.draw_text(&mut c, price, px + 70.0, 464.0, 26.0, hex("#B1181F"), TextAlign::Center, None, true, false);
            }

            // Wooden hours badge [800, 320, 112, 112], Peacock [912, 320, 112, 112], Photos + Live Calendar [800, 432, 224, 80]
            c.fill_circle(856.0, 376.0, 54.0, hex("#8A5E3A"));
            fonts.draw_text(&mut c, "MỞ CỬA", 856.0, 348.0, 14.0, hex("#F4EFE4"), TextAlign::Center, None, true, false);
            fonts.draw_text(&mut c, "7:00-23:00", 856.0, 374.0, 16.0, hex("#F4EFE4"), TextAlign::Center, Some(96.0), true, false);
            draw_cong_peacock(&mut c, 912.0, 320.0, 112.0, 112.0);
            c.fill_rect(800.0, 432.0, 224.0, 80.0, hex("#56663A"));
            for (fx, fy, fw, fh) in [(0.02, 0.1, 0.2, 0.55), (0.25, 0.25, 0.16, 0.5), (0.44, 0.08, 0.22, 0.6)] {
                c.fill_rect(800.0 + 224.0 * fx, 432.0 + 80.0 * fy, 224.0 * fw, 80.0 * fh, hex("#2B2016"));
                c.fill_rect(803.0 + 224.0 * fx, 435.0 + 80.0 * fy, 224.0 * fw - 6.0, 80.0 * fh - 6.0, hex("#CDBB97"));
            }
            c.fill_rect(961.0, 436.0, 54.0, 68.0, hex("#F7F4EC"));
            c.fill_rect(961.0, 436.0, 54.0, 16.0, hex("#B1181F"));
            let month_txt = format!("THÁNG {}", today.month());
            let day_txt = format!("{}", today.day());
            fonts.draw_text(&mut c, &month_txt, 988.0, 438.0, 10.0, hex("#FFFFFF"), TextAlign::Center, Some(50.0), true, false);
            fonts.draw_text(&mut c, &day_txt, 988.0, 462.0, 28.0, hex("#B1181F"), TextAlign::Center, Some(48.0), true, false);
        }
        VnShopBrand::Katinat => {
            c.fill_rect(0.0, 0.0, 1024.0, 140.0, hex("#1A2B4C"));
            c.fill_rect(0.0, 132.0, 1024.0, 8.0, [0, 0, 0, 72]);
            let letters = ['K', 'A', 'T', 'I', 'N', 'A', 'T'];
            for (i, ch) in letters.iter().enumerate() {
                let lx = 260.0 + i as f32 * 82.0;
                let bow = ((i as f32 - 3.0) / 3.0).powi(2) * 14.0;
                let mut sbuf = [0u8; 4];
                let ls = ch.encode_utf8(&mut sbuf);
                fonts.draw_text(&mut c, ls, lx, 12.0 + bow * 0.3, 82.0 + bow, hex("#BF9369"), TextAlign::Center, None, true, false);
            }
            fonts.draw_text(&mut c, "C O F F E E   &   T E A   H O U S E", 512.0, 108.0, 20.0, hex("#BF9369"), TextAlign::Center, Some(720.0), true, false);

            // Menu + 3 Rainbow Cups [0, 140, 1024, 180]
            c.fill_rect(0.0, 140.0, 1024.0, 180.0, hex("#F6EEE2"));
            c.fill_rect(0.0, 140.0, 1024.0, 8.0, hex("#1A2B4C"));
            c.fill_rect(0.0, 312.0, 1024.0, 8.0, hex("#1A2B4C"));
            for (k, (head, rows)) in [
                ("TRÀ SỮA", [("Oolong Nướng", "42.000đ"), ("Oolong Huyền Châu", "55.000đ"), ("Oolong Ba Lá", "42.000đ")]),
                ("ĐÁ XAY & TRÀ", [("Bơ Già Dừa Non", "55.000đ"), ("Trà Sữa Chôm Chôm", "60.000đ"), ("Hồng Trà Sữa", "65.000đ")]),
            ]
            .iter()
            .enumerate()
            {
                let bx = 22.0 + k as f32 * 380.0;
                fonts.draw_text(&mut c, head, bx, 158.0, 20.0, hex("#1A2B4C"), TextAlign::Left, None, true, false);
                c.fill_rect(bx, 184.0, 330.0, 3.0, hex("#BF9369"));
                for (i, (n, p)) in rows.iter().enumerate() {
                    let ry = 198.0 + i as f32 * 34.0;
                    fonts.draw_text(&mut c, n, bx, ry, 17.0, hex("#26324A"), TextAlign::Left, Some(220.0), false, false);
                    fonts.draw_text(&mut c, p, bx + 325.0, ry, 17.0, hex("#9A6B3F"), TextAlign::Right, None, true, false);
                }
            }
            for (cx, layers) in [
                (824.0, ["#2A1D16", "#B98E66", "#F3E7D3"]),
                (894.0, ["#F4F1E6", "#8DB255", "#E9F0D8"]),
                (964.0, ["#E8C0C8", "#F2D4B6", "#FFFFFF"]),
            ] {
                fill_trapezoid(&mut c, cx, 190.0, 24.0, 19.0, 96.0, hex(layers[1]));
                fill_trapezoid(&mut c, cx, 190.0, 24.0, 22.0, 22.0, hex(layers[2]));
                fill_trapezoid(&mut c, cx, 266.0, 21.0, 19.0, 20.0, hex(layers[0]));
            }

            c.fill_rect(0.0, 320.0, 560.0, 110.0, hex("#1A2B4C"));
            c.fill_rect(0.0, 330.0, 560.0, 3.0, hex("#BF9369"));
            fonts.draw_text(&mut c, "KATINAT", 280.0, 344.0, 52.0, hex("#BF9369"), TextAlign::Center, Some(480.0), true, false);
            c.fill_rect(0.0, 430.0, 560.0, 82.0, hex("#1A2B4C"));
            fonts.draw_text(&mut c, "KATINAT", 280.0, 444.0, 52.0, hex("#BF9369"), TextAlign::Center, Some(480.0), true, false);

            for (px, title, price, col) in [(560.0, "OOLONG NƯỚNG", "55K", "#B98E66"), (710.0, "BƠ GIÀ DỪA NON", "55K", "#8DB255")] {
                c.fill_rect(px + 6.0, 326.0, 138.0, 180.0, hex("#F6EEE2"));
                c.fill_rect(px + 6.0, 326.0, 138.0, 40.0, hex("#1A2B4C"));
                fonts.draw_text(&mut c, title, px + 75.0, 336.0, 13.0, hex("#FFFFFF"), TextAlign::Center, Some(126.0), true, false);
                fill_trapezoid(&mut c, px + 75.0, 392.0, 24.0, 18.0, 62.0, hex(col));
                fonts.draw_text(&mut c, price, px + 75.0, 466.0, 28.0, hex("#1A2B4C"), TextAlign::Center, None, true, false);
            }
            c.fill_circle(942.0, 402.0, 80.0, hex("#BF9369"));
            fonts.draw_text(&mut c, "K", 942.0, 360.0, 74.0, hex("#1A2B4C"), TextAlign::Center, None, true, false);
            c.round_rect(862.0, 486.0, 160.0, 24.0, 7.0, hex("#1A2B4C"));
            fonts.draw_text(&mut c, "MỞ CỬA 7:00 - 23:00", 942.0, 490.0, 14.0, hex("#FFFFFF"), TextAlign::Center, Some(152.0), true, false);
        }
        VnShopBrand::PhucLong => {
            c.fill_rect(0.0, 0.0, 1024.0, 140.0, hex("#006F3C"));
            c.fill_rect(0.0, 131.0, 1024.0, 9.0, [0, 0, 0, 56]);
            draw_phuclong_crest(&mut c, fonts, 180.0, 74.0, 54.0, hex("#006F3C"), hex("#FFFFFF"), true);
            fonts.draw_text(&mut c, "PHÚC LONG", 272.0, 22.0, 72.0, [0, 0, 0, 64], TextAlign::Left, Some(620.0), true, false);
            fonts.draw_text(&mut c, "PHÚC LONG", 270.0, 18.0, 72.0, hex("#FFFFFF"), TextAlign::Left, Some(620.0), true, false);
            fonts.draw_text(&mut c, "C O F F E E   &   T E A", 274.0, 98.0, 22.0, hex("#FFFFFF"), TextAlign::Left, Some(600.0), true, false);

            // Menu [0, 140, 1024, 180]
            c.fill_rect(0.0, 140.0, 1024.0, 180.0, hex("#0B4A2C"));
            for (k, (head, rows)) in [
                ("TRÀ SỮA", [("Trà Sữa Phúc Long", "55.000đ"), ("Hồng Trà Sữa", "55.000đ"), ("Trà Sữa Matcha", "60.000đ")]),
                ("TRÀ TRÁI CÂY", [("Trà Đào", "60.000đ"), ("Ô Long Cam Đào", "65.000đ"), ("Hồng Trà Đào Sữa", "60.000đ")]),
            ]
            .iter()
            .enumerate()
            {
                let bx = 22.0 + k as f32 * 380.0;
                c.fill_rect(bx - 6.0, 152.0, 330.0, 32.0, hex("#FFFFFF"));
                fonts.draw_text(&mut c, head, bx, 158.0, 19.0, hex("#006F3C"), TextAlign::Left, None, true, false);
                for (i, (n, p)) in rows.iter().enumerate() {
                    let ry = 200.0 + i as f32 * 34.0;
                    fonts.draw_text(&mut c, n, bx, ry, 18.0, hex("#F2EFE6"), TextAlign::Left, Some(220.0), false, false);
                    fonts.draw_text(&mut c, p, bx + 320.0, ry, 18.0, hex("#F5D76E"), TextAlign::Right, None, true, false);
                }
            }
            for (cx, drink) in [(834.0, "#C79A6B"), (899.0, "#E8A14B"), (964.0, "#8DB255")] {
                fill_trapezoid(&mut c, cx, 174.0, 24.0, 18.0, 96.0, hex(drink));
                c.fill_rect(cx - 21.0, 214.0, 42.0, 24.0, hex("#006F3C"));
            }

            c.fill_rect(0.0, 320.0, 560.0, 110.0, hex("#A47A52"));
            c.fill_rect(0.0, 346.0, 560.0, 58.0, hex("#006F3C"));
            draw_phuclong_crest(&mut c, fonts, 112.0, 375.0, 22.0, hex("#006F3C"), hex("#FFFFFF"), false);
            fonts.draw_text(&mut c, "PHÚC LONG · COFFEE & TEA", 162.0, 358.0, 26.0, hex("#FFFFFF"), TextAlign::Left, Some(380.0), true, false);
            c.fill_rect(0.0, 430.0, 560.0, 82.0, hex("#006F3C"));
            fonts.draw_text(&mut c, "TRÀ NGON TỪ ĐỒI BẢO LỘC · SINCE 1968", 280.0, 456.0, 24.0, hex("#FFFFFF"), TextAlign::Center, Some(540.0), true, false);

            for (px, title, price, drink) in [(560.0, "TRÀ SỮA PHÚC LONG", "55K", "#C79A6B"), (710.0, "TRÀ ĐÀO", "60K", "#E8A14B")] {
                c.fill_rect(px + 6.0, 326.0, 138.0, 180.0, hex("#F4F2EC"));
                c.fill_rect(px + 6.0, 326.0, 138.0, 38.0, hex("#006F3C"));
                fonts.draw_text(&mut c, title, px + 75.0, 336.0, 13.0, hex("#FFFFFF"), TextAlign::Center, Some(126.0), true, false);
                fill_trapezoid(&mut c, px + 75.0, 390.0, 24.0, 18.0, 62.0, hex(drink));
                fonts.draw_text(&mut c, price, px + 75.0, 466.0, 28.0, hex("#006F3C"), TextAlign::Center, None, true, false);
            }
            c.fill_rect(860.0, 320.0, 164.0, 164.0, hex("#1F2A24"));
            c.stroke_rect(864.0, 324.0, 156.0, 156.0, 7.0, hex("#A47A52"));
            draw_phuclong_crest(&mut c, fonts, 942.0, 364.0, 24.0, hex("#FFFFFF"), hex("#1F2A24"), false);
            fonts.draw_text(&mut c, "TRÀ SỮA 55K", 942.0, 424.0, 18.0, hex("#F5D76E"), TextAlign::Center, Some(140.0), true, false);
            c.round_rect(862.0, 486.0, 160.0, 24.0, 7.0, hex("#006F3C"));
            fonts.draw_text(&mut c, "MỞ CỬA 7:00 - 22:30", 942.0, 490.0, 14.0, hex("#FFFFFF"), TextAlign::Center, Some(152.0), true, false);
        }
        VnShopBrand::LongChau => {
            c.fill_rect(0.0, 0.0, 1024.0, 140.0, hex("#1554D1"));
            c.fill_rect(0.0, 132.0, 1024.0, 8.0, [0, 0, 0, 52]);
            draw_fpt_tiles(&mut c, 210.0, 22.0, 56.0);
            fonts.draw_text(&mut c, "FPT Retail", 212.0, 106.0, 20.0, hex("#FFFFFF"), TextAlign::Left, Some(130.0), false, false);
            fonts.draw_text(&mut c, "NHÀ THUỐC", 346.0, 20.0, 36.0, hex("#FFFFFF"), TextAlign::Left, Some(520.0), true, false);
            fonts.draw_text(&mut c, "LONG CHÂU", 344.0, 62.0, 58.0, hex("#FFFFFF"), TextAlign::Left, Some(540.0), true, false);

            // Prescription bands
            c.fill_rect(0.0, 140.0, 1024.0, 56.0, hex("#1554D1"));
            fonts.draw_text(&mut c, "THUỐC KÊ ĐƠN", 512.0, 152.0, 28.0, hex("#FFFFFF"), TextAlign::Center, Some(960.0), true, false);
            c.fill_rect(0.0, 196.0, 1024.0, 56.0, hex("#0F44AE"));
            fonts.draw_text(&mut c, "DƯỢC MỸ PHẨM · THỰC PHẨM CHỨC NĂNG", 512.0, 208.0, 26.0, hex("#FFFFFF"), TextAlign::Center, Some(960.0), true, false);

            // Counter panel [0, 252, 560, 110]
            c.fill_rect(0.0, 252.0, 560.0, 110.0, hex("#1554D1"));
            c.fill_rect(0.0, 252.0, 560.0, 6.0, hex("#FFFFFF"));
            draw_fpt_tiles(&mut c, 90.0, 270.0, 38.0);
            fonts.draw_text(&mut c, "NHÀ THUỐC LONG CHÂU", 195.0, 290.0, 30.0, hex("#FFFFFF"), TextAlign::Left, Some(340.0), true, false);

            // Posters A & B
            c.fill_rect(566.0, 258.0, 138.0, 180.0, hex("#FFFFFF"));
            c.fill_rect(566.0, 258.0, 138.0, 88.0, hex("#1554D1"));
            fonts.draw_text(&mut c, "MUA THUỐC", 635.0, 274.0, 16.0, hex("#FFFFFF"), TextAlign::Center, Some(128.0), true, false);
            fonts.draw_text(&mut c, "ONLINE", 635.0, 296.0, 16.0, hex("#FFFFFF"), TextAlign::Center, Some(128.0), true, false);
            fonts.draw_text(&mut c, "1800 6928", 635.0, 408.0, 18.0, hex("#1554D1"), TextAlign::Center, None, true, false);

            c.fill_rect(716.0, 258.0, 138.0, 180.0, hex("#FFFFFF"));
            c.round_rect(749.0, 276.0, 72.0, 72.0, 16.0, hex("#1554D1"));
            draw_fpt_tiles(&mut c, 760.0, 292.0, 26.0);
            fonts.draw_text(&mut c, "Long Châu", 785.0, 366.0, 17.0, hex("#1E2125"), TextAlign::Center, Some(126.0), true, false);
            fonts.draw_text(&mut c, "Chuyên gia thuốc", 785.0, 392.0, 13.0, hex("#1554D1"), TextAlign::Center, Some(126.0), true, false);

            // GPP license plate [860, 252, 164, 120] & hotline [0, 362, 560, 60]
            c.fill_rect(864.0, 256.0, 156.0, 112.0, hex("#FFFFFF"));
            c.stroke_rect(868.0, 260.0, 148.0, 104.0, 5.0, hex("#1554D1"));
            fonts.draw_text(&mut c, "GPP", 942.0, 272.0, 28.0, hex("#1554D1"), TextAlign::Center, None, true, false);
            fonts.draw_text(&mut c, "NHÀ THUỐC ĐẠT CHUẨN", 942.0, 308.0, 11.0, hex("#1E2125"), TextAlign::Center, Some(138.0), true, false);
            fonts.draw_text(&mut c, "MỞ CỬA 6:00 - 22:00", 942.0, 334.0, 14.0, hex("#1554D1"), TextAlign::Center, Some(138.0), true, false);
            c.fill_rect(0.0, 362.0, 560.0, 60.0, hex("#FFFFFF"));
            fonts.draw_text(&mut c, "Tổng đài miễn phí 1800 6928", 280.0, 378.0, 24.0, hex("#1554D1"), TextAlign::Center, Some(520.0), true, false);
        }
        VnShopBrand::CircleK
        | VnShopBrand::Gs25
        | VnShopBrand::SevenEleven
        | VnShopBrand::Ministop
        | VnShopBrand::WinMartPlus
        | VnShopBrand::BachHoaXanh => {
            paint_convenience_cell(&mut c, brand, brands.as_deref_mut(), fonts);
        }
    }

    let cell = c.into_surface();
    let fascia = crop_surface(&cell, 0, 0, 1024, 140);
    ShopBrandTextures { cell, fascia }
}

fn paint_convenience_cell(
    c: &mut Canvas2d,
    brand: VnShopBrand,
    brands: Option<&mut BrandRegistry>,
    fonts: &mut FontEngine,
) {
    struct ConvSpec {
        name: &'static str,
        logo: &'static str,
        face: &'static str,
        stripes: &'static [&'static str],
        accent: &'static str,
        fg: &'static str,
        hours: &'static str,
        promo_a: (&'static str, &'static str, &'static str, &'static str),
        promo_b: (&'static str, &'static str, &'static str, &'static str),
        menu_title: &'static str,
        menu_rows: [(&'static str, &'static str); 4],
    }
    let s = match brand {
        VnShopBrand::CircleK => ConvSpec {
            name: "Circle K",
            logo: "circle-k.svg",
            face: "#FFFFFF",
            stripes: &["#E21F26", "#F39C1F"],
            accent: "#E21F26",
            fg: "#E21F26",
            hours: "24/7",
            promo_a: ("MÌ LY", "+ TRÀ ĐÀO", "25K", "#E21F26"),
            promo_b: ("XÚC XÍCH", "NƯỚNG", "15K", "#F39C1F"),
            menu_title: "MÓN NÓNG",
            menu_rows: [("Mì ly", "12K"), ("Xúc xích nướng", "15K"), ("Bánh bao", "15K"), ("Trà đào", "20K")],
        },
        VnShopBrand::Gs25 => ConvSpec {
            name: "GS25",
            logo: "gs25.svg",
            face: "#FFFFFF",
            stripes: &["#0068B7", "#2BB8E6"],
            accent: "#0068B7",
            fg: "#0068B7",
            hours: "24/7",
            promo_a: ("TOKBOKKI", "CHẢ CÁ", "35K", "#C8261B"),
            promo_b: ("MÌ HÀN", "NẤU MÁY", "29K", "#0068B7"),
            menu_title: "MÓN HÀN",
            menu_rows: [("Tokbokki chả cá", "35K"), ("Chả cá xiên", "12K"), ("Mì Hàn nấu máy", "29K"), ("Kimbap", "25K")],
        },
        VnShopBrand::SevenEleven => ConvSpec {
            name: "7-Eleven",
            logo: "7-eleven.svg",
            face: "#FFFFFF",
            stripes: &["#F58220", "#008163", "#EE2526"],
            accent: "#008163",
            fg: "#008163",
            hours: "24/7",
            promo_a: ("ONIGIRI", "CƠM NẮM", "17K", "#008163"),
            promo_b: ("BÁNH BAO", "NÓNG HỔI", "19K", "#F58220"),
            menu_title: "MÓN NGON",
            menu_rows: [("Cơm hộp", "35K"), ("Onigiri", "17K"), ("Bánh bao", "19K"), ("Cà phê", "20K")],
        },
        VnShopBrand::Ministop => ConvSpec {
            name: "MINISTOP",
            logo: "ministop.svg",
            face: "#003894",
            stripes: &["#FFD200", "#E60012"],
            accent: "#003894",
            fg: "#FFFFFF",
            hours: "24/7",
            promo_a: ("KEM TƯƠI", "SOFT SERVE", "10K", "#003894"),
            promo_b: ("GÀ RÁN", "GIÒN TAN", "25K", "#E60012"),
            menu_title: "MÓN NGON",
            menu_rows: [("Kem tươi ốc quế", "10K"), ("Gà rán giòn", "25K"), ("Cơm nắm tam giác", "18K"), ("Cà phê sữa đá", "22K")],
        },
        VnShopBrand::WinMartPlus => ConvSpec {
            name: "WinMart+",
            logo: "winmart.png",
            face: "#FFFFFF",
            stripes: &["#E21B2A"],
            accent: "#E21B2A",
            fg: "#E21B2A",
            hours: "6:00 – 22:00",
            promo_a: ("GIÁ TỐT", "MỖI NGÀY", "-20%", "#E21B2A"),
            promo_b: ("RAU CỦ", "TƯƠI MỚI", "9K", "#2E9E4A"),
            menu_title: "GIÁ HÔM NAY",
            menu_rows: [("Trứng gà (10)", "32K"), ("Sữa tươi 1L", "32K"), ("Rau muống", "12K"), ("Gạo 5kg", "120K")],
        },
        _ => ConvSpec {
            name: "Bách Hóa Xanh",
            logo: "bach-hoa-xanh.png",
            face: "#008C44",
            stripes: &["#FFE600", "#008C44"],
            accent: "#008C44",
            fg: "#FFFFFF",
            hours: "6:30 – 21:30",
            promo_a: ("RAU TƯƠI", "MỖI NGÀY", "9K", "#008C44"),
            promo_b: ("THỊT CÁ", "TƯƠI SỐNG", "-15%", "#E8A100"),
            menu_title: "GIÁ HÔM NAY",
            menu_rows: [("Thịt heo (kg)", "135K"), ("Cá basa (kg)", "70K"), ("Rau cải", "10K"), ("Trứng gà (10)", "30K")],
        },
    };

    c.fill_rect(0.0, 0.0, 1024.0, 140.0, hex(s.face));
    let n = s.stripes.len();
    for (k, sh) in s.stripes.iter().enumerate() {
        c.fill_rect(0.0, 118.0 + (k as f32 * 22.0 / n as f32), 1024.0, 22.0 / n as f32 + 0.5, hex(sh));
    }
    if let Some(br) = brands
        && let Ok(logo) = br.load_brand_rgba(s.logo, 260, 100)
    {
        let lx = 36;
        let ly = ((116 - logo.height as i32) / 2).max(6);
        c.blit_rgba(&logo, lx, ly, logo.width, logo.height);
        fonts.draw_text(c, s.name, 330.0, 24.0, 54.0, hex(s.fg), TextAlign::Left, Some(640.0), true, false);
        fonts.draw_text(c, s.hours, 330.0, 84.0, 22.0, hex(s.fg), TextAlign::Left, Some(300.0), true, false);
    } else {
        fonts.draw_text(c, s.name, 512.0, 20.0, 60.0, hex(s.fg), TextAlign::Center, Some(920.0), true, false);
        fonts.draw_text(c, s.hours, 512.0, 84.0, 22.0, hex(s.fg), TextAlign::Center, Some(400.0), true, false);
    }

    // Poster A [0,140,200,290] & B [200,140,200,290]
    for (px, (a, b, price, col)) in [(0.0, s.promo_a), (200.0, s.promo_b)] {
        c.fill_rect(px + 8.0, 148.0, 184.0, 274.0, hex("#FFFFFF"));
        c.fill_rect(px + 14.0, 154.0, 172.0, 145.0, hex(col));
        fonts.draw_text(c, a, px + 100.0, 178.0, 28.0, hex("#FFFFFF"), TextAlign::Center, Some(160.0), true, false);
        fonts.draw_text(c, b, px + 100.0, 224.0, 20.0, hex("#FFFFFF"), TextAlign::Center, Some(160.0), true, false);
        fonts.draw_text(c, price, px + 100.0, 330.0, 48.0, hex(col), TextAlign::Center, Some(164.0), true, false);
        c.fill_circle(px + 164.0, 302.0, 24.0, hex("#FFD400"));
        fonts.draw_text(c, "MỚI", px + 164.0, 294.0, 14.0, hex("#C8261B"), TextAlign::Center, None, true, false);
    }

    // Menu board [400, 140, 420, 200]
    c.fill_rect(400.0, 140.0, 420.0, 200.0, hex("#20252D"));
    c.fill_rect(400.0, 140.0, 420.0, 44.0, hex(s.accent));
    fonts.draw_text(c, s.menu_title, 418.0, 150.0, 26.0, hex("#FFFFFF"), TextAlign::Left, Some(380.0), true, false);
    for (k, (item, price)) in s.menu_rows.iter().enumerate() {
        let ry = 198.0 + k as f32 * 33.0;
        fonts.draw_text(c, item, 418.0, ry, 20.0, hex("#E9EDF2"), TextAlign::Left, Some(275.0), true, false);
        fonts.draw_text(c, price, 802.0, ry, 20.0, hex("#FFD400"), TextAlign::Right, None, true, false);
    }

    // Counter panel [400, 340, 420, 90]
    c.fill_rect(400.0, 340.0, 420.0, 90.0, hex(s.accent));
    c.fill_rect(516.0, 348.0, 188.0, 74.0, hex(s.face));
    fonts.draw_text(c, s.name, 610.0, 368.0, 32.0, hex(s.fg), TextAlign::Center, Some(176.0), true, false);

    // Door sticker [820, 140, 204, 204] & QR stand [830, 346, 84, 84]
    c.round_rect(830.0, 150.0, 184.0, 184.0, 18.0, hex_rgba("#FFFFFF", 240));
    fonts.draw_text(c, s.name, 922.0, 174.0, 22.0, hex(s.accent), TextAlign::Center, Some(156.0), true, false);
    fonts.draw_text(c, "MỞ CỬA", 922.0, 222.0, 18.0, hex("#1C1F24"), TextAlign::Center, None, true, false);
    fonts.draw_text(c, s.hours, 922.0, 258.0, if s.hours == "24/7" { 38.0 } else { 24.0 }, hex(s.accent), TextAlign::Center, Some(166.0), true, false);
    let _ = draw_qr_block(c, 830.0, 346.0, 84.0, &format!("https://agents-station.local/shop/{}", brand.chain_id()));

    // Back wall brand band [0, 432, 1024, 80]
    c.fill_rect(0.0, 432.0, 1024.0, 80.0, hex(s.face));
    for (k, sh) in s.stripes.iter().enumerate() {
        c.fill_rect(0.0, 496.0 + (k as f32 * 16.0 / n as f32), 1024.0, 16.0 / n as f32 + 0.5, hex(sh));
    }
    for k in 0..3 {
        fonts.draw_text(c, s.name, 170.0 + k as f32 * 340.0, 452.0, 32.0, hex(s.fg), TextAlign::Center, Some(280.0), true, false);
    }
}

fn draw_glass_over(c: &mut Canvas2d, x: f32, y: f32, w: f32, h: f32, frame_hex: &str) {
    for a in [0.0_f32, 0.38, 0.84] {
        c.fill_polygon(
            &[
                (x + w * (a + 0.02), y + h),
                (x + w * (a + 0.09), y),
                (x + w * (a + 0.14), y),
                (x + w * (a + 0.07), y + h),
            ],
            [255, 255, 255, 20],
        );
    }
    let fc = hex(frame_hex);
    for f in [0.0, 0.167, 0.376, 0.624, 0.833, 1.0] {
        c.fill_rect(x + w * f - 5.0, y, 10.0, h, fc);
    }
    c.fill_rect(x + w * 0.376, y + h * 0.1, w * 0.248, 7.0, fc);
    c.fill_rect(x, y + h - 12.0, w, 12.0, fc);
}

fn draw_shutter_front(c: &mut Canvas2d, x: f32, y: f32, w: f32, h: f32) {
    let slats = (h / 10.0).ceil() as u32;
    for k in 0..slats {
        c.fill_rect(
            x,
            y + k as f32 * 10.0,
            w,
            10.0,
            if k % 2 == 1 { hex("#8E949C") } else { hex("#A3A9B1") },
        );
    }
    c.fill_rect(x, y, w, h, [10, 12, 16, 120]);
}

/// Paints a distant regional eatery signboard + illustrated shopfront (`shops.js:116-130, 238-293`), or `ChoThue` shuttered banner.
pub fn draw_distant_eatery_sign(
    kind: RegionalEateryKind,
    fonts: &mut FontEngine,
    dark: bool,
) -> RgbaSurface {
    let mut c = Canvas2d::new(1024, 512);
    let (title, sub, bg, fg, is_seafood, is_rent, menu): (
        &str,
        &str,
        &str,
        &str,
        bool,
        bool,
        &[&str],
    ) = match kind {
        RegionalEateryKind::Pho => ("PHỞ BÒ", "GIA TRUYỀN – TÁI CHÍN NẠM", "#7A1F12", "#FFE7A8", false, false, &["Phở tái", "Phở chín", "Phở tái nạm", "Quẩy"]),
        RegionalEateryKind::BunCha => ("BÚN CHẢ", "HÀ NỘI – NEM CUA BỂ", "#2B4A1E", "#FFE45C", false, false, &["Bún chả", "Nem cua bể", "Bún chả nem", "Trà đá"]),
        RegionalEateryKind::BanhDaCua => ("BÁNH ĐA CUA", "ĐẶC SẢN HẢI PHÒNG", "#A0281C", "#FFE45C", false, false, &["Bánh đa cua", "Chả lá lốt", "Bánh mì cay", "Nem cua bể"]),
        RegionalEateryKind::HaiSan => ("HẢI SẢN", "TƯƠI SỐNG MỖI NGÀY", "#0B4F8A", "#FFE45C", true, false, &[]),
        RegionalEateryKind::MiQuang => ("MÌ QUẢNG", "ĐẶC SẢN QUẢNG NAM – ĐÀ NẴNG", "#B3121E", "#FFD400", false, false, &["Mì Quảng gà", "Mì Quảng tôm thịt", "Mì Quảng cá lóc", "Bánh tráng"]),
        RegionalEateryKind::BanhXeo => ("BÁNH XÈO", "NÓNG GIÒN – RAU RỪNG", "#B8620F", "#FFFFFF", false, false, &["Bánh xèo tôm", "Bánh xèo mực", "Nem lụi", "Bánh khọt"]),
        RegionalEateryKind::BunBo => ("BÚN BÒ HUẾ", "GIÒ HEO – CHẢ CUA", "#B3121E", "#FFFFFF", false, false, &["Bún bò giò", "Bún bò tái", "Bún bò đặc biệt", "Chả cua"]),
        RegionalEateryKind::ComHen => ("CƠM HẾN", "BÚN HẾN – HẾN XÚC BÁNH TRÁNG", "#1F6F3B", "#FFF2A8", false, false, &["Cơm hến", "Bún hến", "Hến xúc bánh tráng", "Chè"]),
        RegionalEateryKind::BunChaCa => ("BÚN CHẢ CÁ", "ĐẶC SẢN NHA TRANG", "#0B4F8A", "#FFFFFF", false, false, &["Bún chả cá", "Bún sứa", "Bánh canh chả cá", "Nem nướng"]),
        RegionalEateryKind::BanhCan => ("BÁNH CĂN", "ĐÀ LẠT", "#7A3B12", "#FFE7A8", false, false, &["Bánh căn trứng", "Bánh căn mực", "Thập cẩm", "Xíu mại"]),
        RegionalEateryKind::SuaDau => ("SỮA ĐẬU NÀNH", "NÓNG – BÁNH NGỌT", "#2F6B3A", "#FFFFFF", false, false, &["Sữa đậu nành", "Sữa bắp", "Đậu xanh", "Bánh bông lan"]),
        RegionalEateryKind::HuTieu => ("HỦ TIẾU", "CÁI RĂNG – CẦN THƠ", "#B3121E", "#FFFFFF", false, false, &["Hủ tiếu nam vang", "Hủ tiếu khô", "Hủ tiếu bò kho", "Bánh lọt"]),
        RegionalEateryKind::LauMam => ("LẨU MẮM", "MIỀN TÂY", "#5C2E7E", "#FFE45C", false, false, &["Lẩu mắm", "Cá linh kho", "Bông điên điển", "Rau đồng"]),
        RegionalEateryKind::ChoThue => ("CHO THUÊ", "MẶT BẰNG KINH DOANH", "#3B4048", "#FFFFFF", false, true, &[]),
    };

    if is_rent {
        c.fill_rect(0.0, 0.0, 1024.0, 140.0, hex("#3B4048"));
        for k in 0..6 {
            c.fill_rect(40.0 + k as f32 * 160.0, 30.0, 90.0, 80.0, [255, 255, 255, 20]);
        }
        draw_shutter_front(&mut c, 0.0, 140.0, 1024.0, 372.0);
        c.fill_rect(225.0, 252.0, 574.0, 112.0, hex("#FFFFFF"));
        fonts.draw_text(&mut c, "CHO THUÊ", 512.0, 260.0, 52.0, hex("#C8261B"), TextAlign::Center, Some(540.0), true, false);
        fonts.draw_text(&mut c, "MẶT BẰNG KINH DOANH", 512.0, 322.0, 22.0, hex("#1C1F24"), TextAlign::Center, Some(540.0), true, false);
        return c.into_surface();
    }

    // Fascia signboard [0, 0, 1024, 140]
    c.fill_rect(0.0, 0.0, 1024.0, 140.0, hex(bg));
    c.stroke_rect(8.0, 8.0, 1008.0, 124.0, 4.0, hex_rgba("#FFFFFF", 180));
    fonts.draw_text(&mut c, title, 512.0, 18.0, 62.0, hex(fg), TextAlign::Center, Some(940.0), true, false);
    fonts.draw_text(&mut c, sub, 512.0, 94.0, 21.0, hex("#FFFFFF"), TextAlign::Center, Some(920.0), true, false);
    if dark {
        c.fill_rect(0.0, 0.0, 1024.0, 140.0, [8, 10, 14, 158]);
        draw_shutter_front(&mut c, 0.0, 140.0, 1024.0, 372.0);
        return c.into_surface();
    }

    // Open-front illustrated eatery interior [0, 140, 1024, 372]
    let y0 = 140.0_f32;
    let h = 372.0_f32;
    c.fill_rect(0.0, y0, 1024.0, h, hex("#F3E3C4"));
    c.fill_rect(0.0, y0 + h * 0.42, 1024.0, h * 0.42, hex("#F6F4EE"));
    c.fill_rect(0.0, y0 + h * 0.84, 1024.0, h * 0.16, hex("#B9A88C"));
    c.fill_rect(0.0, y0, 1024.0, 30.0, hex("#6E7681"));
    for fx in [307.0_f32, 717.0] {
        c.fill_rect(fx - 50.0, y0 + 40.0, 100.0, 6.0, hex("#FFFFFF"));
    }
    if is_seafood {
        let sea_cols = ["#D9532B", "#E8742A", "#7A8AA0", "#C23B22"];
        for t in 0..3 {
            let tx = 30.0 + t as f32 * 194.0;
            c.fill_rect(tx, y0 + 112.0, 174.0, 156.0, hex("#5FB6E6"));
            c.fill_rect(tx, y0 + 112.0, 174.0, 24.0, hex("#9FD8F5"));
            for k in 0..6 {
                c.fill_ellipse(tx + 24.0 + (k % 3) as f32 * 48.0, y0 + 170.0 + (k / 3) as f32 * 48.0, 11.0, 7.0, hex(sea_cols[k % 4]));
            }
            c.stroke_rect(tx, y0 + 112.0, 174.0, 156.0, 4.0, hex("#3A3F47"));
            c.fill_rect(tx, y0 + 268.0, 174.0, 44.0, hex("#3A3F47"));
        }
    } else {
        c.fill_rect(30.0, y0 + 194.0, 246.0, 118.0, hex("#9AA2AD"));
        c.fill_circle(92.0, y0 + 186.0, 32.0, hex("#C9CED6"));
        c.round_rect(174.0, y0 + 126.0, 52.0, 68.0, 8.0, hex("#FFFFFF"));
        c.fill_circle(200.0, y0 + 110.0, 17.0, hex("#EDC4A2"));
        c.fill_rect(307.0, y0 + 62.0, 286.0, 86.0, hex("#2B2F36"));
        for (k, item) in menu.iter().enumerate() {
            fonts.draw_text(&mut c, item, 322.0, y0 + 68.0 + k as f32 * 19.0, 15.0, hex("#FFE7A8"), TextAlign::Left, Some(256.0), true, false);
        }
    }
    // Stainless tables, low plastic stools & fridge
    c.fill_rect(922.0, y0 + 112.0, 82.0, 200.0, hex("#E9EEF2"));
    let table_fracs: &[f32] = if is_seafood { &[0.62, 0.76] } else { &[0.40, 0.58, 0.76] };
    for tf in table_fracs {
        let tx = 1024.0 * *tf;
        c.fill_rect(tx, y0 + 246.0, 122.0, 13.0, hex("#C9CED6"));
        c.fill_rect(tx + 56.0, y0 + 258.0, 6.0, 54.0, hex("#9AA2AD"));
        c.fill_rect(tx - 24.0, y0 + 278.0, 34.0, 34.0, hex("#D62F2F"));
        c.fill_rect(tx + 114.0, y0 + 278.0, 34.0, 34.0, hex("#2E6FD1"));
    }
    c.into_surface()
}

fn draw_2d_figure(c: &mut Canvas2d, cx: f32, cy: f32, r: f32, shirt_hex: &str) {
    c.round_rect(cx - r * 1.15, cy + r * 0.85, r * 2.3, r * 3.1, r * 0.6, hex(shirt_hex));
    c.fill_circle(cx, cy, r, hex("#EDC4A2"));
    c.fill_ellipse(cx, cy - r * 0.48, r * 1.02, r * 0.58, hex("#241E1A"));
}

/// Paints a distant non-walk-in retail chain front (`farFront` in `shops.js:295-336`),
/// rendering an authentic 2D interior storefront scene behind glass (NEVER raw-blitting the UV decal sheet).
pub fn draw_painted_chain_front(
    brand: VnShopBrand,
    brands: Option<&mut BrandRegistry>,
    fonts: &mut FontEngine,
    today: NaiveDate,
    dark: bool,
) -> RgbaSurface {
    let tex = draw_brand_pack(brand, brands, fonts, today);
    let mut c = Canvas2d::new(1024, 512);
    c.blit_rgba(&tex.fascia, 0, 0, 1024, 140);
    if dark {
        c.fill_rect(0.0, 0.0, 1024.0, 140.0, [8, 10, 14, 158]);
        draw_shutter_front(&mut c, 0.0, 140.0, 1024.0, 372.0);
        return c.into_surface();
    }
    let y0 = 140.0_f32;
    let h = 372.0_f32;
    let w = 1024.0_f32;
    let (accent, shirt, is_cafe) = match brand {
        VnShopBrand::Mixue => ("#E50914", "#1E1E1E", true),
        VnShopBrand::Highlands => ("#9B1C21", "#9B1C21", true),
        VnShopBrand::PhucLong => ("#006F3C", "#0B5E36", true),
        VnShopBrand::Katinat => ("#1A2B4C", "#22314F", true),
        VnShopBrand::CongCaPhe => ("#56663A", "#5B6B3A", true),
        VnShopBrand::Tgdd => ("#FFD400", "#141414", false),
        VnShopBrand::DienMayXanh => ("#00AEEF", "#FFF200", false),
        VnShopBrand::LongChau => ("#1554D1", "#F3F6FA", false),
        VnShopBrand::CircleK => ("#E21F26", "#D7262E", false),
        VnShopBrand::Gs25 => ("#0068B7", "#1F5FA8", false),
        VnShopBrand::SevenEleven => ("#008163", "#0E7A5C", false),
        VnShopBrand::Ministop => ("#003894", "#003894", false),
        VnShopBrand::WinMartPlus => ("#E21B2A", "#D21F2C", false),
        VnShopBrand::BachHoaXanh => ("#008C44", "#0B8A43", false),
    };
    if is_cafe {
        // Warm cafe interior (`shops.js:316-324`): plaster wall, timber floor, counter, barista, seated guests
        c.fill_rect(0.0, y0, w, h, hex(if brand == VnShopBrand::CongCaPhe { "#667448" } else { "#F1E6D6" }));
        c.fill_rect(0.0, y0 + h * 0.82, w, h * 0.18, hex("#B9A88C"));
        for lx in [190.0_f32, 460.0, 760.0] {
            c.fill_rect(lx - 2.0, y0, 4.0, 46.0, hex("#2B2F36"));
            c.fill_circle(lx, y0 + 54.0, 16.0, hex("#FFE8B0"));
        }
        c.fill_rect(w * 0.50, y0 + h * 0.56, w * 0.48, h * 0.26, hex(accent));
        c.fill_rect(w * 0.50, y0 + h * 0.54, w * 0.48, 12.0, hex("#E6DDD0"));
        draw_2d_figure(&mut c, w * 0.78, y0 + h * 0.40, 18.0, shirt);
        c.fill_rect(w * 0.08, y0 + h * 0.68, w * 0.30, 12.0, hex("#7A4B2E"));
        for (fx, col) in [(0.12_f32, "#DCE6F2"), (0.24, "#F7D774"), (0.35, "#2A2D33")] {
            draw_2d_figure(&mut c, w * fx, y0 + h * 0.55, 16.0, col);
        }
    } else {
        // Bright retail / convenience store interior (`shops.js:295-315`): fluorescent tubes, stocked drinks fridge, shelves, till, cashier
        c.fill_rect(0.0, y0, w, h, hex("#EEF1F5"));
        c.fill_rect(0.0, y0 + h * 0.82, w, h * 0.18, hex("#D2D7DE"));
        for lx in [140.0_f32, 440.0, 740.0] {
            c.fill_rect(lx, y0 + 18.0, 130.0, 10.0, hex("#FFFFFF"));
        }
        // Back wall stocked drinks fridges (left half)
        let drinks = ["#E41E2B", "#1C4FA0", "#F7C600", "#2E9E4A", "#0B7FC2", "#FF9F1C"];
        for k in 0..4 {
            let fx = 36.0 + k as f32 * 138.0;
            c.fill_rect(fx, y0 + 62.0, 124.0, 224.0, hex("#DCECF6"));
            c.stroke_rect(fx, y0 + 62.0, 124.0, 224.0, 5.0, hex("#7A8490"));
            for row in 0..4 {
                let sy = y0 + 104.0 + row as f32 * 44.0;
                c.fill_rect(fx + 6.0, sy, 112.0, 4.0, hex("#9AA4B0"));
                for b in 0..5 {
                    c.fill_rect(
                        fx + 12.0 + b as f32 * 21.0,
                        sy - 24.0,
                        14.0,
                        24.0,
                        hex(drinks[(k + row * 2 + b) % drinks.len()]),
                    );
                }
            }
        }
        // Right-side checkout till + cashier + browsing customer
        c.fill_rect(w * 0.63, y0 + h * 0.58, w * 0.33, h * 0.24, hex(accent));
        c.fill_rect(w * 0.63, y0 + h * 0.55, w * 0.33, 12.0, hex("#FFFFFF"));
        c.fill_rect(w * 0.68, y0 + h * 0.43, 62.0, 44.0, hex("#232830"));
        draw_2d_figure(&mut c, w * 0.82, y0 + h * 0.41, 18.0, shirt);
        draw_2d_figure(&mut c, w * 0.46, y0 + h * 0.48, 17.0, "#3E8EDE");
    }
    let frame = if brand == VnShopBrand::CongCaPhe { "#3F4B2A" } else { "#4A515B" };
    draw_glass_over(&mut c, 0.0, 140.0, 1024.0, 372.0, frame);
    c.into_surface()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn test_font_engine() -> FontEngine {
        let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        FontEngine::from_assets_dir(&assets)
    }

    #[test]
    fn all_8_vn_chains_render_distinct_fascia_and_13_regional_eateries_render() {
        let mut fonts = test_font_engine();
        let date = NaiveDate::from_ymd_opt(2026, 11, 27).unwrap();
        let mut brands = BrandRegistry::new(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets"));

        let hero = [
            VnShopBrand::Mixue,
            VnShopBrand::Highlands,
            VnShopBrand::Tgdd,
            VnShopBrand::DienMayXanh,
            VnShopBrand::CongCaPhe,
            VnShopBrand::Katinat,
            VnShopBrand::PhucLong,
            VnShopBrand::LongChau,
        ];
        let packs: Vec<ShopBrandTextures> = hero
            .iter()
            .map(|&b| draw_brand_pack(b, Some(&mut brands), &mut fonts, date))
            .collect();
        for (i, p) in packs.iter().enumerate() {
            assert_eq!((p.cell.width, p.cell.height), (1024, 512));
            assert_eq!((p.fascia.width, p.fascia.height), (1024, 140));
            assert!(p.fascia.non_background_ratio([246, 245, 241, 255]) > 0.5, "hero {i}");
        }
        assert_ne!(packs[2].fascia.data(), packs[7].fascia.data());
        assert_ne!(packs[0].fascia.data(), packs[1].fascia.data());

        // Cong live calendar updates across dates
        let next_day = draw_brand_pack(VnShopBrand::CongCaPhe, Some(&mut brands), &mut fonts, NaiveDate::from_ymd_opt(2026, 12, 1).unwrap());
        assert_ne!(packs[4].cell.data(), next_day.cell.data());

        for kind in [
            RegionalEateryKind::Pho,
            RegionalEateryKind::BunCha,
            RegionalEateryKind::BanhDaCua,
            RegionalEateryKind::HaiSan,
            RegionalEateryKind::MiQuang,
            RegionalEateryKind::BanhXeo,
            RegionalEateryKind::BunBo,
            RegionalEateryKind::ComHen,
            RegionalEateryKind::BunChaCa,
            RegionalEateryKind::BanhCan,
            RegionalEateryKind::SuaDau,
            RegionalEateryKind::HuTieu,
            RegionalEateryKind::LauMam,
            RegionalEateryKind::ChoThue,
        ] {
            let surf = draw_distant_eatery_sign(kind, &mut fonts, false);
            assert_eq!((surf.width, surf.height), (1024, 512));
            assert!(surf.non_background_ratio([0, 0, 0, 0]) > 0.25, "{kind:?} sign empty");
        }
    }
}
