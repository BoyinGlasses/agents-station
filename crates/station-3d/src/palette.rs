use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::math::Affine2;
use bevy::prelude::*;
use bevy::render::mesh::{Indices, PrimitiveTopology};
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use station_canvas2d::RgbaSurface;
use std::collections::HashMap;
use std::f32::consts::FRAC_PI_2;

/// Marker for every 3D world entity so layout changes, 2D mode, and Tray minimize
/// can despawn and release the entire 3D scene cleanly.
#[derive(Component, Debug, Clone, Copy)]
pub struct WorldEntity;

/// Shared unit-primitive mesh handles & deduplicated PBR material cache.
/// Keeps 44 desks, walls, furniture, and 22 props down to ~6 GPU meshes and ~60 materials.
#[derive(Resource)]
pub struct WorldPalette {
    pub unit_box: Handle<Mesh>,
    pub unit_rbox: Handle<Mesh>,
    pub unit_cyl: Handle<Mesh>,
    pub unit_sphere: Handle<Mesh>,
    pub unit_rock: Handle<Mesh>,
    pub unit_plane: Handle<Mesh>,
    pub unit_cone: Handle<Mesh>,
    pub unit_torus: Handle<Mesh>,
    pub thin_ring: Handle<Mesh>,
    pub flat_ring: Handle<Mesh>,
    pub desk_top_rounded: Handle<Mesh>,
    pub monitor_rounded: Handle<Mesh>,
    pub cabinet_rounded: Handle<Mesh>,
    pub planter_rounded: Handle<Mesh>,
    pub unit_rug_rounded: Handle<Mesh>,
    pub nap_blanket_mesh: Handle<Mesh>,
    pub bag_handle_mesh: Handle<Mesh>,
    pub lamp_shade_mesh: Handle<Mesh>,
    pub globe_meridian_mesh: Handle<Mesh>,
    pub cat_stripe_mesh: Handle<Mesh>,
    pub bil_pocket_arc_mesh: Handle<Mesh>,
    pub waste_bin_mesh: Handle<Mesh>,
    pub trophy_meshes: [Handle<Mesh>; 5],
    materials: HashMap<MaterialKey, Handle<StandardMaterial>>,
    owned_meshes: Vec<Handle<Mesh>>,
    owned_materials: Vec<Handle<StandardMaterial>>,
    owned_images: Vec<Handle<Image>>,
    floor_tile_vram_bytes: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MaterialFinish {
    #[default]
    Standard,
    Hair { toy: bool },
    Skin { toy: bool },
    Cloth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct MaterialKey {
    r: u8,
    g: u8,
    b: u8,
    a: u8,
    rough_q: u8,
    metal_q: u8,
    emissive: bool,
    unlit: bool,
    double_sided: bool,
    finish: MaterialFinish,
}

pub fn parse_hex_rgb(hex: &str) -> (u8, u8, u8) {
    let s = hex.trim().trim_start_matches('#');
    if s.len() == 6
        && s.is_ascii()
        && let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&s[0..2], 16),
            u8::from_str_radix(&s[2..4], 16),
            u8::from_str_radix(&s[4..6], 16),
        )
    {
        return (r, g, b);
    }
    (220, 220, 220)
}

pub fn srgb_hex(hex: &str) -> Color {
    let (r, g, b) = parse_hex_rgb(hex);
    Color::srgb_u8(r, g, b)
}

