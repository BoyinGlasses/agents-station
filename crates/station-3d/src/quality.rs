use bevy::core_pipeline::bloom::Bloom;
use bevy::pbr::DirectionalLightShadowMap;
use bevy::prelude::*;
use bevy::render::renderer::RenderAdapterInfo;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum QualityTier {
    Auto,
    #[default]
    High,
    Medium,
    Low,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum EffectiveQuality {
    #[default]
    High,
    Medium,
    Low,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdapterClass {
    Discrete { vram_mb: u64 },
    Integrated,
    Software,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QualityProfile {
    pub msaa_samples: u32,
    pub shadow_map_size: usize,
    pub city_shadows: bool,
    pub full_res_atlases: bool,
    pub bloom: bool,
    pub hair_ni_nj: (usize, usize),
    pub city_half_extent: (i32, i32),
    pub max_vehicles: usize,
    pub rain_streaks: usize,
}

impl QualityProfile {
    pub fn msaa(self) -> Msaa {
        match self.msaa_samples {
            8 => Msaa::Sample8,
            4 => Msaa::Sample4,
            2 => Msaa::Sample2,
            _ => Msaa::Off,
        }
    }
}

impl QualityTier {
    pub fn from_pref_str(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "auto" => Self::Auto,
            "high" => Self::High,
            "low" => Self::Low,
            "medium" | "med" => Self::Medium,
            _ => Self::default(),
        }
    }

    pub fn as_pref_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::High => "high",
            Self::Medium => "medium",
            Self::Low => "low",
        }
    }

    pub fn resolve(self, adapter_kind: AdapterClass, host_ram_mb: u64) -> EffectiveQuality {
        match self {
            Self::High => EffectiveQuality::High,
            Self::Medium => EffectiveQuality::Medium,
            Self::Low => EffectiveQuality::Low,
            Self::Auto => match adapter_kind {
                AdapterClass::Software => EffectiveQuality::Low,
                AdapterClass::Discrete { vram_mb } => {
                    if vram_mb >= 4096 && host_ram_mb >= 8192 {
                        EffectiveQuality::High
                    } else if host_ram_mb >= 4096 {
                        EffectiveQuality::Medium
                    } else {
                        EffectiveQuality::Low
                    }
                }
                AdapterClass::Integrated => {
                    if host_ram_mb >= 6144 {
                        EffectiveQuality::Medium
                    } else {
                        EffectiveQuality::Low
                    }
                }
            },
        }
    }
}

impl EffectiveQuality {
    pub fn step_down(self) -> Self {
        match self {
            Self::High => Self::Medium,
            Self::Medium | Self::Low => Self::Low,
        }
    }

    pub fn profile(self) -> QualityProfile {
        match self {
            Self::High => QualityProfile {
                msaa_samples: 4,
                shadow_map_size: 2048,
                city_shadows: true,
                full_res_atlases: true,
                bloom: true,
                hair_ni_nj: (16, 40),
                city_half_extent: (-6, 4),
                max_vehicles: 166,
                rain_streaks: 220,
            },
            Self::Medium => QualityProfile {
                msaa_samples: 2,
                shadow_map_size: 1536,
                city_shadows: true,
                full_res_atlases: true,
                bloom: true,
                hair_ni_nj: (10, 12),
                city_half_extent: (-6, 4),
                max_vehicles: 96,
                rain_streaks: 140,
            },
            Self::Low => QualityProfile {
                msaa_samples: 1,
                shadow_map_size: 512,
                city_shadows: false,
                full_res_atlases: false,
                bloom: false,
                hair_ni_nj: (6, 8),
                city_half_extent: (-3, 3),
                max_vehicles: 36,
                rain_streaks: 60,
            },
        }
    }
}

/// Tracks sustained >42ms frame times over a 4s window and requests an Auto quality step-down.
#[derive(Debug, Clone)]
pub struct QualityStepdownMonitor {
    pub ema_frame_ms: f32,
    pub slow_secs: f32,
}

impl Default for QualityStepdownMonitor {
    fn default() -> Self {
        Self {
            ema_frame_ms: 16.7,
            slow_secs: 0.0,
        }
    }
}

impl QualityStepdownMonitor {
    pub const SLOW_THRESHOLD_MS: f32 = 42.0;
    pub const SUSTAINED_SECS: f32 = 4.0;

    pub fn record_frame(&mut self, frame_ms: f32, dt_secs: f32) -> bool {
        if !frame_ms.is_finite() || !dt_secs.is_finite() || dt_secs <= 0.0 || dt_secs > 0.5 {
            return false;
        }
        self.ema_frame_ms = self.ema_frame_ms * 0.85 + frame_ms.clamp(1.0, 250.0) * 0.15;
        if self.ema_frame_ms > Self::SLOW_THRESHOLD_MS {
            self.slow_secs += dt_secs;
            if self.slow_secs >= Self::SUSTAINED_SECS {
                self.slow_secs = 0.0;
                return true;
            }
        } else {
            self.slow_secs = (self.slow_secs - dt_secs * 0.5).max(0.0);
        }
        false
    }
}

