use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{
    Extent3d, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension,
};

pub const IBL_SPECULAR_SIZE: u32 = 64;
pub const IBL_SPECULAR_MIPS: u32 = 7; // 64 -> 32 -> 16 -> 8 -> 4 -> 2 -> 1
pub const IBL_DIFFUSE_SIZE: u32 = 32;
pub const IBL_FACE_COUNT: u32 = 6;
pub const IBL_VRAM_BUDGET_BYTES: usize = 1_572_864; // 1.5 MiB

/// Procedural Studio Day & Night cubemap handles for `EnvironmentMapLight`.
/// Specular maps are `64x64x6` with 7 GGX-convolved mips in LayerMajor order; diffuse maps are `32x32x6` (`~608 KB` total).
#[derive(Resource, Debug, Clone)]
pub struct OfficeIbl {
    pub day_diffuse: Handle<Image>,
    pub day_specular: Handle<Image>,
    pub night_diffuse: Handle<Image>,
    pub night_specular: Handle<Image>,
}

impl OfficeIbl {
    pub fn generate(images: &mut Assets<Image>) -> Self {
        Self {
            day_diffuse: images.add(build_diffuse_cubemap(false)),
            day_specular: images.add(build_ibl_cubemap(false)),
            night_diffuse: images.add(build_diffuse_cubemap(true)),
            night_specular: images.add(build_ibl_cubemap(true)),
        }
    }

    pub fn purge(&self, images: &mut Assets<Image>) {
        images.remove(&self.day_diffuse);
        images.remove(&self.day_specular);
        images.remove(&self.night_diffuse);
        images.remove(&self.night_specular);
    }
}

/// Converts a non-negative `f32` to IEEE-754 binary16 bits (`Rgba16Float`).
/// Maps `NaN` and negative values (including `-Inf`) to `0`, and overflows / `+Inf` to `0x7bff` (`65_504.0`).
fn f32_to_f16(val: f32) -> u16 {
    if !val.is_finite() {
        return if val.is_sign_positive() && val.is_infinite() {
            0x7bff
        } else {
            0
        };
    }
    if val <= 0.0 {
        return 0;
    }
    if val >= 65_504.0 {
        return 0x7bff;
    }
    let bits = val.to_bits();
    let exp = ((bits >> 23) & 0xff) as i32;
    let mant = bits & 0x007f_ffff;
    if exp == 0 {
        return 0;
    }
    let half_exp = exp - 127 + 15;
    if half_exp <= 0 {
        if half_exp < -10 {
            return 0;
        }
        let m = (mant | 0x0080_0000) >> (13 - half_exp);
        return ((m + 1) >> 1) as u16;
    }
    if half_exp >= 31 {
        return 0x7bff; // max finite f16
    }
    let rounded = mant + 0x0000_1000;
    if (rounded & 0x0080_0000) != 0 {
        (((half_exp + 1) as u16) << 10).min(0x7bff)
    } else {
        ((half_exp as u16) << 10) | ((rounded >> 13) as u16)
    }
}

/// Standard WebGPU/Vulkan cubemap face directions (+X, -X, +Y, -Y, +Z, -Z).
fn cube_direction(face: usize, u: f32, v: f32) -> Vec3 {
    let d = match face {
        0 => Vec3::new(1.0, -v, -u),  // +X
        1 => Vec3::new(-1.0, -v, u),  // -X
        2 => Vec3::new(u, 1.0, v),    // +Y
        3 => Vec3::new(u, -1.0, -v),  // -Y
        4 => Vec3::new(u, -v, 1.0),   // +Z
        _ => Vec3::new(-u, -v, -1.0), // -Z
    };
    d.normalize()
}