/// Uploads a `station-canvas2d` RGBA8 surface directly to GPU with `RenderAssetUsages::RENDER_WORLD`,
/// dropping the CPU buffer immediately after upload for minimum RAM usage.
pub fn upload_gpu_image(images: &mut Assets<Image>, surface: RgbaSurface) -> Handle<Image> {
    let img = Image::new(
        Extent3d {
            width: surface.width.max(1),
            height: surface.height.max(1),
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        surface.rgba,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    images.add(img)
}

impl WorldPalette {
    /// Builds a unit quad in the XY plane (`[-0.5..0.5]` X/Y, normal `+Z`) mapped to the exact
    /// UV sub-rectangle `[u0..u1] × [v0..v1]` (top-left origin matching `Canvas2d` / wgpu UVs).
    /// Callers creating backdrop quads MUST register the returned `Handle<Mesh>` in `BackdropAssets`
    /// (or call `BackdropAssets::uv_rect_quad`) so `SwitchBackdrop` purges it cleanly.
    pub fn uv_rect_quad(
        meshes: &mut Assets<Mesh>,
        u0: f32,
        v0: f32,
        u1: f32,
        v1: f32,
    ) -> Handle<Mesh> {
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
        );
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_POSITION,
            vec![
                [-0.5, 0.5, 0.0],
                [0.5, 0.5, 0.0],
                [0.5, -0.5, 0.0],
                [-0.5, -0.5, 0.0],
            ],
        );
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_NORMAL,
            vec![
                [0.0, 0.0, 1.0],
                [0.0, 0.0, 1.0],
                [0.0, 0.0, 1.0],
                [0.0, 0.0, 1.0],
            ],
        );
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_UV_0,
            vec![[u0, v0], [u1, v0], [u1, v1], [u0, v1]],
        );
        mesh.insert_indices(Indices::U16(vec![0, 3, 2, 0, 2, 1]));
        meshes.add(mesh)
    }

    pub fn new(meshes: &mut Assets<Mesh>) -> Self {
        Self {
            unit_box: meshes.add(Cuboid::new(1.0, 1.0, 1.0)),
            unit_rbox: meshes.add(rounded_box_mesh(1.0, 1.0, 1.0, 0.05, 2)),
            unit_cyl: meshes.add(Cylinder::new(0.5, 1.0)),
            unit_sphere: meshes.add(Sphere::new(0.5)),
            unit_rock: meshes.add(Sphere::new(0.5).mesh().ico(0).unwrap_or_else(|_| Mesh::from(Sphere::new(0.5)))),
            unit_plane: meshes.add(Plane3d::new(Vec3::Z, Vec2::splat(0.5))),
            unit_cone: meshes.add(Cone::new(0.5, 1.0)),
            unit_torus: meshes.add(Torus::new(0.32, 0.5)),
            thin_ring: meshes.add(Torus::new(0.478, 0.522)),
            flat_ring: meshes.add(annulus_ring_mesh(0.42, 0.53, 48)),
            desk_top_rounded: meshes.add(rounded_box_mesh(1.5, 0.05, 0.74, 0.015, 2)),
            monitor_rounded: meshes.add(rounded_box_mesh(0.5, 0.31, 0.03, 0.012, 2)),
            cabinet_rounded: meshes.add(rounded_box_mesh(3.0, 0.07, 0.84, 0.018, 2)),
            planter_rounded: meshes.add(rounded_box_mesh(1.0, 0.5, 1.0, 0.05, 2)),
            unit_rug_rounded: meshes.add(rug_mesh(1.0, 1.0, 0.08, 1.0)),
            nap_blanket_mesh: meshes.add(crate::desks::build_nap_blanket_mesh(20, 26)),
            bag_handle_mesh: meshes.add(crate::chibi_meshes::torus_arc(0.04, 0.011, 6, 12, std::f32::consts::PI)),
            lamp_shade_mesh: meshes.add(open_tapered_cylinder_mesh(0.36, 0.20, 0.38, 24)),
            globe_meridian_mesh: meshes.add(crate::chibi_meshes::torus_arc(
                0.50,
                0.022,
                8,
                40,
                std::f32::consts::PI * 1.15,
            )),
            cat_stripe_mesh: meshes.add(partial_torus_mesh(0.15, 0.018, std::f32::consts::PI, 16, 6)),
            bil_pocket_arc_mesh: meshes.add(partial_torus_mesh(
                0.060,
                0.008,
                std::f32::consts::PI * 1.15,
                20,
                6,
            )),
            waste_bin_mesh: meshes.add(open_tapered_cylinder_mesh(0.12, 0.15, 0.34, 18)),
            trophy_meshes: {
                use crate::life_systems::workflow_life::{TrophyShape, build_trophy_mesh};
                [
                    meshes.add(build_trophy_mesh(TrophyShape::Cup)),
                    meshes.add(build_trophy_mesh(TrophyShape::Star)),
                    meshes.add(build_trophy_mesh(TrophyShape::Book)),
                    meshes.add(build_trophy_mesh(TrophyShape::Rocket)),
                    meshes.add(build_trophy_mesh(TrophyShape::Medal)),
                ]
            },
            materials: HashMap::new(),
            owned_meshes: Vec::new(),
            owned_materials: Vec::new(),
            owned_images: Vec::new(),
            floor_tile_vram_bytes: 0,
        }
    }

    pub fn add_owned_material(
        &mut self,
        assets: &mut Assets<StandardMaterial>,
        mat: StandardMaterial,
    ) -> Handle<StandardMaterial> {
        let h = assets.add(mat);
        self.owned_materials.push(h.clone());
        h
    }

    pub fn add_mesh(&mut self, meshes: &mut Assets<Mesh>, mesh: Mesh) -> Handle<Mesh> {
        let h = meshes.add(mesh);
        self.owned_meshes.push(h.clone());
        h
    }

    pub fn mat(
        &mut self,
        assets: &mut Assets<StandardMaterial>,
        hex: &str,
        roughness: f32,
        metallic: f32,
    ) -> Handle<StandardMaterial> {
        let (r, g, b) = parse_hex_rgb(hex);
        self.mat_rgb(assets, r, g, b, roughness, metallic, false)
    }

    pub fn mat_double_sided(
        &mut self,
        assets: &mut Assets<StandardMaterial>,
        hex: &str,
        roughness: f32,
        metallic: f32,
    ) -> Handle<StandardMaterial> {
        let (r, g, b) = parse_hex_rgb(hex);
        self.mat_rgb(assets, r, g, b, roughness, metallic, true)
    }

    pub fn mat_rgb(
        &mut self,
        assets: &mut Assets<StandardMaterial>,
        r: u8,
        g: u8,
        b: u8,
        roughness: f32,
        metallic: f32,
        double_sided: bool,
    ) -> Handle<StandardMaterial> {
        self.mat_rgb_finish(
            assets,
            r,
            g,
            b,
            roughness,
            metallic,
            double_sided,
            MaterialFinish::Standard,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn mat_finish(
        &mut self,
        assets: &mut Assets<StandardMaterial>,
        hex: &str,
        roughness: f32,
        metallic: f32,
        double_sided: bool,
        finish: MaterialFinish,
    ) -> Handle<StandardMaterial> {
        let (r, g, b) = parse_hex_rgb(hex);
        self.mat_rgb_finish(assets, r, g, b, roughness, metallic, double_sided, finish)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn mat_rgb_finish(
        &mut self,
        assets: &mut Assets<StandardMaterial>,
        r: u8,
        g: u8,
        b: u8,
        roughness: f32,
        metallic: f32,
        double_sided: bool,
        finish: MaterialFinish,
    ) -> Handle<StandardMaterial> {
        let eff_metal = match finish {
            MaterialFinish::Hair { .. } => 0.0,
            _ => metallic.clamp(0.0, 1.0),
        };
        let key = MaterialKey {
            r,
            g,
            b,
            a: 255,
            rough_q: (roughness.clamp(0.0, 1.0) * 100.0).round() as u8,
            metal_q: (eff_metal * 100.0).round() as u8,
            emissive: false,
            unlit: false,
            double_sided,
            finish,
        };
        if let Some(h) = self.materials.get(&key) {
            return h.clone();
        }
        let lighten_srgb = |amt: f32| {
            let mix = |c: u8| ((c as f32) + (255.0 - c as f32) * amt).round().clamp(0.0, 255.0) as u8;
            Color::srgb_u8(mix(r), mix(g), mix(b))
        };
        let (clearcoat, clearcoat_perceptual_roughness, reflectance, specular_tint, emissive) =
            match finish {
                MaterialFinish::Standard => (0.0, 0.5, 0.5, Color::WHITE, LinearRgba::NONE),
                MaterialFinish::Hair { toy } => (
                    if toy { 0.12 } else { 0.08 },
                    0.52,
                    0.28,
                    lighten_srgb(0.40),
                    LinearRgba::NONE,
                ),
                MaterialFinish::Skin { toy } => (
                    if toy { 0.12 } else { 0.0 },
                    0.60,
                    0.42,
                    Color::srgb_u8(255, 201, 181),
                    LinearRgba::NONE,
                ),
                MaterialFinish::Cloth => (0.0, 0.5, 0.22, lighten_srgb(0.55), LinearRgba::NONE),
            };
        let h = assets.add(StandardMaterial {
            base_color: Color::srgb_u8(r, g, b),
            emissive,
            perceptual_roughness: roughness.clamp(0.05, 1.0),
            metallic: eff_metal,
            reflectance,
            specular_tint,
            clearcoat,
            clearcoat_perceptual_roughness,
            cull_mode: if double_sided {
                None
            } else {
                Some(bevy::render::render_resource::Face::Back)
            },
            double_sided,
            ..default()
        });
        self.materials.insert(key, h.clone());
        h
    }

    pub fn mat_unlit(
        &mut self,
        assets: &mut Assets<StandardMaterial>,
        hex: &str,
    ) -> Handle<StandardMaterial> {
        let (r, g, b) = parse_hex_rgb(hex);
        let key = MaterialKey {
            r,
            g,
            b,
            a: 255,
            rough_q: 0,
            metal_q: 0,
            emissive: false,
            unlit: true,
            double_sided: false,
            finish: MaterialFinish::Standard,
        };
        if let Some(h) = self.materials.get(&key) {
            return h.clone();
        }
        let h = assets.add(StandardMaterial {
            base_color: Color::srgb_u8(r, g, b),
            unlit: true,
            ..default()
        });
        self.materials.insert(key, h.clone());
        h
    }

    pub fn mat_blend(
        &mut self,
        assets: &mut Assets<StandardMaterial>,
        hex: &str,
        alpha: f32,
        unlit: bool,
    ) -> Handle<StandardMaterial> {
        let (r, g, b) = parse_hex_rgb(hex);
        let a = (alpha.clamp(0.02, 0.98) * 255.0).round() as u8;
        let key = MaterialKey {
            r,
            g,
            b,
            a,
            rough_q: 50,
            metal_q: 0,
            emissive: false,
            unlit,
            double_sided: false,
            finish: MaterialFinish::Standard,
        };
        if let Some(h) = self.materials.get(&key) {
            return h.clone();
        }
        let h = assets.add(StandardMaterial {
            base_color: Color::srgba_u8(r, g, b, a),
            alpha_mode: AlphaMode::Blend,
            unlit,
            perceptual_roughness: 0.5,
            ..default()
        });
        self.materials.insert(key, h.clone());
        h
    }

    pub fn matte(
        &mut self,
        assets: &mut Assets<StandardMaterial>,
        hex: &str,
    ) -> Handle<StandardMaterial> {
        self.mat(assets, hex, 0.78, 0.0)
    }

    pub fn glass(
        &mut self,
        assets: &mut Assets<StandardMaterial>,
        hex: &str,
        alpha: f32,
    ) -> Handle<StandardMaterial> {
        let (r, g, b) = parse_hex_rgb(hex);
        let a = (alpha.clamp(0.02, 0.98) * 255.0).round() as u8;
        let key = MaterialKey {
            r,
            g,
            b,
            a,
            rough_q: 8,
            metal_q: 25,
            emissive: false,
            unlit: false,
            double_sided: true,
            finish: MaterialFinish::Standard,
        };
        if let Some(h) = self.materials.get(&key) {
            return h.clone();
        }
        let h = assets.add(StandardMaterial {
            base_color: Color::srgba_u8(r, g, b, a),
            alpha_mode: AlphaMode::Blend,
            perceptual_roughness: 0.08,
            metallic: 0.25,
            cull_mode: None,
            double_sided: true,
            ..default()
        });
        self.materials.insert(key, h.clone());
        h
    }

    /// Single-sided translucent glass/water material (`FrontSide`, no back-face double-alpha).
    pub fn glass_front(
        &mut self,
        assets: &mut Assets<StandardMaterial>,
        hex: &str,
        alpha: f32,
        roughness: f32,
        metallic: f32,
    ) -> Handle<StandardMaterial> {
        let (r, g, b) = parse_hex_rgb(hex);
        let a = (alpha.clamp(0.02, 0.98) * 255.0).round() as u8;
        let rough_q = (roughness.clamp(0.0, 1.0) * 100.0).round() as u8;
        let metal_q = (metallic.clamp(0.0, 1.0) * 100.0).round() as u8;
        let key = MaterialKey {
            r,
            g,
            b,
            a,
            rough_q,
            metal_q,
            emissive: false,
            unlit: false,
            double_sided: false,
            finish: MaterialFinish::Standard,
        };
        if let Some(h) = self.materials.get(&key) {
            return h.clone();
        }
        let h = assets.add(StandardMaterial {
            base_color: Color::srgba_u8(r, g, b, a),
            alpha_mode: AlphaMode::Blend,
            perceptual_roughness: roughness,
            metallic,
            cull_mode: Some(bevy::render::render_resource::Face::Back),
            double_sided: false,
            ..default()
        });
        self.materials.insert(key, h.clone());
        h
    }

    /// Matte translucent frosted partition glass (`perceptual_roughness = 0.60`, `metallic = 0.0`).
    pub fn frost_glass(
        &mut self,
        assets: &mut Assets<StandardMaterial>,
        hex: &str,
        alpha: f32,
    ) -> Handle<StandardMaterial> {
        let (r, g, b) = parse_hex_rgb(hex);
        let a = (alpha.clamp(0.02, 0.98) * 255.0).round() as u8;
        let key = MaterialKey {
            r,
            g,
            b,
            a,
            rough_q: 60,
            metal_q: 0,
            emissive: false,
            unlit: false,
            double_sided: true,
            finish: MaterialFinish::Standard,
        };
        if let Some(h) = self.materials.get(&key) {
            return h.clone();
        }
        let h = assets.add(StandardMaterial {
            base_color: Color::srgba_u8(r, g, b, a),
            alpha_mode: AlphaMode::Blend,
            perceptual_roughness: 0.60,
            metallic: 0.0,
            cull_mode: None,
            double_sided: true,
            ..default()
        });
        self.materials.insert(key, h.clone());
        h
    }

    pub fn emissive(
        &mut self,
        assets: &mut Assets<StandardMaterial>,
        hex: &str,
        strength: f32,
    ) -> Handle<StandardMaterial> {
        let (r, g, b) = parse_hex_rgb(hex);
        let key = MaterialKey {
            r,
            g,
            b,
            a: (strength.clamp(0.1, 4.0) * 50.0).round() as u8,
            rough_q: 30,
            metal_q: 0,
            emissive: true,
            unlit: false,
            double_sided: false,
            finish: MaterialFinish::Standard,
        };
        if let Some(h) = self.materials.get(&key) {
            return h.clone();
        }
        let lin = Color::srgb_u8(r, g, b).to_linear();
        let h = assets.add(StandardMaterial {
            base_color: Color::srgb_u8(r, g, b),
            emissive: LinearRgba::new(
                lin.red * strength,
                lin.green * strength,
                lin.blue * strength,
                1.0,
            ),
            perceptual_roughness: 0.3,
            ..default()
        });
        self.materials.insert(key, h.clone());
        h
    }

    /// Allocates a non-deduplicated emissive material tracked in `owned_materials` so dynamic
    /// per-entity indicators (e.g. each restroom stall lock light) can mutate independently and
    /// still purge cleanly on `unload_full_office_world`.
    pub fn owned_emissive(
        &mut self,
        assets: &mut Assets<StandardMaterial>,
        hex: &str,
        strength: f32,
    ) -> Handle<StandardMaterial> {
        let (r, g, b) = parse_hex_rgb(hex);
        let lin = Color::srgb_u8(r, g, b).to_linear();
        let h = assets.add(StandardMaterial {
            base_color: Color::srgb_u8(r, g, b),
            emissive: LinearRgba::new(
                lin.red * strength,
                lin.green * strength,
                lin.blue * strength,
                1.0,
            ),
            perceptual_roughness: 0.3,
            ..default()
        });
        self.owned_materials.push(h.clone());
        h
    }

    /// Uploads a `station-canvas2d` RGBA8 surface directly to GPU with `RenderAssetUsages::RENDER_WORLD`,
    /// dropping the CPU buffer immediately after upload for minimum RAM usage.
    pub fn upload_surface(
        &mut self,
        images: &mut Assets<Image>,
        surface: RgbaSurface,
    ) -> Handle<Image> {
        let handle = upload_gpu_image(images, surface);
        self.owned_images.push(handle.clone());
        handle
    }

    /// Replaces a previously owned GPU `Image` handle in-place, removing the old handle from BOTH
    /// `Assets<Image>` and `self.owned_images` so repeated dynamic uploads never leak VRAM/RAM.
    pub fn replace_owned_image(
        &mut self,
        images: &mut Assets<Image>,
        old: Option<&Handle<Image>>,
        surface: RgbaSurface,
    ) -> Handle<Image> {
        if let Some(old_h) = old {
            self.remove_owned_image(images, old_h);
        }
        self.upload_surface(images, surface)
    }

    /// Removes a single previously owned GPU `Image` handle from BOTH `Assets<Image>` and `self.owned_images`.
    pub fn remove_owned_image(&mut self, images: &mut Assets<Image>, old: &Handle<Image>) {
        let old_id = old.id();
        images.remove(old_id);
        self.owned_images.retain(|h| h.id() != old_id);
    }

    /// Removes a single previously owned `StandardMaterial` from BOTH `Assets<StandardMaterial>`
    /// and `self.owned_materials` so transient particle materials never accumulate in RAM.
    pub fn remove_owned_material(
        &mut self,
        materials: &mut Assets<StandardMaterial>,
        old: &Handle<StandardMaterial>,
    ) {
        let old_id = old.id();
        materials.remove(old_id);
        self.owned_materials.retain(|h| h.id() != old_id);
    }

    /// Updates a freshly rendered `RgbaSurface` in-place under an existing `StandardMaterial`'s
    /// `base_color_texture` `Handle<Image>` ID (`MAIN_WORLD | RENDER_WORLD`) and touches
    /// `materials.get_mut(mat_handle)` so Bevy re-syncs the GPU bind group instead of going black.
    pub fn update_material_surface(
        mat_handle: &Handle<StandardMaterial>,
        materials: &mut Assets<StandardMaterial>,
        images: &mut Assets<Image>,
        surface: RgbaSurface,
    ) -> bool {
        let Some(mat) = materials.get_mut(mat_handle) else {
            return false;
        };
        let Some(tex_handle) = mat.base_color_texture.clone() else {
            return false;
        };
        let w = surface.width.max(1);
        let h = surface.height.max(1);
        let keep_usage = RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD;
        if let Some(existing) = images.get_mut(&tex_handle)
            && existing.texture_descriptor.size.width == w
            && existing.texture_descriptor.size.height == h
            && existing.asset_usage == keep_usage
            && let Some(data) = existing.data.as_mut()
            && data.len() == surface.rgba.len()
        {
            data.copy_from_slice(&surface.rgba);
        } else {
            let new_img = Image::new(
                Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                surface.rgba,
                TextureFormat::Rgba8UnormSrgb,
                keep_usage,
            );
            images.insert(&tex_handle, new_img);
        }
        true
    }

    pub fn textured_unlit(
        &mut self,
        images: &mut Assets<Image>,
        materials: &mut Assets<StandardMaterial>,
        surface: RgbaSurface,
    ) -> Handle<StandardMaterial> {
        let tex = self.upload_surface(images, surface);
        let mat = materials.add(StandardMaterial {
            base_color_texture: Some(tex),
            unlit: true,
            ..default()
        });
        self.owned_materials.push(mat.clone());
        mat
    }

    /// Alpha-blended unlit surface (e.g. Karaoke QR sticker badge with rounded transparent corners).
    pub fn textured_unlit_alpha(
        &mut self,
        images: &mut Assets<Image>,
        materials: &mut Assets<StandardMaterial>,
        surface: RgbaSurface,
    ) -> Handle<StandardMaterial> {
        let tex = self.upload_surface(images, surface);
        let mat = materials.add(StandardMaterial {
            base_color_texture: Some(tex),
            unlit: true,
            alpha_mode: AlphaMode::Blend,
            ..default()
        });
        self.owned_materials.push(mat.clone());
        mat
    }

    /// Unlit display/screen surface with `1.35x` linear pre-compensation so post-ACESFitted
    /// output preserves crisp sRGB contrast matching Three.js `toneMapped: false` screens.
    pub fn textured_unlit_screen(
        &mut self,
        images: &mut Assets<Image>,
        materials: &mut Assets<StandardMaterial>,
        surface: RgbaSurface,
    ) -> Handle<StandardMaterial> {
        let tex = self.upload_surface(images, surface);
        let mat = materials.add(StandardMaterial {
            base_color: Color::LinearRgba(LinearRgba::new(1.35, 1.35, 1.35, 1.0)),
            base_color_texture: Some(tex),
            unlit: true,
            ..default()
        });
        self.owned_materials.push(mat.clone());
        mat
    }

    pub fn textured_lit(
        &mut self,
        images: &mut Assets<Image>,
        materials: &mut Assets<StandardMaterial>,
        surface: RgbaSurface,
        roughness: f32,
    ) -> Handle<StandardMaterial> {
        let tex = self.upload_surface(images, surface);
        let mat = materials.add(StandardMaterial {
            base_color_texture: Some(tex),
            perceptual_roughness: roughness,
            ..default()
        });
        self.owned_materials.push(mat.clone());
        mat
    }

    pub fn textured_lit_double_sided(
        &mut self,
        images: &mut Assets<Image>,
        materials: &mut Assets<StandardMaterial>,
        surface: RgbaSurface,
        roughness: f32,
    ) -> Handle<StandardMaterial> {
        let tex = self.upload_surface(images, surface);
        let mat = materials.add(StandardMaterial {
            base_color_texture: Some(tex),
            perceptual_roughness: roughness,
            cull_mode: None,
            double_sided: true,
            ..default()
        });
        self.owned_materials.push(mat.clone());
        mat
    }

    /// Uploads a `RENDER_WORLD` emissive canvas texture (e.g. `SHIP IT` neon sign) tracked in
    /// `owned_materials` / `owned_images` so it purges cleanly on unload.
    pub fn textured_emissive(
        &mut self,
        images: &mut Assets<Image>,
        materials: &mut Assets<StandardMaterial>,
        surface: RgbaSurface,
        strength: f32,
    ) -> Handle<StandardMaterial> {
        let tex = self.upload_surface(images, surface);
        let mat = materials.add(StandardMaterial {
            base_color: Color::WHITE,
            base_color_texture: Some(tex.clone()),
            emissive: LinearRgba::new(strength, strength, strength, 1.0),
            emissive_texture: Some(tex),
            perceptual_roughness: 0.35,
            ..default()
        });
        self.owned_materials.push(mat.clone());
        mat
    }

    /// Uploads a transparent-background emissive canvas texture (e.g. `SHIP IT` neon tubes).
    pub fn textured_emissive_alpha(
        &mut self,
        images: &mut Assets<Image>,
        materials: &mut Assets<StandardMaterial>,
        surface: RgbaSurface,
        strength: f32,
    ) -> Handle<StandardMaterial> {
        let tex = self.upload_surface(images, surface);
        let mat = materials.add(StandardMaterial {
            base_color: Color::WHITE,
            base_color_texture: Some(tex.clone()),
            emissive: LinearRgba::new(strength, strength, strength, 1.0),
            emissive_texture: Some(tex),
            alpha_mode: AlphaMode::Blend,
            perceptual_roughness: 0.35,
            ..default()
        });
        self.owned_materials.push(mat.clone());
        mat
    }

    /// Uploads a vertically-repeating 2×-height scrolling screen texture (`RENDER_WORLD`) so
    /// per-desk materials can swap image handles without reallocating textures or rebuilding shaders.
    pub fn upload_repeating_screen_image(
        &mut self,
        images: &mut Assets<Image>,
        surface: RgbaSurface,
    ) -> Handle<Image> {
        let mut img = Image::new(
            Extent3d {
                width: surface.width.max(1),
                height: surface.height.max(1),
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            surface.rgba,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD,
        );
        img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
            address_mode_u: ImageAddressMode::ClampToEdge,
            address_mode_v: ImageAddressMode::Repeat,
            mag_filter: ImageFilterMode::Linear,
            min_filter: ImageFilterMode::Linear,
            mipmap_filter: ImageFilterMode::Linear,
            ..default()
        });
        let tex = images.add(img);
        self.owned_images.push(tex.clone());
        tex
    }

    /// Uploads a vertically-repeating 2×-height scrolling desk screen (`RENDER_WORLD`) with a
    /// `0.5` V-window `uv_transform` so `animate_desks_system` can scroll it in-place with zero allocations.
    pub fn repeating_screen_mat(
        &mut self,
        images: &mut Assets<Image>,
        materials: &mut Assets<StandardMaterial>,
        surface: RgbaSurface,
    ) -> Handle<StandardMaterial> {
        let tex = self.upload_repeating_screen_image(images, surface);
        let mat = materials.add(StandardMaterial {
            base_color_texture: Some(tex),
            unlit: true,
            uv_transform: Affine2::from_scale(Vec2::new(1.0, 0.5)),
            ..default()
        });
        self.owned_materials.push(mat.clone());
        mat
    }

    /// Uploads a `MAIN_WORLD | RENDER_WORLD` nearest-neighbor pixel-art texture tracked in
    /// `owned_images` / `owned_materials` so systems can mutate `Image.data` in-place via
    /// `copy_from_slice` with zero allocations per frame and zero leaks on unload.
    pub fn dynamic_pixel_screen(
        &mut self,
        images: &mut Assets<Image>,
        materials: &mut Assets<StandardMaterial>,
        width: u32,
        height: u32,
        initial_rgba: &[u8],
    ) -> (Handle<Image>, Handle<StandardMaterial>) {
        let mut img = Image::new(
            Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            initial_rgba.to_vec(),
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
        );
        img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
            address_mode_u: ImageAddressMode::ClampToEdge,
            address_mode_v: ImageAddressMode::ClampToEdge,
            mag_filter: ImageFilterMode::Nearest,
            min_filter: ImageFilterMode::Nearest,
            mipmap_filter: ImageFilterMode::Nearest,
            ..default()
        });
        let tex = images.add(img);
        self.owned_images.push(tex.clone());
        let mat = materials.add(StandardMaterial {
            base_color_texture: Some(tex.clone()),
            unlit: true,
            ..default()
        });
        self.owned_materials.push(mat.clone());
        (tex, mat)
    }

    /// Creates an unlit additive-blended textured material reusing an uploaded image handle,
    /// tracked in `owned_materials` so `unload_full_office_world` leaves zero leaked assets.
    pub fn textured_additive_unlit(
        &mut self,
        materials: &mut Assets<StandardMaterial>,
        tex: Handle<Image>,
        tint: Color,
    ) -> Handle<StandardMaterial> {
        let mat = materials.add(StandardMaterial {
            base_color: tint,
            base_color_texture: Some(tex),
            alpha_mode: AlphaMode::Add,
            unlit: true,
            ..default()
        });
        self.owned_materials.push(mat.clone());
        mat
    }

    /// Creates a double-sided PBR material reusing an uploaded texture handle tinted by `tint_hex`.
    pub fn tinted_textured_double_sided(
        &mut self,
        materials: &mut Assets<StandardMaterial>,
        tex: Handle<Image>,
        tint_hex: &str,
        roughness: f32,
    ) -> Handle<StandardMaterial> {
        let mat = materials.add(StandardMaterial {
            base_color: srgb_hex(tint_hex),
            base_color_texture: Some(tex),
            perceptual_roughness: roughness.clamp(0.05, 1.0),
            cull_mode: None,
            double_sided: true,
            ..default()
        });
        self.owned_materials.push(mat.clone());
        mat
    }

    /// Uploads a mipmapped repeating tile (`RENDER_WORLD` + `ImageAddressMode::Repeat` + `aniso: 8`)
    /// and tracks its GPU footprint in `floor_tile_vram_bytes`.
    pub fn upload_repeating_surface(
        &mut self,
        images: &mut Assets<Image>,
        surface: RgbaSurface,
    ) -> Handle<Image> {
        let img = crate::backdrops::image_with_mipmaps(
            &surface.rgba,
            surface.width,
            surface.height,
            true,
            8,
        );
        let bytes = img.data.as_ref().map(|d| d.len()).unwrap_or(surface.rgba.len());
        let handle = images.add(img);
        self.owned_images.push(handle.clone());
        self.floor_tile_vram_bytes = self.floor_tile_vram_bytes.saturating_add(bytes);
        handle
    }

    /// Creates a PBR material reusing an already-uploaded repeating tile handle with custom
    /// UV repeat scale (`Affine2::from_scale`) and albedo tint (`base_color`).
    pub fn tiled_mat_from_handle(
        &mut self,
        materials: &mut Assets<StandardMaterial>,
        tex: Handle<Image>,
        repeat: Vec2,
        tint_hex: &str,
        roughness: f32,
    ) -> Handle<StandardMaterial> {
        let mat = materials.add(StandardMaterial {
            base_color: srgb_hex(tint_hex),
            base_color_texture: Some(tex),
            uv_transform: Affine2::from_scale(Vec2::new(repeat.x.max(0.01), repeat.y.max(0.01))),
            perceptual_roughness: roughness.clamp(0.05, 1.0),
            ..default()
        });
        self.owned_materials.push(mat.clone());
        mat
    }

    /// Uploads a repeating tile surface (`RENDER_WORLD` + `ImageAddressMode::Repeat`)
    /// and builds a UV-scaled PBR material.
    pub fn tiled_mat(
        &mut self,
        images: &mut Assets<Image>,
        materials: &mut Assets<StandardMaterial>,
        surface: RgbaSurface,
        repeat: Vec2,
        tint_hex: &str,
        roughness: f32,
    ) -> Handle<StandardMaterial> {
        let tex = self.upload_repeating_surface(images, surface);
        self.tiled_mat_from_handle(materials, tex, repeat, tint_hex, roughness)
    }

    pub fn floor_tile_vram_bytes(&self) -> usize {
        self.floor_tile_vram_bytes
    }

    pub fn material_count(&self) -> usize {
        self.materials.len()
    }

    /// Runs `f` with this palette, then removes any newly inserted `StandardMaterial` handles
    /// from `WorldPalette` so transient callers (e.g. `BackdropAssets`) own and purge them cleanly.
    pub fn with_transient_materials<R>(
        &mut self,
        f: impl FnOnce(&mut Self) -> R,
    ) -> (R, Vec<Handle<StandardMaterial>>) {
        let prev_keys: std::collections::HashSet<MaterialKey> =
            self.materials.keys().copied().collect();
        let prev_owned = self.owned_materials.len();
        let res = f(self);
        let mut transferred = self.owned_materials.split_off(prev_owned);
        let new_keys: Vec<MaterialKey> = self
            .materials
            .keys()
            .copied()
            .filter(|k| !prev_keys.contains(k))
            .collect();
        for k in new_keys {
            if let Some(h) = self.materials.remove(&k) {
                transferred.push(h);
            }
        }
        (res, transferred)
    }

    pub fn purge_transient_images(&mut self, images: &mut Assets<Image>) {
        for h in self.owned_images.drain(..) {
            images.remove(&h);
        }
        self.floor_tile_vram_bytes = 0;
    }

    /// Removes every unit mesh, deduplicated material, textured material, and GPU image
    /// allocated through this palette.
    pub fn purge_all(
        &mut self,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
        images: &mut Assets<Image>,
    ) {
        for h in [
            &self.unit_box,
            &self.unit_rbox,
            &self.unit_cyl,
            &self.unit_sphere,
            &self.unit_rock,
            &self.unit_plane,
            &self.unit_cone,
            &self.unit_torus,
            &self.thin_ring,
            &self.flat_ring,
            &self.desk_top_rounded,
            &self.monitor_rounded,
            &self.cabinet_rounded,
            &self.planter_rounded,
            &self.unit_rug_rounded,
            &self.nap_blanket_mesh,
            &self.bag_handle_mesh,
            &self.lamp_shade_mesh,
            &self.globe_meridian_mesh,
            &self.cat_stripe_mesh,
            &self.bil_pocket_arc_mesh,
            &self.waste_bin_mesh,
            &self.trophy_meshes[0],
            &self.trophy_meshes[1],
            &self.trophy_meshes[2],
            &self.trophy_meshes[3],
            &self.trophy_meshes[4],
        ] {
            meshes.remove(h);
        }
        for h in self.owned_meshes.drain(..) {
            meshes.remove(&h);
        }
        for (_, h) in self.materials.drain() {
            materials.remove(&h);
        }
        for h in self.owned_materials.drain(..) {
            materials.remove(&h);
        }
        self.purge_transient_images(images);
    }
}