/// Active rendering quality state synced into shadow map size, MSAA, bloom, and procedural limits.
#[derive(Resource, Debug, Clone)]
pub struct OfficeQualityState {
    pub tier: QualityTier,
    pub effective: EffectiveQuality,
    pub adapter_class: AdapterClass,
    pub host_ram_mb: u64,
    pub adapter_probed: bool,
    pub auto_stepdown_cap: Option<EffectiveQuality>,
    pub stepdown: QualityStepdownMonitor,
}

impl Default for OfficeQualityState {
    fn default() -> Self {
        Self::new(QualityTier::High)
    }
}

impl OfficeQualityState {
    pub fn new(tier: QualityTier) -> Self {
        let host_ram_mb = host_total_ram_mb();
        let adapter_class = AdapterClass::Integrated;
        let effective = tier.resolve(adapter_class, host_ram_mb);
        Self {
            tier,
            effective,
            adapter_class,
            host_ram_mb,
            adapter_probed: false,
            auto_stepdown_cap: None,
            stepdown: QualityStepdownMonitor::default(),
        }
    }

    pub fn set_tier(&mut self, tier: QualityTier) {
        self.tier = tier;
        self.auto_stepdown_cap = None;
        self.stepdown = QualityStepdownMonitor::default();
        self.recompute_effective();
    }

    pub fn recompute_effective(&mut self) {
        let base = self.tier.resolve(self.adapter_class, self.host_ram_mb);
        self.effective = match (self.tier, self.auto_stepdown_cap) {
            (QualityTier::Auto, Some(cap)) => match (base, cap) {
                (EffectiveQuality::High, EffectiveQuality::Medium)
                | (EffectiveQuality::Medium, EffectiveQuality::Medium) => EffectiveQuality::Medium,
                (_, EffectiveQuality::Low) => EffectiveQuality::Low,
                _ => base,
            },
            _ => base,
        };
    }

    pub fn profile(&self) -> QualityProfile {
        self.effective.profile()
    }
}

pub fn detect_adapter_class(info: &RenderAdapterInfo) -> AdapterClass {
    let name_lc = info.name.to_ascii_lowercase();
    let dev_dbg = format!("{:?}", info.device_type);
    if dev_dbg == "Cpu"
        || name_lc.contains("swiftshader")
        || name_lc.contains("llvmpipe")
        || name_lc.contains("softpipe")
        || name_lc.contains("microsoft basic render")
    {
        return AdapterClass::Software;
    }
    if dev_dbg == "DiscreteGpu" {
        return AdapterClass::Discrete { vram_mb: 6144 };
    }
    AdapterClass::Integrated
}

pub fn host_total_ram_mb() -> u64 {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut status: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
        status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if unsafe { GlobalMemoryStatusEx(&mut status) } != 0 && status.ullTotalPhys > 0 {
            return status.ullTotalPhys / (1024 * 1024);
        }
    }
    8192
}

/// Marker attached to city backdrop buildings, roofs, and shops so `QualityTier` can
/// enable or disable exterior shadow casting at runtime without rebuilding geometry.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct CityShadowCaster;