fn srgb_u8(r: u8, g: u8, b: u8) -> Vec3 {
    let to_lin = |c: u8| {
        let s = c as f32 / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    Vec3::new(to_lin(r), to_lin(g), to_lin(b))
}

fn softbox_lobe(dir: Vec3, center: Vec3, power: f32, gain: f32) -> f32 {
    dir.dot(center.normalize()).max(0.0).powf(power) * gain
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

/// Smooth day studio hemisphere wrap diffuse (`#FFF4DC` ceiling to `#A9B98A` ground).
fn sample_day_diffuse(dir: Vec3) -> Vec3 {
    let up = (dir.y * 0.5 + 0.5).clamp(0.0, 1.0);
    let sky = srgb_u8(0xFF, 0xF4, 0xDC) * 1.12;
    let ground = srgb_u8(0xA9, 0xB9, 0x8A) * 0.92;
    let sun_side = softbox_lobe(dir, Vec3::new(0.6, 0.7, 0.45), 1.8, 0.18);
    ground.lerp(sky, up) + Vec3::new(1.0, 0.95, 0.86) * sun_side
}

/// Roughness-convolved day studio specular radiance (`roughness` in `[0, 1]`).
fn sample_day_specular_rough(dir: Vec3, roughness: f32) -> Vec3 {
    let diffuse_avg = sample_day_diffuse(dir);
    let widen = |base_pow: f32| lerp(base_pow, 1.15, roughness.sqrt());
    // Energy conservation gently softens narrow peak highlights as GGX lobe widens.
    let peak_damp = lerp(1.0, 0.10, roughness.clamp(0.0, 1.0));
    let mut sharp = diffuse_avg * 0.82;
    sharp += Vec3::new(1.0, 0.98, 0.94) * softbox_lobe(dir, Vec3::Y, widen(16.0), 1.45 * peak_damp);
    sharp += Vec3::new(1.0, 0.97, 0.92)
        * softbox_lobe(dir, Vec3::new(-0.85, 0.42, 0.32), widen(16.0), 0.90 * peak_damp);
    sharp += Vec3::new(0.95, 0.97, 1.0)
        * softbox_lobe(dir, Vec3::new(-0.82, 0.50, -0.35), widen(16.0), 0.78 * peak_damp);
    sharp += Vec3::new(0.98, 0.96, 0.93)
        * softbox_lobe(dir, Vec3::new(0.88, 0.45, -0.12), widen(14.0), 0.58 * peak_damp);
    sharp += Vec3::new(1.0, 0.97, 0.92)
        * softbox_lobe(dir, Vec3::new(0.0, 0.48, 0.88), widen(14.0), 0.78 * peak_damp);
    sharp += Vec3::new(0.92, 0.96, 1.0)
        * softbox_lobe(dir, Vec3::new(0.22, 0.60, -0.78), widen(16.0), 0.52 * peak_damp);

    let spherical_mean = Vec3::new(0.84, 0.82, 0.77);
    let rough_mix = (roughness.sqrt() * 0.96).clamp(0.0, 0.98);
    let iso_sheen = diffuse_avg.lerp(spherical_mean, (roughness.sqrt() * 0.92).clamp(0.0, 0.95))
        * 0.90
        + Vec3::splat(0.12);
    sharp.lerp(iso_sheen, rough_mix)
}

/// Smooth box-rect coverage in [0, 1] for crisp-yet-antialiased night panels.
fn rect_coverage(x: f32, y: f32, half_w: f32, half_h: f32, feather: f32) -> f32 {
    let dx = (half_w - x.abs()) / feather;
    let dy = (half_h - y.abs()) / feather;
    dx.clamp(0.0, 1.0) * dy.clamp(0.0, 1.0)
}

/// Night specular cubemap matching `renderer.js:85-93` with roughness-convolved blurring for high mips.
fn sample_night_specular_rough(dir: Vec3, roughness: f32) -> Vec3 {
    let feather = lerp(0.65, 5.5, roughness * roughness);
    let gain = lerp(1.0, 0.25, roughness);
    let mut col = Vec3::new(0.035, 0.05, 0.11);
    if dir.y > 0.05 {
        let t = 5.5 / dir.y;
        let cov = rect_coverage(dir.x * t, dir.z * t, 2.5, 1.5, feather);
        col += Vec3::new(1.5, 1.0, 0.5) * (cov * gain);
    }
    if dir.z < -0.05 {
        let t = -5.8 / dir.z;
        let cov = rect_coverage(dir.x * t, dir.y * t - 2.0, 2.0, 1.5, feather);
        col += Vec3::new(0.25, 0.35, 0.7) * (cov * gain);
    }
    col.lerp(sample_night_diffuse(dir), (roughness * roughness * 0.85).clamp(0.0, 0.85))
}

/// Smooth night hemisphere diffuse irradiance (`#8FA3D9` sky to `#2E3654` ground bounce + ceiling/window).
fn sample_night_diffuse(dir: Vec3) -> Vec3 {
    let up = (dir.y * 0.5 + 0.5).clamp(0.0, 1.0);
    let sky = srgb_u8(0x8F, 0xA3, 0xD9) * 0.24;
    let ground = srgb_u8(0x2E, 0x36, 0x54) * 0.68;
    let warm_ceil = Vec3::new(0.36, 0.24, 0.12) * softbox_lobe(dir, Vec3::Y, 1.6, 0.9);
    let cool_win =
        Vec3::new(0.09, 0.13, 0.25) * softbox_lobe(dir, Vec3::new(0.0, 0.32, -0.95), 2.0, 0.9);
    ground.lerp(sky, up) + warm_ceil + cool_win
}

/// Builds a 7-mip (`64 -> 1`) GGX roughness-convolved `Rgba16Float` cubemap in Bevy/wgpu `LayerMajor` order.
pub fn build_ibl_cubemap(is_night: bool) -> Image {
    let base = IBL_SPECULAR_SIZE as usize;
    let mips = IBL_SPECULAR_MIPS as usize;
    let face_bytes: usize = (0..mips)
        .map(|m| {
            let s = (base >> m).max(1);
            s * s * 8
        })
        .sum();
    let mut bytes = Vec::with_capacity(face_bytes * (IBL_FACE_COUNT as usize));
    let one_f16 = f32_to_f16(1.0).to_le_bytes();

    // wgpu default TextureDataOrder::LayerMajor: Layer0Mip0..Layer0Mip6, Layer1Mip0..Layer1Mip6, ...
    for face in 0..(IBL_FACE_COUNT as usize) {
        for mip in 0..mips {
            let size = (base >> mip).max(1);
            let roughness = mip as f32 / (mips - 1) as f32;
            for y in 0..size {
                let v = ((y as f32 + 0.5) / size as f32) * 2.0 - 1.0;
                for x in 0..size {
                    let u = ((x as f32 + 0.5) / size as f32) * 2.0 - 1.0;
                    let dir = cube_direction(face, u, v);
                    let rgb = if is_night {
                        sample_night_specular_rough(dir, roughness)
                    } else {
                        sample_day_specular_rough(dir, roughness)
                    };
                    bytes.extend_from_slice(&f32_to_f16(rgb.x).to_le_bytes());
                    bytes.extend_from_slice(&f32_to_f16(rgb.y).to_le_bytes());
                    bytes.extend_from_slice(&f32_to_f16(rgb.z).to_le_bytes());
                    bytes.extend_from_slice(&one_f16);
                }
            }
        }
    }

    let mut img = Image::new_uninit(
        Extent3d {
            width: IBL_SPECULAR_SIZE,
            height: IBL_SPECULAR_SIZE,
            depth_or_array_layers: IBL_FACE_COUNT,
        },
        TextureDimension::D2,
        TextureFormat::Rgba16Float,
        RenderAssetUsages::RENDER_WORLD,
    );
    img.texture_descriptor.mip_level_count = IBL_SPECULAR_MIPS;
    img.data = Some(bytes);
    img.sampler = ImageSampler::linear();
    img.texture_view_descriptor = Some(TextureViewDescriptor {
        dimension: Some(TextureViewDimension::Cube),
        ..default()
    });
    img
}

/// Builds a `32x32x6` single-mip smooth hemisphere-wrap diffuse irradiance cubemap (`Rgba16Float`).
pub fn build_diffuse_cubemap(is_night: bool) -> Image {
    let size = IBL_DIFFUSE_SIZE as usize;
    let total_bytes = size * size * (IBL_FACE_COUNT as usize) * 8;
    let mut bytes = Vec::with_capacity(total_bytes);
    let one_f16 = f32_to_f16(1.0).to_le_bytes();

    for face in 0..(IBL_FACE_COUNT as usize) {
        for y in 0..size {
            let v = ((y as f32 + 0.5) / size as f32) * 2.0 - 1.0;
            for x in 0..size {
                let u = ((x as f32 + 0.5) / size as f32) * 2.0 - 1.0;
                let dir = cube_direction(face, u, v);
                let rgb = if is_night {
                    sample_night_diffuse(dir)
                } else {
                    sample_day_diffuse(dir)
                };
                bytes.extend_from_slice(&f32_to_f16(rgb.x).to_le_bytes());
                bytes.extend_from_slice(&f32_to_f16(rgb.y).to_le_bytes());
                bytes.extend_from_slice(&f32_to_f16(rgb.z).to_le_bytes());
                bytes.extend_from_slice(&one_f16);
            }
        }
    }

    let mut img = Image::new(
        Extent3d {
            width: IBL_DIFFUSE_SIZE,
            height: IBL_DIFFUSE_SIZE,
            depth_or_array_layers: IBL_FACE_COUNT,
        },
        TextureDimension::D2,
        bytes,
        TextureFormat::Rgba16Float,
        RenderAssetUsages::RENDER_WORLD,
    );
    img.sampler = ImageSampler::linear();
    img.texture_view_descriptor = Some(TextureViewDescriptor {
        dimension: Some(TextureViewDimension::Cube),
        ..default()
    });
    img
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::asset::RenderAssetUsages;
    use bevy::render::render_resource::{TextureDimension, TextureFormat, TextureViewDimension};

    fn f16_to_f32(bits: u16) -> f32 {
        let sign = ((bits >> 15) & 1) as u32;
        let exp = ((bits >> 10) & 0x1f) as i32;
        let mant = (bits & 0x3ff) as u32;
        let val = if exp == 0 {
            (mant as f32) * 2.0_f32.powi(-24)
        } else if exp == 31 {
            f32::INFINITY
        } else {
            (1.0 + (mant as f32) / 1024.0) * 2.0_f32.powi(exp - 15)
        };
        if sign == 1 { -val } else { val }
    }

    fn face_stride_bytes(img: &Image) -> usize {
        let base_w = img.texture_descriptor.size.width as usize;
        (0..img.texture_descriptor.mip_level_count as usize)
            .map(|m| {
                let s = (base_w >> m).max(1);
                s * s * 8
            })
            .sum()
    }

    fn sample_face_center_rgb(img: &Image, face: usize) -> [f32; 3] {
        let size = img.texture_descriptor.size.width as usize;
        let cx = size / 2;
        let cy = size / 2;
        let px_idx = face * face_stride_bytes(img) + (cy * size + cx) * 8;
        let data = img.data.as_ref().expect("image bytes present before GPU upload");
        let r = f16_to_f32(u16::from_le_bytes([data[px_idx], data[px_idx + 1]]));
        let g = f16_to_f32(u16::from_le_bytes([data[px_idx + 2], data[px_idx + 3]]));
        let b = f16_to_f32(u16::from_le_bytes([data[px_idx + 4], data[px_idx + 5]]));
        [r, g, b]
    }

    fn avg_luma_mip0(img: &Image) -> f32 {
        let data = img.data.as_ref().expect("image bytes present");
        let size = img.texture_descriptor.size.width as usize;
        let px_per_face = size * size;
        let stride = face_stride_bytes(img);
        let mut sum = 0.0_f64;
        for face in 0..6 {
            let start = face * stride;
            for i in 0..px_per_face {
                let off = start + i * 8;
                let r = f16_to_f32(u16::from_le_bytes([data[off], data[off + 1]])) as f64;
                let g = f16_to_f32(u16::from_le_bytes([data[off + 2], data[off + 3]])) as f64;
                let b = f16_to_f32(u16::from_le_bytes([data[off + 4], data[off + 5]])) as f64;
                sum += 0.2126 * r + 0.7152 * g + 0.0722 * b;
            }
        }
        (sum / (px_per_face * 6) as f64) as f32
    }

    fn mip_face_luminance_variance(img: &Image, mip: usize) -> f32 {
        let base_w = img.texture_descriptor.size.width as usize;
        let data = img.data.as_ref().expect("image bytes present");
        let stride = face_stride_bytes(img);
        let mip_offset_in_face: usize = (0..mip)
            .map(|m| {
                let s = (base_w >> m).max(1);
                s * s * 8
            })
            .sum();
        let s = (base_w >> mip).max(1);
        let px_per_face = s * s;
        let mut vals = Vec::with_capacity(px_per_face * 6);
        for face in 0..6 {
            let start = face * stride + mip_offset_in_face;
            for p in 0..px_per_face {
                let off = start + p * 8;
                let r = f16_to_f32(u16::from_le_bytes([data[off], data[off + 1]]));
                let g = f16_to_f32(u16::from_le_bytes([data[off + 2], data[off + 3]]));
                let b = f16_to_f32(u16::from_le_bytes([data[off + 4], data[off + 5]]));
                vals.push(0.2126 * r + 0.7152 * g + 0.0722 * b);
            }
        }
        let mean = vals.iter().sum::<f32>() / vals.len() as f32;
        vals.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>() / vals.len() as f32
    }

    #[test]
    fn f32_to_f16_encodes_zero_negatives_subnormals_normals_clamps_and_nan() {
        assert_eq!(f32_to_f16(0.0), 0x0000);
        assert_eq!(f32_to_f16(-0.0), 0x0000);
        assert_eq!(f32_to_f16(-1.5), 0x0000);
        assert_eq!(f32_to_f16(f32::NEG_INFINITY), 0x0000);
        assert_eq!(f32_to_f16(f32::NAN), 0x0000);
        assert_eq!(f32_to_f16(2.0_f32.powi(-15)), 0x0200);
        assert_eq!(f32_to_f16(2.0_f32.powi(-24)), 0x0001);
        assert_eq!(f32_to_f16(2.0_f32.powi(-25)), 0x0001);
        assert_eq!(f32_to_f16(2.0_f32.powi(-26)), 0x0000);
        assert_eq!(f32_to_f16(0.5), 0x3800);
        assert_eq!(f32_to_f16(1.0), 0x3c00);
        assert_eq!(f32_to_f16(1.5), 0x3e00);
        assert_eq!(f32_to_f16(65_504.0), 0x7bff);
        assert_eq!(f32_to_f16(100_000.0), 0x7bff);
        assert_eq!(f32_to_f16(f32::INFINITY), 0x7bff);
    }

    #[test]
    fn office_ibl_generates_four_rgba16f_cubemaps_under_budget() {
        let mut images = Assets::<Image>::default();
        let ibl = OfficeIbl::generate(&mut images);
        assert_eq!(images.len(), 4);

        let handles = [
            (&ibl.day_diffuse, IBL_DIFFUSE_SIZE, 1u32),
            (&ibl.day_specular, IBL_SPECULAR_SIZE, IBL_SPECULAR_MIPS),
            (&ibl.night_diffuse, IBL_DIFFUSE_SIZE, 1u32),
            (&ibl.night_specular, IBL_SPECULAR_SIZE, IBL_SPECULAR_MIPS),
        ];
        let mut total_bytes = 0usize;
        for (h, expected_size, expected_mips) in handles {
            let img = images.get(h).expect("cubemap handle must exist in Assets<Image>");
            assert_eq!(img.texture_descriptor.size.width, expected_size);
            assert_eq!(img.texture_descriptor.size.height, expected_size);
            assert_eq!(img.texture_descriptor.size.depth_or_array_layers, IBL_FACE_COUNT);
            assert_eq!(img.texture_descriptor.mip_level_count, expected_mips);
            assert_eq!(img.texture_descriptor.dimension, TextureDimension::D2);
            assert_eq!(img.texture_descriptor.format, TextureFormat::Rgba16Float);
            assert_eq!(img.asset_usage, RenderAssetUsages::RENDER_WORLD);
            assert_eq!(
                img.texture_view_descriptor.as_ref().and_then(|d| d.dimension),
                Some(TextureViewDimension::Cube)
            );
            let expected_len = face_stride_bytes(img) * (IBL_FACE_COUNT as usize);
            let len = img.data.as_ref().map(|d| d.len()).unwrap_or(0);
            assert_eq!(len, expected_len);
            total_bytes += len;
        }
        assert!(
            total_bytes <= IBL_VRAM_BUDGET_BYTES,
            "total IBL bytes {total_bytes} exceeded 1.5 MiB budget"
        );
    }

    #[test]
    fn office_ibl_day_and_night_have_distinct_radiance() {
        let mut images = Assets::<Image>::default();
        let ibl = OfficeIbl::generate(&mut images);

        let day_diff = images.get(&ibl.day_diffuse).unwrap();
        let night_diff = images.get(&ibl.night_diffuse).unwrap();
        let night_spec = images.get(&ibl.night_specular).unwrap();

        assert!(
            avg_luma_mip0(day_diff) > avg_luma_mip0(night_diff) * 2.5,
            "day diffuse IBL must be significantly brighter than night diffuse"
        );

        let [cr, cg, cb] = sample_face_center_rgb(night_spec, 2);
        assert!(
            cr > cg && cg > cb,
            "night +Y ceiling must be warm amber, got [{cr}, {cg}, {cb}]"
        );

        let [wr, _wg, wb] = sample_face_center_rgb(night_spec, 5);
        assert!(
            wb > wr,
            "night -Z face must have cool blue radiance, got R={wr}, B={wb}"
        );
    }

    #[test]
    fn office_ibl_purge_removes_all_four_images() {
        let mut images = Assets::<Image>::default();
        let ibl = OfficeIbl::generate(&mut images);
        assert_eq!(images.len(), 4);
        ibl.purge(&mut images);
        assert_eq!(images.len(), 0);
    }

    #[test]
    fn specular_ibl_has_7_convolved_mips_with_decreasing_high_frequency_contrast() {
        let img = build_ibl_cubemap(false);
        assert_eq!(img.texture_descriptor.mip_level_count, 7);
        let c_mip0 = mip_face_luminance_variance(&img, 0);
        let c_mip4 = mip_face_luminance_variance(&img, 4);
        assert!(
            c_mip4 < c_mip0 * 0.25,
            "rough mip 4 ({c_mip4}) must blur softboxes vs mip 0 ({c_mip0})"
        );
    }
}