/// Spawns a scaled unit box tagged with `WorldEntity`.
pub fn spawn_box(
    commands: &mut Commands,
    palette: &WorldPalette,
    mat: Handle<StandardMaterial>,
    pos: Vec3,
    size: Vec3,
) -> Entity {
    commands
        .spawn((
            WorldEntity,
            Mesh3d(palette.unit_box.clone()),
            MeshMaterial3d(mat),
            Transform::from_translation(pos).with_scale(size),
        ))
        .id()
}

pub fn spawn_box_rot(
    commands: &mut Commands,
    palette: &WorldPalette,
    mat: Handle<StandardMaterial>,
    pos: Vec3,
    size: Vec3,
    rot: Quat,
) -> Entity {
    commands
        .spawn((
            WorldEntity,
            Mesh3d(palette.unit_box.clone()),
            MeshMaterial3d(mat),
            Transform::from_translation(pos)
                .with_rotation(rot)
                .with_scale(size),
        ))
        .id()
}

pub fn spawn_cyl(
    commands: &mut Commands,
    palette: &WorldPalette,
    mat: Handle<StandardMaterial>,
    pos: Vec3,
    diameter: f32,
    height: f32,
) -> Entity {
    commands
        .spawn((
            WorldEntity,
            Mesh3d(palette.unit_cyl.clone()),
            MeshMaterial3d(mat),
            Transform::from_translation(pos).with_scale(Vec3::new(diameter, height, diameter)),
        ))
        .id()
}

