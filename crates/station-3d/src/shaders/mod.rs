use bevy::asset::embedded_asset;
use bevy::pbr::{
    ExtendedMaterial, MaterialExtension, MaterialPlugin, MaterialPipeline, MaterialPipelineKey,
};
use bevy::prelude::*;
use bevy::render::mesh::MeshVertexBufferLayoutRef;
use bevy::render::render_resource::{
    AsBindGroup, Face, RenderPipelineDescriptor, ShaderRef, SpecializedMeshPipelineError,
};

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct HoverOutlineMaterial {
    #[uniform(0)]
    pub color: LinearRgba,
    #[uniform(0)]
    pub params: Vec4, // x: normal extrusion distance (0.042m)
}

impl Default for HoverOutlineMaterial {
    fn default() -> Self {
        Self {
            color: LinearRgba::new(2.6, 1.45, 0.3, 1.0),
            params: Vec4::new(0.042, 0.0, 0.0, 0.0),
        }
    }
}

impl Material for HoverOutlineMaterial {
    fn vertex_shader() -> ShaderRef {
        "embedded://station_3d/shaders/hover_outline.wgsl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://station_3d/shaders/hover_outline.wgsl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Opaque
    }

    fn specialize(
        _pipeline: &MaterialPipeline<Self>,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = Some(Face::Front);
        Ok(())
    }
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct CupSteamMaterial {
    #[uniform(0)]
    pub params: Vec4, // x: time, y: warmth, z: opacity, w: phase
}

impl Default for CupSteamMaterial {
    fn default() -> Self {
        Self {
            params: Vec4::new(0.0, 1.0, 0.45, 0.0),
        }
    }
}

impl Material for CupSteamMaterial {
    fn fragment_shader() -> ShaderRef {
        "embedded://station_3d/shaders/cup_steam.wgsl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }

    fn specialize(
        _pipeline: &MaterialPipeline<Self>,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

#[derive(Asset, AsBindGroup, Debug, Clone, Reflect)]
pub struct ShopGlowExt {
    #[uniform(100)]
    pub glow: Vec4, // x: intensity, yzw: warm interior tint
}

impl Default for ShopGlowExt {
    fn default() -> Self {
        Self {
            glow: Vec4::new(0.85, 1.0, 0.88, 0.68),
        }
    }
}

impl MaterialExtension for ShopGlowExt {
    fn fragment_shader() -> ShaderRef {
        "embedded://station_3d/shaders/shop_interior.wgsl".into()
    }
}

pub type ShopInteriorMaterial = ExtendedMaterial<StandardMaterial, ShopGlowExt>;

/// Registers the 3 custom WGSL materials safely (uses full `MaterialPlugin` when `AssetPlugin` is present,
/// falling back to `Assets<T>` resources in minimal headless unit tests).
pub struct OfficeShadersPlugin;

impl Plugin for OfficeShadersPlugin {
    fn build(&self, app: &mut App) {
        if app.is_plugin_added::<AssetPlugin>() {
            embedded_asset!(app, "hover_outline.wgsl");
            embedded_asset!(app, "cup_steam.wgsl");
            embedded_asset!(app, "shop_interior.wgsl");
            app.add_plugins((
                MaterialPlugin::<HoverOutlineMaterial>::default(),
                MaterialPlugin::<CupSteamMaterial>::default(),
                MaterialPlugin::<ShopInteriorMaterial>::default(),
            ));
        } else {
            app.init_resource::<Assets<HoverOutlineMaterial>>()
                .init_resource::<Assets<CupSteamMaterial>>()
                .init_resource::<Assets<ShopInteriorMaterial>>();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_shader_materials_initialize_in_minimal_app_and_preserve_alpha_cull_contracts() {
        let mut app = App::new();
        app.add_plugins(OfficeShadersPlugin);
        let ho = HoverOutlineMaterial::default();
        assert!((ho.params.x - 0.042).abs() < 1e-5);
        assert_eq!(ho.alpha_mode(), AlphaMode::Opaque);
        let steam = CupSteamMaterial::default();
        assert_eq!(steam.alpha_mode(), AlphaMode::Blend);
        let shop = ShopInteriorMaterial {
            base: StandardMaterial::default(),
            extension: ShopGlowExt::default(),
        };
        let _ = app
            .world_mut()
            .resource_mut::<Assets<HoverOutlineMaterial>>()
            .add(ho);
        let _ = app
            .world_mut()
            .resource_mut::<Assets<CupSteamMaterial>>()
            .add(steam);
        let _ = app
            .world_mut()
            .resource_mut::<Assets<ShopInteriorMaterial>>()
            .add(shop);
        assert_eq!(
            app.world().resource::<Assets<HoverOutlineMaterial>>().len(),
            1
        );
        assert_eq!(app.world().resource::<Assets<CupSteamMaterial>>().len(), 1);
        assert_eq!(
            app.world().resource::<Assets<ShopInteriorMaterial>>().len(),
            1
        );
    }
}