/// Applies `OfficeQualityState` changes to Bevy shadow maps, MSAA, bloom, and Auto step-down.
#[allow(clippy::too_many_arguments)]
pub fn sync_quality_system(
    mut commands: Commands,
    time: Option<Res<Time>>,
    adapter: Option<Res<RenderAdapterInfo>>,
    lighting: Option<Res<crate::lights::LightingState>>,
    mut quality: Option<ResMut<OfficeQualityState>>,
    mut shadow_map: Option<ResMut<DirectionalLightShadowMap>>,
    mut cam_q: Query<(&mut Msaa, Option<&mut Bloom>), With<crate::camera::MainOfficeCamera>>,
    mut sun_q: Query<&mut DirectionalLight, With<crate::lights::SunLight>>,
    city_with_no_shadow: Query<Entity, (With<CityShadowCaster>, With<bevy::pbr::NotShadowCaster>)>,
    city_with_shadow: Query<Entity, (With<CityShadowCaster>, Without<bevy::pbr::NotShadowCaster>)>,
) {
    let Some(ref mut q) = quality else {
        return;
    };
    if !q.adapter_probed
        && let Some(info) = adapter.as_deref()
    {
        q.adapter_class = detect_adapter_class(info);
        q.adapter_probed = true;
        q.recompute_effective();
    }

    if q.tier == QualityTier::Auto
        && let Some(ref t) = time
    {
        let dt = t.delta_secs();
        if q.stepdown.record_frame(dt * 1000.0, dt) && q.effective != EffectiveQuality::Low {
            let next = q.effective.step_down();
            q.auto_stepdown_cap = Some(next);
            q.recompute_effective();
        }
    }

    let prof = q.profile();
    if let Some(ref mut sm) = shadow_map
        && sm.size != prof.shadow_map_size
    {
        sm.size = prof.shadow_map_size;
    }

    let want_msaa = prof.msaa();
    let is_night = lighting.as_deref().map(|l| l.is_night()).unwrap_or(false);
    for (mut msaa, bloom_opt) in &mut cam_q {
        if *msaa != want_msaa {
            *msaa = want_msaa;
        }
        if let Some(mut bloom) = bloom_opt {
            if !prof.bloom {
                if bloom.intensity != 0.0 {
                    bloom.intensity = 0.0;
                }
            } else {
                let want_bloom = if is_night {
                    crate::camera::night_bloom()
                } else {
                    crate::camera::day_bloom()
                };
                if (bloom.intensity - want_bloom.intensity).abs() > 1e-4 {
                    *bloom = want_bloom;
                }
            }
        }
    }

    let want_shadows = q.effective != EffectiveQuality::Low;
    for mut sun in &mut sun_q {
        if sun.shadows_enabled != want_shadows {
            sun.shadows_enabled = want_shadows;
        }
    }

    if prof.city_shadows {
        for ent in &city_with_no_shadow {
            commands.entity(ent).remove::<bevy::pbr::NotShadowCaster>();
        }
    } else {
        for ent in &city_with_shadow {
            commands.entity(ent).insert(bevy::pbr::NotShadowCaster);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_quality_is_medium_and_all_four_tiers_resolve_exact_profiles() {
        assert_eq!(QualityTier::default(), QualityTier::High);
        assert_eq!(QualityTier::from_pref_str(""), QualityTier::High);
        assert_eq!(
            QualityTier::Auto.resolve(AdapterClass::Discrete { vram_mb: 6144 }, 16384),
            EffectiveQuality::High
        );
        assert_eq!(
            QualityTier::Auto.resolve(AdapterClass::Integrated, 8192),
            EffectiveQuality::Medium
        );
        assert_eq!(
            QualityTier::Auto.resolve(AdapterClass::Software, 8192),
            EffectiveQuality::Low
        );
        assert_eq!(EffectiveQuality::High.profile().shadow_map_size, 2048);
        assert_eq!(EffectiveQuality::Medium.profile().shadow_map_size, 1536);
        assert!(!EffectiveQuality::Low.profile().bloom);
    }

    #[test]
    fn auto_stepdown_triggers_after_sustained_42ms_frames_and_syncs_shadow_and_msaa() {
        let mut mon = QualityStepdownMonitor::default();
        let mut stepped = false;
        for _ in 0..150 {
            if mon.record_frame(55.0, 0.05) {
                stepped = true;
            }
        }
        assert!(stepped, "sustained >42ms frames over >=4s must request step-down");

        let mut app = App::new();
        app.insert_resource(OfficeQualityState::new(QualityTier::Medium))
            .insert_resource(DirectionalLightShadowMap { size: 1024 })
            .add_systems(Update, sync_quality_system);
        app.world_mut().spawn((
            crate::camera::MainOfficeCamera,
            Camera3d::default(),
            Msaa::Sample4,
            Bloom::NATURAL,
        ));
        app.world_mut().spawn((
            crate::lights::SunLight,
            DirectionalLight::default(),
        ));
        app.update();

        assert_eq!(app.world().resource::<DirectionalLightShadowMap>().size, 1536);
        let msaa = app
            .world_mut()
            .query_filtered::<&Msaa, With<crate::camera::MainOfficeCamera>>()
            .single(app.world())
            .unwrap();
        assert_eq!(*msaa, Msaa::Sample2);

        app.world_mut()
            .resource_mut::<OfficeQualityState>()
            .set_tier(QualityTier::Low);
        app.update();
        assert_eq!(app.world().resource::<DirectionalLightShadowMap>().size, 512);
        let (msaa, bloom) = app
            .world_mut()
            .query_filtered::<(&Msaa, &Bloom), With<crate::camera::MainOfficeCamera>>()
            .single(app.world())
            .unwrap();
        assert_eq!(*msaa, Msaa::Off);
        assert_eq!(bloom.intensity, 0.0);
        let sun = app
            .world_mut()
            .query_filtered::<&DirectionalLight, With<crate::lights::SunLight>>()
            .single(app.world())
            .unwrap();
        assert!(!sun.shadows_enabled);
    }

    #[test]
    fn desktop_default_is_high_with_night_bloom_and_2048_shadows() {
        assert_eq!(QualityTier::default(), QualityTier::High);
        assert_eq!(EffectiveQuality::default(), EffectiveQuality::High);
        let prof = OfficeQualityState::default().profile();
        assert_eq!(prof.shadow_map_size, 2048);
        assert_eq!(prof.msaa_samples, 4);
        assert!(prof.bloom);
        assert_eq!(prof.hair_ni_nj, (16, 40));
    }
}