pub fn spawn_sphere(
    commands: &mut Commands,
    palette: &WorldPalette,
    mat: Handle<StandardMaterial>,
    pos: Vec3,
    scale: Vec3,
) -> Entity {
    commands
        .spawn((
            WorldEntity,
            Mesh3d(palette.unit_sphere.clone()),
            MeshMaterial3d(mat),
            Transform::from_translation(pos).with_scale(scale),
        ))
        .id()
}

pub fn spawn_quad(
    commands: &mut Commands,
    palette: &WorldPalette,
    mat: Handle<StandardMaterial>,
    pos: Vec3,
    size: Vec2,
    rot: Quat,
) -> Entity {
    commands
        .spawn((
            WorldEntity,
            Mesh3d(palette.unit_plane.clone()),
            MeshMaterial3d(mat),
            Transform::from_translation(pos)
                .with_rotation(rot)
                .with_scale(Vec3::new(size.x, size.y, 1.0)),
        ))
        .id()
}

/// Spawns a horizontal floor quad lying in the XZ plane facing `+Y`.
pub fn spawn_floor_quad(
    commands: &mut Commands,
    palette: &WorldPalette,
    mat: Handle<StandardMaterial>,
    pos: Vec3,
    size: Vec2,
) -> Entity {
    spawn_quad(commands, palette, mat, pos, size, Quat::from_rotation_x(-FRAC_PI_2))
}

pub fn spawn_cyl_rot(
    commands: &mut Commands,
    palette: &WorldPalette,
    mat: Handle<StandardMaterial>,
    pos: Vec3,
    diameter: f32,
    height: f32,
    rot: Quat,
) -> Entity {
    commands
        .spawn((
            WorldEntity,
            Mesh3d(palette.unit_cyl.clone()),
            MeshMaterial3d(mat),
            Transform::from_translation(pos)
                .with_rotation(rot)
                .with_scale(Vec3::new(diameter, height, diameter)),
        ))
        .id()
}

pub fn spawn_cone_rot(
    commands: &mut Commands,
    palette: &WorldPalette,
    mat: Handle<StandardMaterial>,
    pos: Vec3,
    scale: Vec3,
    rot: Quat,
) -> Entity {
    commands
        .spawn((
            WorldEntity,
            Mesh3d(palette.unit_cone.clone()),
            MeshMaterial3d(mat),
            Transform::from_translation(pos)
                .with_rotation(rot)
                .with_scale(scale),
        ))
        .id()
}

pub fn spawn_torus_rot(
    commands: &mut Commands,
    palette: &WorldPalette,
    mat: Handle<StandardMaterial>,
    pos: Vec3,
    scale: Vec3,
    rot: Quat,
) -> Entity {
    commands
        .spawn((
            WorldEntity,
            Mesh3d(palette.unit_torus.clone()),
            MeshMaterial3d(mat),
            Transform::from_translation(pos)
                .with_rotation(rot)
                .with_scale(scale),
        ))
        .id()
}

/// Procedural filleted box matching Three.js `RoundedBoxGeometry(w, h, d, segs, r)`.
pub fn rounded_box_mesh(w: f32, h: f32, d: f32, r: f32, segs: usize) -> Mesh {
    let segs = segs.max(1);
    let hx = (w * 0.5).max(0.001);
    let hy = (h * 0.5).max(0.001);
    let hz = (d * 0.5).max(0.001);
    let rr = r.clamp(0.0, hx.min(hy).min(hz) * 0.99);
    let core = Vec3::new((hx - rr).max(0.0), (hy - rr).max(0.0), (hz - rr).max(0.0));

    let axis_stops = |half: f32| -> Vec<f32> {
        let mut out = Vec::with_capacity(segs * 2 + 2);
        for i in 0..=segs {
            let t = i as f32 / segs as f32;
            out.push(-half + rr * t);
        }
        for i in 0..=segs {
            let t = i as f32 / segs as f32;
            out.push(half - rr + rr * t);
        }
        out
    };
    let xs = axis_stops(hx);
    let ys = axis_stops(hy);
    let zs = axis_stops(hz);

    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut normals: Vec<[f32; 3]> = Vec::new();
    let mut uvs: Vec<[f32; 2]> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();

    let project_pt = |raw: Vec3, fallback_n: Vec3| -> (Vec3, Vec3) {
        let clamped = raw.clamp(-core, core);
        let diff = raw - clamped;
        if diff.length_squared() > 1e-10 {
            let n = diff.normalize();
            (clamped + n * rr, n)
        } else {
            (raw, fallback_n)
        }
    };

    let mut push_face = |u_vals: &[f32], v_vals: &[f32], make_raw: &dyn Fn(f32, f32) -> Vec3, face_n: Vec3| {
        let nu = u_vals.len();
        let nv = v_vals.len();
        let base = positions.len() as u32;
        for (vi, &v) in v_vals.iter().enumerate() {
            for (ui, &u) in u_vals.iter().enumerate() {
                let raw = make_raw(u, v);
                let (p, n) = project_pt(raw, face_n);
                positions.push(p.to_array());
                normals.push(n.to_array());
                uvs.push([ui as f32 / (nu - 1) as f32, vi as f32 / (nv - 1) as f32]);
            }
        }
        for vi in 0..(nv - 1) {
            for ui in 0..(nu - 1) {
                let a = base + (vi * nu + ui) as u32;
                let b = base + (vi * nu + ui + 1) as u32;
                let c = base + ((vi + 1) * nu + ui + 1) as u32;
                let d_idx = base + ((vi + 1) * nu + ui) as u32;
                let pa = Vec3::from_array(positions[a as usize]);
                let pb = Vec3::from_array(positions[b as usize]);
                let pc = Vec3::from_array(positions[c as usize]);
                if (pb - pa).cross(pc - pa).dot(face_n) >= 0.0 {
                    indices.extend_from_slice(&[a, b, c, a, c, d_idx]);
                } else {
                    indices.extend_from_slice(&[a, c, b, a, d_idx, c]);
                }
            }
        }
    };

    push_face(&xs, &ys, &|x, y| Vec3::new(x, y, hz), Vec3::Z);
    push_face(&xs, &ys, &|x, y| Vec3::new(x, y, -hz), Vec3::NEG_Z);
    push_face(&zs, &ys, &|z, y| Vec3::new(hx, y, z), Vec3::X);
    push_face(&zs, &ys, &|z, y| Vec3::new(-hx, y, z), Vec3::NEG_X);
    push_face(&xs, &zs, &|x, z| Vec3::new(x, hy, z), Vec3::Y);
    push_face(&xs, &zs, &|x, z| Vec3::new(x, -hy, z), Vec3::NEG_Y);

    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_indices(Indices::U32(indices));
    mesh
}

/// Filleted horizontal rug prism centered at origin (`w × h × d`) with `+Y` textured top face.
pub fn rug_mesh(w: f32, d: f32, r: f32, h: f32) -> Mesh {
    let hw = (w * 0.5).max(0.02);
    let hd = (d * 0.5).max(0.02);
    let rr = r.clamp(0.01, hw.min(hd) * 0.92);
    let hh = (h * 0.5).max(0.002);
    let segs = 4usize;

    let corners = [
        (hw - rr, hd - rr, 0.0_f32),
        (-(hw - rr), hd - rr, std::f32::consts::FRAC_PI_2),
        (-(hw - rr), -(hd - rr), std::f32::consts::PI),
        (hw - rr, -(hd - rr), std::f32::consts::PI * 1.5),
    ];
    let mut ring: Vec<[f32; 2]> = Vec::with_capacity(4 * (segs + 1));
    for (cx, cz, a0) in corners {
        for s in 0..=segs {
            let a = a0 + (s as f32 / segs as f32) * std::f32::consts::FRAC_PI_2;
            ring.push([cx + rr * a.cos(), cz + rr * a.sin()]);
        }
    }

    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut normals: Vec<[f32; 3]> = Vec::new();
    let mut uvs: Vec<[f32; 2]> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    let n = ring.len();

    // Top fan
    let top_center = positions.len() as u32;
    positions.push([0.0, hh, 0.0]);
    normals.push([0.0, 1.0, 0.0]);
    uvs.push([0.5, 0.5]);
    for &[x, z] in &ring {
        positions.push([x, hh, z]);
        normals.push([0.0, 1.0, 0.0]);
        uvs.push([(x / (2.0 * hw)) + 0.5, (z / (2.0 * hd)) + 0.5]);
    }
    for i in 0..n {
        let a = top_center + 1 + i as u32;
        let b = top_center + 1 + ((i + 1) % n) as u32;
        let pa = Vec3::from_array(positions[a as usize]);
        let pb = Vec3::from_array(positions[b as usize]);
        let pc = Vec3::from_array(positions[top_center as usize]);
        if (pb - pc).cross(pa - pc).y >= 0.0 {
            indices.extend_from_slice(&[top_center, b, a]);
        } else {
            indices.extend_from_slice(&[top_center, a, b]);
        }
    }

    // Perimeter vertical rim
    for i in 0..n {
        let [x0, z0] = ring[i];
        let [x1, z1] = ring[(i + 1) % n];
        let dx = x1 - x0;
        let dz = z1 - z0;
        let out_n = Vec3::new(dz, 0.0, -dx).normalize_or_zero();
        let test_mid = Vec3::new((x0 + x1) * 0.5, 0.0, (z0 + z1) * 0.5);
        let side_n = if out_n.dot(test_mid) >= 0.0 { out_n } else { -out_n };
        let b = positions.len() as u32;
        for (p, uv) in [
            ([x0, -hh, z0], [0.0, 0.0]),
            ([x1, -hh, z1], [1.0, 0.0]),
            ([x1, hh, z1], [1.0, 1.0]),
            ([x0, hh, z0], [0.0, 1.0]),
        ] {
            positions.push(p);
            normals.push(side_n.to_array());
            uvs.push(uv);
        }
        let p0 = Vec3::from_array(positions[b as usize]);
        let p1 = Vec3::from_array(positions[(b + 1) as usize]);
        let p2 = Vec3::from_array(positions[(b + 2) as usize]);
        if (p1 - p0).cross(p2 - p0).dot(side_n) >= 0.0 {
            indices.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
        } else {
            indices.extend_from_slice(&[b, b + 2, b + 1, b, b + 3, b + 2]);
        }
    }

    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_indices(Indices::U32(indices));
    mesh
}

/// Flat horizontal annulus disc in XZ (`y = 0.0`, `+Y` normal) used by `SelectionRing` & `HoverRing`.
pub fn annulus_ring_mesh(r_in: f32, r_out: f32, segs: usize) -> Mesh {
    let segs = segs.max(8);
    let ri = r_in.max(0.01);
    let ro = r_out.max(ri + 0.01);
    let mut positions = Vec::with_capacity(segs * 2);
    let mut normals = Vec::with_capacity(segs * 2);
    let mut uvs = Vec::with_capacity(segs * 2);
    let mut indices = Vec::with_capacity(segs * 6);

    for i in 0..segs {
        let a = (i as f32 / segs as f32) * std::f32::consts::TAU;
        let (s, c) = a.sin_cos();
        positions.push([c * ri, 0.0, s * ri]);
        normals.push([0.0, 1.0, 0.0]);
        uvs.push([i as f32 / segs as f32, 0.0]);

        positions.push([c * ro, 0.0, s * ro]);
        normals.push([0.0, 1.0, 0.0]);
        uvs.push([i as f32 / segs as f32, 1.0]);
    }
    for i in 0..segs {
        let next = (i + 1) % segs;
        let i0 = (i * 2) as u32;
        let o0 = i0 + 1;
        let i1 = (next * 2) as u32;
        let o1 = i1 + 1;
        let p_i0 = Vec3::from_array(positions[i0 as usize]);
        let p_o0 = Vec3::from_array(positions[o0 as usize]);
        let p_i1 = Vec3::from_array(positions[i1 as usize]);
        if (p_o0 - p_i0).cross(p_i1 - p_i0).y >= 0.0 {
            indices.extend_from_slice(&[i0, o0, i1, o0, o1, i1]);
        } else {
            indices.extend_from_slice(&[i0, i1, o0, o0, i1, o1]);
        }
    }

    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_indices(Indices::U32(indices));
    mesh
}

/// Builds an open-ended tapered cylinder wall mesh (`openEnded: true`) centered at origin along `Y`,
/// shared cleanly between `FloorLamp` shades (`0.36 -> 0.20`) and open waste `Bins`.
pub fn open_tapered_cylinder_mesh(
    r_bottom: f32,
    r_top: f32,
    h: f32,
    segs: usize,
) -> Mesh {
    let segs = segs.max(8);
    let hh = h * 0.5;
    let slope_y = (r_bottom - r_top) / h.max(1e-4);
    let mut positions = Vec::with_capacity((segs + 1) * 2);
    let mut normals = Vec::with_capacity((segs + 1) * 2);
    let mut uvs = Vec::with_capacity((segs + 1) * 2);
    let mut indices = Vec::with_capacity(segs * 6);

    for i in 0..=segs {
        let u = i as f32 / segs as f32;
        let a = u * std::f32::consts::TAU;
        let (sa, ca) = a.sin_cos();
        let n = Vec3::new(ca, slope_y, sa).normalize_or(Vec3::X).to_array();
        positions.push([ca * r_bottom, -hh, sa * r_bottom]);
        normals.push(n);
        uvs.push([u, 1.0]);

        positions.push([ca * r_top, hh, sa * r_top]);
        normals.push(n);
        uvs.push([u, 0.0]);
    }
    for i in 0..segs {
        let b0 = (i * 2) as u32;
        let t0 = b0 + 1;
        let b1 = b0 + 2;
        let t1 = b0 + 3;
        indices.extend_from_slice(&[b0, t0, b1, b1, t0, t1]);
    }

    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_indices(Indices::U32(indices));
    mesh
}

/// Builds an open partial torus arc mesh spanning `[0..=arc_rad]` radians around the XY plane
/// (facing `+Z`, e.g. `π` tabby dorsal cat stripes or `1.15π` billiards pocket hoods).
pub fn partial_torus_mesh(
    major_r: f32,
    minor_r: f32,
    arc_rad: f32,
    major_segs: usize,
    minor_segs: usize,
) -> Mesh {
    crate::chibi_meshes::torus_arc(
        major_r,
        minor_r,
        minor_segs.max(4),
        major_segs.max(6),
        arc_rad,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::render::mesh::VertexAttributeValues;

    #[test]
    fn uv_rect_quad_binds_exact_subrect_uvs_and_plus_z_normals() {
        let mut meshes = Assets::<Mesh>::default();
        let h = WorldPalette::uv_rect_quad(&mut meshes, 0.0, 0.0, 0.5, 0.5);
        let mesh = meshes.get(&h).expect("uv_rect_quad must register mesh");

        let positions = match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(VertexAttributeValues::Float32x3(v)) => v,
            other => panic!("expected Float32x3 positions, got {other:?}"),
        };
        assert_eq!(positions.len(), 4);
        for p in positions {
            assert!((p[0].abs() - 0.5).abs() < 1e-5, "X must be +-0.5, got {}", p[0]);
            assert!((p[1].abs() - 0.5).abs() < 1e-5, "Y must be +-0.5, got {}", p[1]);
            assert!(p[2].abs() < 1e-5, "Z must be 0.0, got {}", p[2]);
        }

        let normals = match mesh.attribute(Mesh::ATTRIBUTE_NORMAL) {
            Some(VertexAttributeValues::Float32x3(v)) => v,
            other => panic!("expected Float32x3 normals, got {other:?}"),
        };
        for n in normals {
            assert!((n[2] - 1.0).abs() < 1e-5, "normal must face +Z, got {n:?}");
        }

        let uvs = match mesh.attribute(Mesh::ATTRIBUTE_UV_0) {
            Some(VertexAttributeValues::Float32x2(v)) => v,
            other => panic!("expected Float32x2 UVs, got {other:?}"),
        };
        assert_eq!(uvs.len(), 4);
        let (mut min_u, mut max_u) = (f32::INFINITY, f32::NEG_INFINITY);
        let (mut min_v, mut max_v) = (f32::INFINITY, f32::NEG_INFINITY);
        for uv in uvs {
            assert!(uv[0] >= 0.0 - 1e-6 && uv[0] <= 0.5 + 1e-6, "u out of [0..0.5]: {}", uv[0]);
            assert!(uv[1] >= 0.0 - 1e-6 && uv[1] <= 0.5 + 1e-6, "v out of [0..0.5]: {}", uv[1]);
            min_u = min_u.min(uv[0]);
            max_u = max_u.max(uv[0]);
            min_v = min_v.min(uv[1]);
            max_v = max_v.max(uv[1]);
        }
        assert!((min_u - 0.0).abs() < 1e-5 && (max_u - 0.5).abs() < 1e-5);
        assert!((min_v - 0.0).abs() < 1e-5 && (max_v - 0.5).abs() < 1e-5);
    }

    #[test]
    fn rounded_box_has_smooth_filleted_normals_and_mipchain_reaches_1x1() {
        let m = rounded_box_mesh(1.2, 0.08, 0.6, 0.02, 2);
        assert!(m.count_vertices() > 24, "must include corner fillet vertices");
        let img = crate::backdrops::image_with_mipmaps(&vec![200u8; 256 * 256 * 4], 256, 256, true, 8);
        assert_eq!(img.texture_descriptor.mip_level_count, 9);
    }

    #[test]
    fn hair_material_uses_soft_low_clearcoat_and_tinted_specular() {
        let mut meshes = Assets::<Mesh>::default();
        let mut materials = Assets::<StandardMaterial>::default();
        let mut images = Assets::<Image>::default();
        let mut pal = WorldPalette::new(&mut meshes);

        let hair_h = pal.mat_finish(
            &mut materials,
            "#3B2618",
            0.55,
            0.0,
            false,
            MaterialFinish::Hair { toy: false },
        );
        let hair = materials.get(&hair_h).unwrap();
        assert!((hair.clearcoat - 0.08).abs() < 1e-4, "clearcoat={}", hair.clearcoat);
        assert!((hair.reflectance - 0.28).abs() < 1e-4, "reflectance={}", hair.reflectance);
        assert_ne!(hair.specular_tint, Color::WHITE, "hair specular_tint must be warm-tinted");

        let skin_h = pal.mat_finish(
            &mut materials,
            "#F7C9A9",
            0.58,
            0.0,
            false,
            MaterialFinish::Skin { toy: false },
        );
        let skin = materials.get(&skin_h).unwrap();
        assert_eq!(skin.emissive, LinearRgba::NONE, "skin must not carry fake constant emissive");

        let scr_h = pal.textured_unlit_screen(
            &mut images,
            &mut materials,
            RgbaSurface {
                width: 4,
                height: 4,
                rgba: vec![255; 64],
            },
        );
        let scr = materials.get(&scr_h).unwrap();
        assert!(scr.unlit);
        let lin = scr.base_color.to_linear();
        assert!(
            (lin.red - 1.35).abs() < 0.05,
            "textured_unlit_screen must apply 1.35x ACES pre-compensation, got {lin:?}"
        );
    }

    #[test]
    fn open_tapered_cylinder_triangles_wind_outward_matching_normals() {
        let mesh = open_tapered_cylinder_mesh(0.36, 0.20, 0.38, 16);
        let pos = match mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap() {
            bevy::render::mesh::VertexAttributeValues::Float32x3(v) => v,
            _ => panic!("expected Float32x3 positions"),
        };
        let nrm = match mesh.attribute(Mesh::ATTRIBUTE_NORMAL).unwrap() {
            bevy::render::mesh::VertexAttributeValues::Float32x3(v) => v,
            _ => panic!("expected Float32x3 normals"),
        };
        let idx = match mesh.indices().unwrap() {
            Indices::U32(v) => v,
            _ => panic!("expected U32 indices"),
        };
        assert!(!idx.is_empty());
        for tri in idx.chunks_exact(3) {
            let v0 = Vec3::from_array(pos[tri[0] as usize]);
            let v1 = Vec3::from_array(pos[tri[1] as usize]);
            let v2 = Vec3::from_array(pos[tri[2] as usize]);
            let face_n = (v1 - v0).cross(v2 - v0);
            let avg_n = (Vec3::from_array(nrm[tri[0] as usize])
                + Vec3::from_array(nrm[tri[1] as usize])
                + Vec3::from_array(nrm[tri[2] as usize]))
            .normalize_or_zero();
            assert!(
                face_n.dot(avg_n) > 0.0,
                "triangle {tri:?} winds inward (dot={}) against outward normal {avg_n:?}",
                face_n.dot(avg_n)
            );
        }
    }

    #[test]
    fn update_material_surface_mutates_image_in_place_and_marks_material_modified() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::asset::AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<Image>()
            .init_asset::<StandardMaterial>();

        let mat_h = {
            let mut meshes = app.world_mut().resource_mut::<Assets<Mesh>>();
            let mut pal = WorldPalette::new(&mut meshes);
            drop(meshes);
            app.world_mut().resource_scope(|world, mut images: Mut<Assets<Image>>| {
                world.resource_scope(|_, mut materials: Mut<Assets<StandardMaterial>>| {
                    pal.textured_unlit_screen(
                        &mut images,
                        &mut materials,
                        RgbaSurface {
                            width: 2,
                            height: 2,
                            rgba: vec![10, 20, 30, 255].repeat(4),
                        },
                    )
                })
            })
        };
        app.update();

        let updated = app.world_mut().resource_scope(|world, mut images: Mut<Assets<Image>>| {
            world.resource_scope(|_, mut materials: Mut<Assets<StandardMaterial>>| {
                WorldPalette::update_material_surface(
                    &mat_h,
                    &mut materials,
                    &mut images,
                    RgbaSurface {
                        width: 2,
                        height: 2,
                        rgba: vec![200, 100, 50, 255].repeat(4),
                    },
                )
            })
        });
        assert!(updated);
        app.update();

        let tex_h = app
            .world()
            .resource::<Assets<StandardMaterial>>()
            .get(&mat_h)
            .unwrap()
            .base_color_texture
            .clone()
            .unwrap();
        let img = app.world().resource::<Assets<Image>>().get(&tex_h).unwrap();
        assert_eq!(
            img.asset_usage,
            RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
            "updated image must retain MAIN_WORLD | RENDER_WORLD for live mutation"
        );
        assert_eq!(&img.data.as_ref().unwrap()[0..4], &[200, 100, 50, 255]);

        let mut modified_mat = false;
        let evs = app
            .world()
            .resource::<Events<AssetEvent<StandardMaterial>>>();
        let mut cursor = evs.get_cursor();
        for ev in cursor.read(evs) {
            if matches!(ev, AssetEvent::Modified { id } if *id == mat_h.id()) {
                modified_mat = true;
            }
        }
        assert!(
            modified_mat,
            "update_material_surface must touch StandardMaterial so Bevy refreshes the GPU bind group"
        );
    }

    #[test]
    fn parse_hex_rgb_handles_6byte_utf8_without_panic() {
        assert_eq!(parse_hex_rgb("Việt"), (220, 220, 220));
    }
}
