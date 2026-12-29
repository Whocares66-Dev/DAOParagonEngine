//! What a level's meshes are drawn with and how the camera is set up (dev/FEASIBILITY.md, "Decisions"): the game's
//! shaders ported family by family, each mesh carrying its [`Vanilla`] material ([`PathMaterials`]), which is put on
//! the entity as the mesh's `MeshMaterial3d` (the game's shader where its family is ported, Bevy's own material
//! otherwise). The forward camera renders in linear HDR.

use crate::render::material::character::DaoCharacter;
use crate::render::material::distortion::DaoDistortion;
use crate::render::material::sky::{DaoClouds, DaoCloudsParams, DaoSky, DaoSkyParams};
use crate::render::material::static_mesh::{DaoStatic, StaticInstance};
use crate::render::material::terrain::{DaoTerrain, DaoVista};
use crate::render::material::tree::DaoTree;
use crate::render::material::water::{DaoFlowingWater, DaoLava, DaoWater};
use bevy::camera::{CameraMainTextureUsages, Hdr};
use bevy::core_pipeline::prepass::DepthPrepass;
use bevy::light::ShadowFilteringMethod;
use bevy::mesh::MeshTag;
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::occlusion_culling::OcclusionCulling;
use bevy::render::render_resource::{TextureFormat, TextureFormatFeatureFlags, TextureUsages, WgpuFeatures};
use bevy::render::renderer::{RenderAdapter, RenderDevice};
use bevy::render::view::{DebandDither, Msaa, Tonemapping};

pub struct RenderPathPlugin;

impl Plugin for RenderPathPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(crate::world::level::live_material::rebind)
            .init_resource::<AreaLight>()
            .init_resource::<AreaLook>()
            .add_plugins(ExtractResourcePlugin::<AreaLook>::default())
            .init_resource::<FogOverride>()
            .init_resource::<AreaLayout>()
            .init_resource::<SkyRedraw>()
            .init_resource::<crate::render::material::scene_fog::SceneFogs>()
            .add_message::<SetFogOverride>()
            // The area's ambient light is given by the vanilla shader itself, so Bevy's own is only for the stand-in
            // materials.
            .insert_resource(GlobalAmbientLight {
                color: Color::WHITE,
                brightness: 0.3,
                affects_lightmapped_meshes: false,
            })
            .add_systems(
                Update,
                (
                    set_up_cameras,
                    (atmosphere_sets.pipe(script_atmosphere), update_sky)
                        .chain()
                        .after(crate::frame::WorldPassSet)
                        .before(crate::frame::ModeUpdateSet),
                ),
            )
            // Attach `MeshMaterial3d` after all `Update` figure spawns/redraws (such as `CutsceneDressSet`
            // redrawing the hero when a conversation begins) so newly spawned meshes render on the same frame,
            // and before static-instance reclamation, anisotropy updates, asset events, and transform propagation.
            .add_systems(
                PostUpdate,
                apply_materials
                    .before(TransformSystems::Propagate)
                    .before(bevy::asset::AssetEventSystems),
            );
        crate::render::volumetric_fog::register(app);
        crate::render::sun_shafts::register(app);
        crate::render::sun_glare::register(app);
        crate::render::distance_blur::register(app);
        crate::render::practical_lights::register(app);
        crate::render::ssr::register(app);
    }
}

/// The light an area gives every surface in it, as the game's files say: its ambient colour
/// (g_vLightParams[4], in the game's gamma space).
#[derive(Resource, Clone, Copy, Default, Debug)]
pub struct AreaLight {
    pub ambient: Vec3,
}

/// What a level's layout (`<level>.arl`) says of its look: the sun, the fog, the
/// sky and the water. Colours are stored in sanitized authored gamma space (`atmosphere.rs`); the
/// sun's direction is the way its light travels in the level's space (Z up).
#[derive(Resource, ExtractResource, Clone, Copy, Default, Debug)]
#[extract_app(RenderApp)]
pub struct AreaLook {
    /// The sun on level meshes (direction, the way the light travels, and colour): a chunked area's
    /// alone (LightManager's GetSun 0x004625D0; a room level's is black, lib-agent-2, #78).
    pub sun: Option<(Vec3, Vec3)>,
    /// The sun on figures: the same direction, its colour EnvAreaSunlightColorChar; none in a room level.
    pub sun_char: Option<(Vec3, Vec3)>,
    /// Colour, intensity (per metre) and cap.
    pub fog: Option<(Vec3, f32, f32)>,
    /// `AtmoFogTacticalMultiplier`: scales fog intensity in tactical view (`SceneCutoff` / `RoofFade`, `1.0` normal to `0.0` tactical; defaults to `0.2` per `AtmosphereSky::SetDefaults`).
    pub fog_tactical_multiplier: Option<f32>,
    /// The sky's constants, where the level has a sky dome.
    pub sky: Option<DaoSkyParams>,
    /// True when the loaded sky dome draws a solar celestial body (`sky.psh` with a `*sun*`
    /// `CelestialBody` texture such as `DefaultSun.dds`), excluding night moons and Fade tears.
    pub sky_has_sun: bool,
    /// The clouds' constants, where the level has a sky dome.
    pub clouds: Option<DaoCloudsParams>,
    /// The sky constants the water reads (mml_vSkyParams), whether or not the level has a dome.
    pub water_sky: DaoSkyParams,
    /// mml_vWaterFogParams: x the density, y the least kept.
    pub water_fog: Vec4,
}

/// A fog the atmosphere is given over the area's own: the record `Graphics::SetFogOverride` (0x005389B0) copies into
/// its globals (0x005389BE sets the flag 0x00C31882, then colour at 0x00C318B0, intensity 0x00C318C0, cap 0x00C318C4,
/// zenith 0x00C318C8), a cutscene's SetFog action's (`ActionSetFog::Update` passes it, `Reset` passes none).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FogRecord {
    pub colour: Vec3,
    pub intensity: f32,
    pub cap: f32,
    /// In degrees, as the area's AtmoFogZenith is (`AtmosphereSky::Recompute` turns it to radians, x 0.01745328).
    pub zenith: f32,
}

/// The fog override asked for, or none (`SetFogOverride`'s null): what a cutscene gives (conversation/cutscene.rs).
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub struct SetFogOverride(pub Option<FogRecord>);

/// The atmosphere's fog override (flag 0x00C31882 and the record): while one stands, `UpdateSky` (0x00538FA0 at
/// 0x00538FFC) puts it over the area's atmosphere each frame and recomputes, so the area's own fog does not show.
#[derive(Resource, Default, Debug)]
pub struct FogOverride(pub Option<FogRecord>);

/// The fog's tactical multiplier where the area's look gives none: what `AtmosphereSky::SetDefaults` (0x0055C910)
/// leaves in `fogTacticalMultiplier`.
const DEFAULT_FOG_TACTICAL_MULTIPLIER: f32 = 0.2;

/// Measured red-channel mean sum of DAO's shared `SB03` cloud dome noise maps
/// (`SB03_BCloud` 0.384 + `SB03_Cloud` 0.322 + `SB03_perlin` 0.501), matching `a + b + n` in
/// `dao_clouds.wesl`.
const CLOUD_NOISE_SUM_MEAN: f32 = 1.207;
/// `dao_clouds.wesl` elevation threshold below which clouds fade toward the horizon (`h` ramp).
const CLOUD_HORIZON_ELEVATION_CUTOFF: f32 = 0.3;
/// `dao_clouds.wesl` horizon fade slope (`-1.0 / 0.3`).
const CLOUD_HORIZON_FADE_SLOPE: f32 = -3.333_333_3;
/// `dao_clouds.wesl` horizon thickness reduction (`-0.5 * h`).
const CLOUD_HORIZON_THICKNESS_FALLOFF: f32 = 0.5;
/// `dao_clouds.wesl` horizon sharpness asymptote (`sharpness + h * (1.2 - sharpness)`).
const CLOUD_HORIZON_BASE_TARGET: f32 = 1.2;
/// Expected sky transmittance below which crepuscular shafts & lens flare stay off (opaque
/// overcast, rainy nights like Vigil's Keep `vgk100d` at `0.003`, blizzards, and Blight smoke at `0.198`).
const CLOUD_CLEAR_MIN: f32 = 0.20;
/// Expected sky transmittance at which shafts & lens flare reach full strength (clear/partly-cloudy skies).
const CLOUD_CLEAR_FULL: f32 = 0.30;

impl AreaLook {
    /// A sky and a usable environmental sun. Enclosed terrain can light figures independently.
    pub(crate) fn outdoor_sun(&self) -> Option<(Vec3, Vec3)> {
        self.sky.as_ref()?;
        self.sun.filter(Self::usable_sun)
    }

    /// Estimates `[0, 1]` transmittance of direct celestial light through DAO's cloud layer
    /// (`dao_clouds.wesl`: `alpha = (1 - base^thickness) * opacity` at the sun/moon's elevation
    /// `up`, using the measured `1.207` mean of DAO's shared `SB03` cloud/Perlin noise maps).
    /// Returns `0.0` under opaque overcast, rainy storms, blizzards, or Blight smoke (`clear <= 0.20`,
    /// e.g. Vigil's Keep night `vgk100d` at `0.003`, blizzards at `0.06..0.16`, Blight smoke at `0.198`),
    /// passes partly-cloudy moonlit nights (Party Camp `brc999d` / Ostagar Night `ost000a` at `0.258`),
    /// and reaches `1.0` for clear and partly-cloudy skies (`clear >= 0.30`).
    pub(crate) fn cloud_sun_transmission(&self) -> f32 {
        let Some(clouds) = self.clouds.as_ref() else {
            return 1.0;
        };
        if clouds.opacity.y > 0.5 {
            return 0.0;
        }
        let density = clouds.cloud[0].x;
        let sharpness = clouds.cloud[0].y.max(0.0);
        let opacity = clouds.opacity.x.clamp(0.0, 1.0);
        // `dao_clouds.wesl`: h = saturate((up - 0.3) * -3.33333325), evaluated at the sun/moon's
        // elevation `up = (-sun_dir_game).z` (sun_dir_game is the light-travel vector in Z-up space).
        let up = self
            .sun
            .map(|(dir, _)| (-dir.normalize_or(Vec3::NEG_Z)).z.clamp(0.0, 1.0))
            .unwrap_or(1.0);
        let h = ((up - CLOUD_HORIZON_ELEVATION_CUTOFF) * CLOUD_HORIZON_FADE_SLOPE).clamp(0.0, 1.0);
        let thickness = (CLOUD_NOISE_SUM_MEAN - density - CLOUD_HORIZON_THICKNESS_FALLOFF * h).max(0.0);
        let base = (sharpness + h * (CLOUD_HORIZON_BASE_TARGET - sharpness)).max(0.0);
        let cloud_alpha = if thickness <= 0.0 || base >= 1.0 {
            0.0
        } else if base <= 0.0 {
            opacity
        } else {
            (1.0 - base.powf(thickness)) * opacity
        };
        let clear = (1.0 - cloud_alpha).clamp(0.0, 1.0);
        crate::render::sun_shafts::smoothstep(CLOUD_CLEAR_MIN, CLOUD_CLEAR_FULL, clear)
    }

    /// An unoccluded outdoor sun or moon suitable for crepuscular light shafts (sunlight by day,
    /// moonlight on clear/partly-cloudy nights like Party Camp). Excludes room levels, Fade skies
    /// (`fadesky.psh`), and opaque overcast/storm/Blight cloud cover where the light source cannot
    /// pierce the clouds (e.g. Vigil's Keep rainy night `vgk100d`).
    pub(crate) fn celestial_shaft_light(&self) -> Option<(Vec3, Vec3)> {
        let sky = self.sky.as_ref()?;
        if sky.disc_toward.w > 0.5 {
            return None;
        }
        let (dir, rgb) = self.outdoor_sun()?;
        let clear = self.cloud_sun_transmission();
        if clear <= 1e-4 {
            return None;
        }
        let scale = if clear >= 0.9999 { 1.0 } else { clear.powf(1.0 / 2.2) };
        Some((dir, rgb * scale))
    }

    /// A daytime sun sky dome (`sky_has_sun`) with a usable, unoccluded environmental sun.
    /// Excludes room levels, night/moon skies (`sb_night`), Fade skies/tears (`fadesky.psh` /
    /// `fx_sb_tear`), and opaque overcast/Blight smoke cloud cover.
    pub(crate) fn daytime_sun(&self) -> Option<(Vec3, Vec3)> {
        self.sky_has_sun.then(|| self.celestial_shaft_light()).flatten()
    }

    /// Enclosed terrain can light figures independently of the level. Outdoors a moonless sky
    /// leaves the shadow maps to practical lights, even where figures have their own colour.
    pub(crate) fn terrain_shadow_direction(&self) -> Option<Vec3> {
        let source = if self.sky.is_some() { self.sun } else { self.sun_char };
        source.filter(Self::usable_sun).map(|(direction, _)| direction)
    }

    fn usable_sun(&(direction, rgb): &(Vec3, Vec3)) -> bool {
        let len_sq = direction.length_squared();
        rgb.is_finite() && rgb.max_element() > 1e-4 && len_sq.is_finite() && len_sq > 1e-8
    }

    /// The fog in force: the override's where one stands, else the area's own (colour, intensity, cap).
    pub fn fog_now(&self, over: &FogOverride) -> Option<(Vec3, f32, f32)> {
        over.0.map(|f| (f.colour, f.intensity, f.cap)).or(self.fog)
    }

    /// The fog in force scaled by `AtmoFogTacticalMultiplier` for the camera's roof-fade cutoff
    /// (`SceneCutoff`, `camera->GetFloat13C()`: `1.0` below cutoff to `0.0` in overhead tactical view),
    /// matching `AtmosphereSky::Recompute` (0x0055BFA0): `min_fog = mult * intensity; fog = blend * (intensity - min_fog) + min_fog`.
    ///
    /// An override's intensity is the multiplier's share alone, whatever the camera's blend: `ISceneInstance::UpdateSky`
    /// (0x00538FA0) writes the record's colour, intensity, cap and zenith over the block and recomputes it with a blend
    /// of 0 (`atmosphere->Recompute(owner, 0.0f, ..)`), so the fog is `min_fog`; the record gives no multiplier, and
    /// the block's own stands.
    pub fn fog_for_blend(&self, over: &FogOverride, fog_blend: f32) -> Option<(Vec3, f32, f32)> {
        let mult = self.fog_tactical_multiplier.unwrap_or(DEFAULT_FOG_TACTICAL_MULTIPLIER);
        if let Some(f) = over.0 {
            return Some((f.colour, mult * f.intensity, f.cap));
        }
        let (colour, intensity, cap) = self.fog?;
        let min_fog = mult * intensity;
        let scaled = fog_blend.clamp(0.0, 1.0) * (intensity - min_fog) + min_fog;
        Some((colour, scaled, cap))
    }
}

/// The level's layout as its load read it (`spawn_level`), none before a level or where its file did not load: what a
/// script's atmosphere sets are written over ([`script_atmosphere`]).
#[derive(Resource, Default)]
pub struct AreaLayout(pub Option<paragon_assets::LevelLayout>);

/// Set when the area's look was made again from its live atmosphere: [`update_sky`] then writes the fog in force to the
/// materials, whether or not an override stands, and clears it.
#[derive(Resource, Default)]
pub struct SkyRedraw(pub bool);

/// The area's live atmosphere as a script set it (`SetAtmosphere` 0x00664A10, `SetAtmosphereRGB` 0x00664D60,
/// `ResetAtmosphere` 0x00664E80: each marks the live block changed, +0x84, and `UpdateSky` 0x00538FA0 draws from it):
/// when the sets on the controlled creature's area change, or a new level's layout comes while sets stand, the area's
/// look is made again from the layout with the sets over it (core's `rendering::atmosphere::live_value`), the sky
/// dome's, the clouds', and the water's sky constants (`mml_vSkyParams[0..3]`, `ISceneInstance::UpdateSky` 0x00538FA0)
/// take their constants, and [`update_sky`] is told to write the fog. Not written: the water's own fog constants
/// (`mml_vWaterFogParams`, which `SetAtmosphere` 0x00664A10 has no case for) and the trees' and effects' materials,
/// which keep the look they were made with. The sets are read from the rules by [`atmosphere_sets`]; none where there
/// are no rules.
fn script_atmosphere(
    In(sets): In<Option<Vec<(i32, [f32; 3])>>>,
    layout: Res<AreaLayout>,
    mut applied: Local<Vec<(i32, [f32; 3])>>,
    mut look: ResMut<AreaLook>,
    mut redraw: ResMut<SkyRedraw>,
    mut skies: ResMut<Assets<DaoSky>>,
    mut clouds: ResMut<Assets<DaoClouds>>,
    mut waters: ResMut<Assets<DaoWater>>,
) {
    let Some(sets) = sets else { return };
    let sets = sets.as_slice();
    let same = sets == applied.as_slice();
    // Nothing set and nothing to undo: the look is the layout's own, as the load made it.
    if same && (!layout.is_changed() || sets.is_empty()) {
        return;
    }
    *applied = sets.to_vec();
    let Some(level) = layout.0.as_ref() else { return };
    let sky_has_sun = look.sky_has_sun;
    let fade_sky = look.sky.map_or(0.0, |s| s.disc_toward.w);
    let clouds_opacity = look.clouds.map(|c| c.opacity);
    *look = crate::world::level::lights::area_look_live(level, sets);
    look.sky_has_sun = sky_has_sun;
    if let Some(sky) = look.sky.as_mut() {
        sky.disc_toward.w = fade_sky;
    }
    if let (Some(dst), Some(op)) = (look.clouds.as_mut(), clouds_opacity) {
        dst.opacity.x = op.x;
        dst.opacity.y = op.y;
    }
    if let Some(sky) = look.sky {
        for (_, m) in skies.iter_mut() {
            let fade_sky = m.params.disc_toward.w;
            let room_fade = m.params.params[4].y;
            let horizon_clip = m.params.fog.y;
            m.params = sky;
            m.params.disc_toward.w = fade_sky;
            m.params.params[4].y = room_fade;
            m.params.fog.y = horizon_clip;
        }
    }
    if let Some(made) = look.clouds {
        for (_, m) in clouds.iter_mut() {
            // The material's own opacity multiplier (x) and FadeClouds flag (y) stay.
            let room_fade = m.params.sky.params[4].y;
            let horizon_clip = m.params.sky.fog.y;
            m.params.sky = made.sky;
            m.params.sky.params[4].y = room_fade;
            m.params.sky.fog.y = horizon_clip;
            m.params.cloud = made.cloud;
        }
    }
    let [sky0, sky1, sky2, sky3, _] = look.water_sky.params;
    let water_sky = [sky0, sky1, sky2, sky3];
    let dirty_waters: Vec<AssetId<DaoWater>> = waters
        .iter()
        .filter_map(|(id, m)| (m.params.sky != water_sky).then_some(id))
        .collect();
    for id in dirty_waters {
        if let Some(mut m) = waters.get_mut(id) {
            m.params.sky = water_sky;
        }
    }
    redraw.0 = true;
}

/// The live atmosphere's sets on the controlled creature's area (`GetControlledArea`, core's
/// `party::selection::get_controlled_area`), for [`script_atmosphere`]; none where there are no rules.
fn atmosphere_sets(
    interface: Option<Res<paragon_core::gui::Interface>>,
    party: Option<Res<paragon_core::game::party::PartyData>>,
    table: Option<Res<paragon_core::world::state::object_table::Objects>>,
    objects: Query<&paragon_core::world::state::object::Object>,
    places: Query<&paragon_core::world::state::object::place::Place>,
) -> Option<Vec<(i32, [f32; 3])>> {
    use paragon_core::game::party::selection::controlled;
    use paragon_core::world::state::object::ObjectType;

    let (interface, party, table) = (interface?, party?, table?);
    let area = (|| {
        if party.membership.active().is_empty() {
            return None;
        }
        let creature = table.entity(controlled(&party))?;
        if objects.get(creature).ok()?.kind != ObjectType::Creature {
            return None;
        }
        let area = places.get(creature).ok()?.area;
        (objects.get(table.entity(area)?).ok()?.kind == ObjectType::Area).then_some(area)
    })();
    Some(interface.atmosphere_of(area).to_vec())
}

/// Takes the fog in force to what draws with it (`UpdateSky` 0x00538FA0 applies the live atmosphere every frame, and
/// `Graphics::SetFogOverride` 0x005389B0 a cutscene's over it): the level's row of the scenes' fog
/// ([`SceneFogs`](crate::render::material::scene_fog::SceneFogs)), which the level's static, terrain, vista, tree,
/// character, water and VFX materials read, so none of them is touched (#597: a script animating the atmosphere or
/// tactical zoom fog scaling had every one of them modified each tick); and, when a cutscene gives or ends an
/// override, or the area's look comes or is made again ([`SkyRedraw`]), the colour, cap and zenith of both the sky dome and the clouds.
fn update_sky(
    mut asked: MessageReader<SetFogOverride>,
    mut over: ResMut<FogOverride>,
    look: Res<AreaLook>,
    cutoff: Option<Res<crate::camera::cutoff::SceneCutoff>>,
    split_blend: Option<Res<crate::camera::projection::SplitBlend>>,
    mut redraw: ResMut<SkyRedraw>,
    mut fogs: ResMut<crate::render::material::scene_fog::SceneFogs>,
    mut skies: ResMut<Assets<DaoSky>>,
    mut clouds: ResMut<Assets<DaoClouds>>,
) {
    let fog_blend = cutoff.map_or(1.0, |c| c.0);
    let split = split_blend.map_or(0.0, |b| b.0);
    // A new area's look matters only while an override stands (the sky dome is made with the area's own otherwise).
    let mut changed = look.is_changed() && over.0.is_some();
    // A script changed the area's live atmosphere: the fog in force is written whether or not an override stands.
    if redraw.0 {
        redraw.0 = false;
        changed = true;
    }
    for SetFogOverride(record) in asked.read() {
        if over.0 != *record {
            over.0 = *record;
            changed = true;
        }
    }
    let fog = look.fog_for_blend(&over, fog_blend);
    let fallback_colour = over.0.map_or(look.water_sky.fog_colour.truncate(), |f| f.colour);
    let row = crate::render::material::scene_fog::SceneFogRow::for_level(fog, fallback_colour, split);
    // The scene's row, marked changed only where it changes: no work in a still atmosphere, and no material handles
    // are dirtied on animated skies or tactical camera zoom.
    if fogs
        .bypass_change_detection()
        .set_row(crate::render::material::scene_fog::FogScene::Level, row)
    {
        fogs.set_changed();
    }
    if !changed {
        return;
    }
    // The sky dome: its colour (alpha 1), one less the cap and the zenith in radians (`sky_params`), written
    // unconditionally on override changes and redraws to match `ISceneInstance::UpdateSky` (0x00538FA0) and
    // `AtmosphereSky::Recompute` (0x0055BFA0), which populate `fog[0]` and `fog[1]` even when `AtmoFogIntensity <= 0`
    // (`look.fog` is `None`).
    let (colour, one_less_cap, zenith) = if let Some(f) = over.0 {
        (f.colour, 1.0 - f.cap, f.zenith.to_radians())
    } else {
        let base = look.sky.unwrap_or(look.water_sky);
        (base.fog_colour.truncate(), base.fog.x, base.fog.z)
    };
    let apply = |sky: &mut DaoSkyParams| {
        sky.fog_colour = colour.extend(1.0);
        sky.fog.x = one_less_cap;
        sky.fog.z = zenith;
    };
    for (_, m) in skies.iter_mut() {
        apply(&mut m.params);
    }
    for (_, m) in clouds.iter_mut() {
        apply(&mut m.params.sky);
    }
}

/// A mesh's vanilla material: the game's shader where its family is ported, a stand-in otherwise.
#[derive(Clone, Debug)]
pub enum Vanilla {
    Static(Handle<DaoStatic>),
    Character(Handle<DaoCharacter>),
    Terrain(Handle<DaoTerrain>),
    Sky(Handle<DaoSky>),
    Clouds(Handle<DaoClouds>),
    Vista(Handle<DaoVista>),
    Distortion(Handle<DaoDistortion>),
    Water(Handle<DaoWater>),
    FlowingWater(Handle<DaoFlowingWater>),
    Lava(Handle<DaoLava>),
    Tree(Handle<DaoTree>),
    Standard(Handle<StandardMaterial>),
}

/// A mesh's material.
#[derive(Component, Clone, Debug)]
pub struct PathMaterials {
    pub vanilla: Vanilla,
    /// The mesh's row of the static materials' storage buffer (`StaticInstance`), set as its `MeshTag`.
    pub instance: Option<u32>,
    /// Private-copy state shared by orthogonal per-mesh material overrides (camera/LOD fade and glow/darkness tint).
    /// Stored inline (boxed, so `None` costs one pointer) so fade and tint systems that borrow `&mut PathMaterials`
    /// always share one private clone and see each other's updates immediately within the same frame.
    pub(crate) override_state: Option<Box<crate::render::material_fade::MaterialOverride>>,
}

/// A material override may still be bound while the mesh's path material changes.
pub(super) fn material_handles<'a, M: bevy::pbr::Material>(
    path: &'a Handle<M>,
    bound: Option<&'a MeshMaterial3d<M>>,
) -> impl Iterator<Item = &'a Handle<M>> {
    std::iter::once(path).chain(bound.map(|bound| &bound.0).filter(|&handle| handle != path))
}

impl PathMaterials {
    pub(crate) fn new(vanilla: Vanilla, instance: Option<u32>) -> Self {
        Self {
            vanilla,
            instance,
            override_state: None,
        }
    }

    /// A sitter owns its material permanently. Keep any face data local to that same copy.
    #[cfg(feature = "gui")]
    pub(crate) fn bind_private_character(entity: &mut EntityCommands, handle: &Handle<DaoCharacter>) {
        entity.insert((
            Self::new(Vanilla::Character(handle.clone()), None),
            MeshMaterial3d(handle.clone()),
        ));
        let own = handle.clone();
        entity
            .entry::<crate::render::material::character::FaceHead>()
            .and_modify(move |mut face| face.material = own);
    }

    /// The authored character material before any active fade or glow/darkness override cloned it, when the mesh is
    /// currently bound to that private clone: what an effect's remote material must reach alongside the active clone.
    pub(crate) fn original_character(&self) -> Option<&Handle<DaoCharacter>> {
        let ov = self.override_state.as_deref()?;
        if !crate::render::material_fade::same_vanilla(&self.vanilla, &ov.own) {
            return None;
        }
        match &ov.original {
            Vanilla::Character(h) => Some(h),
            _ => None,
        }
    }
}

/// The camera the game is drawn with (extracted: the distortion mask draws for it, distortion_mask.rs).
#[derive(Component, bevy::render::extract_component::ExtractComponent, Clone)]
#[extract_app(bevy::render::RenderApp)]
pub struct PathCamera;

/// Marks a mesh whose initial [`PathMaterials`] has already been materialized into its concrete `MeshMaterial3d`.
#[derive(Component, Clone, Copy)]
#[component(storage = "SparseSet")]
pub(crate) struct AppliedMaterial;

/// Inserts `extra`, `materials`, its concrete `MeshMaterial3d` / `MeshTag`, and its initial shadow
/// classification (`Sorted` + `CastsShadow` or `NotShadowCaster`) in a single ECS command so newly spawned meshes
/// land directly in their final table instead of migrating across empty intermediate tables on later frames.
pub(crate) fn insert_rendered_mesh(
    entity: &mut EntityCommands,
    extra: impl Bundle,
    materials: PathMaterials,
    casts_shadow: bool,
) {
    use crate::render::shadow::{CastsShadow, Sorted};
    let tag = materials.instance.map(MeshTag::with_type::<StaticInstance>);
    let vanilla = materials.vanilla.clone();
    if casts_shadow {
        insert_material(entity, vanilla, tag, (extra, materials), (Sorted, CastsShadow));
    } else {
        insert_material(
            entity,
            vanilla,
            tag,
            (extra, materials),
            (Sorted, bevy::light::NotShadowCaster),
        );
    }
}

fn insert_material(
    entity: &mut EntityCommands,
    vanilla: Vanilla,
    tag: Option<MeshTag>,
    before: impl Bundle,
    after: impl Bundle,
) {
    fn insert(
        entity: &mut EntityCommands,
        before: impl Bundle,
        material: impl Bundle,
        tag: Option<MeshTag>,
        after: impl Bundle,
    ) {
        if let Some(tag) = tag {
            entity.insert((before, material, tag, AppliedMaterial, after));
        } else {
            entity.insert((before, material, AppliedMaterial, after));
        }
    }

    match vanilla {
        Vanilla::Static(m) => insert(entity, before, MeshMaterial3d(m), tag, after),
        Vanilla::Character(m) => insert(entity, before, MeshMaterial3d(m), tag, after),
        Vanilla::Terrain(m) => insert(entity, before, MeshMaterial3d(m), tag, after),
        Vanilla::Sky(m) => insert(entity, before, MeshMaterial3d(m), tag, after),
        Vanilla::Clouds(m) => insert(entity, before, MeshMaterial3d(m), tag, after),
        Vanilla::Vista(m) => insert(entity, before, MeshMaterial3d(m), tag, after),
        Vanilla::Distortion(m) => insert(
            entity,
            before,
            crate::render::distortion_mask::DistortionDraw(m),
            tag,
            after,
        ),
        Vanilla::Water(m) => insert(entity, before, MeshMaterial3d(m), tag, after),
        Vanilla::FlowingWater(m) => insert(entity, before, MeshMaterial3d(m), tag, after),
        Vanilla::Lava(m) => insert(entity, before, MeshMaterial3d(m), tag, after),
        Vanilla::Tree(m) => insert(entity, before, MeshMaterial3d(m), tag, after),
        Vanilla::Standard(m) => insert(entity, before, MeshMaterial3d(m), tag, after),
    }
}

/// Puts each mesh's material on its entity as the `MeshMaterial3d` of its kind, as it is given or changed.
#[allow(clippy::type_complexity)]
pub(crate) fn apply_materials(
    mut commands: Commands,
    added: Query<
        (
            Entity,
            Ref<PathMaterials>,
            Has<AppliedMaterial>,
            Option<&MeshMaterial3d<DaoStatic>>,
            Option<&MeshMaterial3d<DaoCharacter>>,
            Option<&MeshMaterial3d<StandardMaterial>>,
        ),
        Changed<PathMaterials>,
    >,
) {
    for (entity, materials, applied, cur_static, cur_char, cur_std) in &added {
        if materials.is_added() && applied {
            let already_matches = match &materials.vanilla {
                Vanilla::Static(h) => cur_static.is_some_and(|c| c.0.id() == h.id()),
                Vanilla::Character(h) => cur_char.is_some_and(|c| c.0.id() == h.id()),
                Vanilla::Standard(h) => cur_std.is_some_and(|c| c.0.id() == h.id()),
                _ => true,
            };
            if already_matches {
                continue;
            }
        }
        let has_static = cur_static.is_some();
        let has_char = cur_char.is_some();
        let has_std = cur_std.is_some();
        let mut entity = commands.entity(entity);
        let same_family = (has_static && matches!(materials.vanilla, Vanilla::Static(_)))
            || (has_char && matches!(materials.vanilla, Vanilla::Character(_)))
            || (has_std && matches!(materials.vanilla, Vanilla::Standard(_)));
        if has_static && materials.instance.is_none() {
            entity.remove::<bevy::mesh::MeshTag>();
        }
        if !same_family {
            entity.remove::<(
                MeshMaterial3d<DaoStatic>,
                MeshMaterial3d<DaoCharacter>,
                MeshMaterial3d<DaoTerrain>,
                MeshMaterial3d<DaoSky>,
                MeshMaterial3d<DaoClouds>,
                MeshMaterial3d<DaoVista>,
                crate::render::distortion_mask::DistortionDraw,
                MeshMaterial3d<DaoWater>,
                MeshMaterial3d<DaoFlowingWater>,
                MeshMaterial3d<DaoLava>,
                MeshMaterial3d<DaoTree>,
                MeshMaterial3d<StandardMaterial>,
            )>();
        }
        let tag = materials.instance.map(MeshTag::with_type::<StaticInstance>);
        insert_material(&mut entity, materials.vanilla.clone(), tag, (), ());
    }
}

/// The HDR scene, authored blends, distortion mask and depth prepass must agree on the sample count.
fn common_msaa_flags(flags: impl Fn(TextureFormat) -> TextureFormatFeatureFlags) -> Option<TextureFormatFeatureFlags> {
    let resolved = flags(TextureFormat::Rgba16Float) & flags(crate::render::distortion_mask::MASK_FORMAT);
    if !resolved.contains(TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE) {
        return None;
    }
    Some(
        resolved
            & flags(crate::render::material::effects::AUTHORED_FORMAT)
            & flags(bevy::core_pipeline::core_3d::CORE_3D_DEPTH_FORMAT),
    )
}

fn supported_msaa(requested: u32, flags: impl Fn(TextureFormat) -> TextureFormatFeatureFlags) -> Msaa {
    let Some(common) = common_msaa_flags(flags) else {
        return Msaa::Off;
    };
    [Msaa::Sample8, Msaa::Sample4, Msaa::Sample2]
        .into_iter()
        .find(|msaa| msaa.samples() <= requested && common.sample_count_supported(msaa.samples()))
        .unwrap_or(Msaa::Off)
}

fn supported_sample_counts(flags: impl Fn(TextureFormat) -> TextureFormatFeatureFlags) -> Vec<i32> {
    let mut counts = vec![0];
    if let Some(common) = common_msaa_flags(flags) {
        for msaa in [Msaa::Sample2, Msaa::Sample4, Msaa::Sample8] {
            if common.sample_count_supported(msaa.samples()) {
                counts.push(msaa.samples() as i32);
            }
        }
    }
    counts
}

#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct GameMsaa<'w> {
    adapter: Option<Res<'w, RenderAdapter>>,
    device: Option<Res<'w, RenderDevice>>,
    enhancements: Option<Res<'w, crate::render::enhancements::GraphicsEnhancements>>,
    super_resolution: Option<Res<'w, crate::render::super_resolution::SuperResolutionSupport>>,
}

impl GameMsaa<'_> {
    fn format_flags(&self, format: TextureFormat) -> TextureFormatFeatureFlags {
        let features = self.device.as_ref().map_or_default(|d| d.features());
        if features.contains(WgpuFeatures::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES)
            && let Some(adapter) = &self.adapter
        {
            adapter.get_texture_format_features(format).flags
        } else {
            format.guaranteed_format_features(features).flags
        }
    }

    /// Returns the hardware-supported MSAA sample counts (e.g. `[0, 2, 4]` on macOS Metal),
    /// or `None` when no render device is present (headless tests).
    pub(crate) fn supported_samples(&self) -> Option<Vec<i32>> {
        self.device.as_ref()?;
        Some(supported_sample_counts(|format| self.format_flags(format)))
    }

    pub(crate) fn select(&self, options: &paragon_core::gui::panels::options::Options) -> Msaa {
        // Temporal upscaling / Native AA requires single-sample depth and color inputs.
        if self
            .enhancements
            .as_ref()
            .is_some_and(|e| e.super_resolution.is_active())
            && self.super_resolution.as_ref().is_some_and(|s| s.is_supported())
        {
            return Msaa::Off;
        }
        let requested = options.number("VideoOptions.AntialiasingLevel") as u32;
        if requested <= 1 {
            return Msaa::Off;
        }
        let msaa = supported_msaa(requested, |format| self.format_flags(format));
        if msaa.samples() != requested {
            warn_once!(
                "Requested {requested}x MSAA is unsupported for this camera. Using {} sample(s) per pixel",
                msaa.samples()
            );
        }
        msaa
    }
}

fn set_camera_frame_space(camera: &mut EntityCommands) {
    // DAO rolls off highlights in linear light (`dao_frame.wesl`) and applies final-stage IGN TPDF
    // dithering in `DisplayGamma` after SMAA, CAS, UI, and gamma ramp (skipping Bevy's early RPDF pass).
    camera.insert((Hdr, Tonemapping::None, DebandDither::Disabled));
}

fn set_up_cameras(
    mut commands: Commands,
    added: Query<Entity, Added<PathCamera>>,
    settings: Option<Res<crate::settings::Settings>>,
    msaa: GameMsaa,
) {
    for camera in &added {
        let mut camera = commands.entity(camera);
        set_camera_frame_space(&mut camera);
        camera.insert((
            CameraMainTextureUsages::default().with(TextureUsages::COPY_DST),
            msaa.select(&crate::ui::options::load_from(
                settings.as_ref().and_then(|s| s.options_file.as_deref()),
            )),
            ShadowFilteringMethod::Hardware2x2,
            // The game's frame effects, the grade among them (frame.rs).
            crate::render::frame::GameFrameEffects,
        ));
        if settings.as_ref().is_none_or(|s| !s.graphics.no_occlusion_culling) {
            // Bevy 0.20's experimental/depth.rs selects a multisampled Hi-Z pipeline,
            // reducing all samples conservatively. prepass/node.rs copies depth to a
            // texture with the same sample count (core_3d/mod.rs).
            // Forward rendering is required; do not combine with DeferredPrepass.
            camera.insert((DepthPrepass, OcclusionCulling));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn msaa_obeys_the_requested_level_and_the_weakest_attachment() {
        use TextureFormatFeatureFlags as Flags;
        let four = Flags::MULTISAMPLE_X4 | Flags::MULTISAMPLE_RESOLVE;
        let all = four | Flags::MULTISAMPLE_X2 | Flags::MULTISAMPLE_X8;
        for (level, expected) in [
            (0, Msaa::Off),
            (1, Msaa::Off),
            (2, Msaa::Sample2),
            (4, Msaa::Sample4),
            (8, Msaa::Sample8),
        ] {
            assert_eq!(supported_msaa(level, |_| all), expected);
        }
        for limited in [
            TextureFormat::Depth32Float,
            TextureFormat::Rgba16Float,
            TextureFormat::Rgba8Unorm,
        ] {
            let flags = |format| if format == limited { four } else { all };
            assert_eq!(supported_msaa(8, flags), Msaa::Sample4);
            assert_eq!(supported_msaa(2, flags), Msaa::Off);
        }
        assert_eq!(supported_msaa(8, |_| Flags::MULTISAMPLE_X8), Msaa::Off);
        assert_eq!(supported_sample_counts(|_| all), vec![0, 2, 4, 8]);
        assert_eq!(
            supported_sample_counts(|_| Flags::MULTISAMPLE_X2 | Flags::MULTISAMPLE_X4 | Flags::MULTISAMPLE_RESOLVE),
            vec![0, 2, 4]
        );
        assert_eq!(supported_sample_counts(|_| Flags::MULTISAMPLE_X8), vec![0]);
    }

    #[test]
    fn camera_uses_hdr_and_defers_dithering_to_display_pass() {
        let mut world = World::new();
        let camera = world.spawn(Camera3d::default()).id();
        set_camera_frame_space(&mut world.commands().entity(camera));
        world.flush();
        let camera = world.entity(camera);
        assert!(camera.contains::<Hdr>());
        assert_eq!(camera.get::<Tonemapping>(), Some(&Tonemapping::None));
        assert_eq!(camera.get::<DebandDither>(), Some(&DebandDither::Disabled));
    }

    /// Fixture: the area's fog intensity.
    const AREA_INTENSITY: f32 = 0.5;
    /// Fixture: the area fog's cap.
    const AREA_CAP: f32 = 0.25;
    /// Fixture: the override record's intensity, cap and zenith.
    const RECORD_INTENSITY: f32 = 2.0;
    /// Fixture: the record's cap.
    const RECORD_CAP: f32 = 0.75;
    /// Fixture: the record's zenith in degrees.
    const RECORD_ZENITH: f32 = 30.0;

    /// `Graphics::SetFogOverride` 0x005389B0: a record sets the override flag (0x005389BE) and the atmosphere shows it
    /// over the area's own fog; none clears the flag and the area's fog shows again.
    #[test]
    fn set_fog_override_puts_its_record_over_the_areas_fog() {
        let area = Some((Vec3::X, AREA_INTENSITY, AREA_CAP));
        let look = AreaLook {
            fog: area,
            ..Default::default()
        };
        assert_eq!(
            look.fog_now(&FogOverride(Some(record()))),
            Some((Vec3::Y, RECORD_INTENSITY, RECORD_CAP))
        );
        assert_eq!(look.fog_now(&FogOverride(None)), area);
    }

    /// While a fog override stands, the fog drawn shall be the record's colour and cap with its intensity times the
    /// area's `fogTacticalMultiplier`, whatever the camera's cutoff blend: `ISceneInstance::UpdateSky` (0x00538FA0)
    /// recomputes the overridden block with a blend of 0, and `AtmosphereSky::Recompute` (0x0055BFA0) then gives
    /// `fogTacticalMultiplier * fogIntensity`. An area that gives no multiplier takes `SetDefaults`' 0.2.
    #[test]
    fn a_fog_override_is_drawn_at_the_tactical_multipliers_share_at_every_blend() {
        let over = FogOverride(Some(record()));
        let look = AreaLook {
            fog: Some((Vec3::X, AREA_INTENSITY, AREA_CAP)),
            fog_tactical_multiplier: Some(0.5),
            ..Default::default()
        };
        for blend in [0.0, 0.4, 1.0] {
            assert_eq!(
                look.fog_for_blend(&over, blend),
                Some((Vec3::Y, 0.5 * RECORD_INTENSITY, RECORD_CAP)),
                "blend {blend}"
            );
        }
        // The area's own fog still follows the blend: the multiplier's share at 0, whole at 1.
        let none = FogOverride(None);
        assert_eq!(
            look.fog_for_blend(&none, 0.0),
            Some((Vec3::X, 0.5 * AREA_INTENSITY, AREA_CAP))
        );
        assert_eq!(
            look.fog_for_blend(&none, 1.0),
            Some((Vec3::X, AREA_INTENSITY, AREA_CAP))
        );
        // An area with no fog of its own and no multiplier: the override alone, at the default multiplier.
        let bare = AreaLook::default();
        assert_eq!(
            bare.fog_for_blend(&over, 1.0),
            Some((Vec3::Y, DEFAULT_FOG_TACTICAL_MULTIPLIER * RECORD_INTENSITY, RECORD_CAP))
        );
    }

    /// An app with the area's fog and the atmosphere's override as the render path keeps them, no device: the scenes'
    /// fog and the sky domes `update_sky` writes to are plain resources.
    fn atmosphere() -> App {
        let mut app = App::new();
        app.insert_resource(AreaLook {
            fog: Some((Vec3::X, AREA_INTENSITY, AREA_CAP)),
            ..Default::default()
        })
        .init_resource::<FogOverride>()
        .init_resource::<SkyRedraw>()
        .add_message::<SetFogOverride>()
        .init_resource::<crate::render::material::scene_fog::SceneFogs>()
        .init_resource::<Assets<DaoClouds>>()
        .insert_resource(Assets::<DaoSky>::default())
        .add_systems(Update, update_sky);
        app
    }

    #[test]
    fn cloud_fog_tracks_override_redraw_and_reset() {
        use crate::render::state::Draw;
        let mut app = atmosphere();
        let area = DaoSkyParams {
            fog: Vec4::new(1.0 - AREA_CAP, 0.0, 0.7, 2000.0),
            fog_colour: Vec3::X.extend(1.0),
            ..default()
        };
        app.world_mut().resource_mut::<AreaLook>().sky = Some(area);
        let sky = app.world_mut().resource_mut::<Assets<DaoSky>>().add(DaoSky {
            params: area,
            disc: default(),
            order: 0.0,
            state: Draw::opaque(),
        });
        let cloud = app.world_mut().resource_mut::<Assets<DaoClouds>>().add(DaoClouds {
            params: DaoCloudsParams {
                sky: area,
                opacity: Vec4::X * 0.4,
                ..default()
            },
            texture_a: default(),
            texture_b: default(),
            perlin: default(),
            order: 0.0,
            state: Draw::opaque(),
        });
        let check = |app: &App, expected: DaoSkyParams| {
            let dome = app.world().resource::<Assets<DaoSky>>().get(&sky).unwrap();
            let clouds = app.world().resource::<Assets<DaoClouds>>().get(&cloud).unwrap();
            assert_eq!(dome.params, expected);
            assert_eq!(clouds.params.sky, expected);
            assert_eq!(clouds.params.opacity, Vec4::X * 0.4);
        };
        let cutscene = DaoSkyParams {
            fog_colour: Vec3::Y.extend(1.0),
            fog: Vec4::new(1.0 - RECORD_CAP, 0.0, RECORD_ZENITH.to_radians(), area.fog.w),
            ..area
        };
        ask(&mut app, Some(record()));
        check(&app, cutscene);
        // A live atmosphere redraw replaces both sky blocks before update_sky.
        app.world_mut()
            .resource_mut::<Assets<DaoClouds>>()
            .get_mut(&cloud)
            .unwrap()
            .params
            .sky = area;
        app.world_mut()
            .resource_mut::<Assets<DaoSky>>()
            .get_mut(&sky)
            .unwrap()
            .params = area;
        app.world_mut().resource_mut::<SkyRedraw>().0 = true;
        app.update();
        check(&app, cutscene);
        ask(&mut app, None);
        check(&app, area);
    }

    /// `ISceneInstance::UpdateSky` (0x00538FA0) and `AtmosphereSky::Recompute` (0x0055BFA0) write `fogColor`,
    /// `1 - fogCap`, and `fogZenith` to `fog[0..2]` even when `AtmoFogIntensity <= 0`. Clearing a cutscene's
    /// `SetFogOverride` (0x005389B0) shall restore the area's sky/cloud horizon fog even when `AreaLook::fog` is `None`.
    #[test]
    fn clearing_fog_override_restores_sky_and_cloud_fog_when_area_fog_intensity_is_zero() {
        use crate::render::state::Draw;
        use paragon_assets::LevelLayout;

        let layout = LevelLayout {
            sky_dome: "sb_day".to_owned(),
            atmosphere: vec![
                ("AtmoFogColor".to_owned(), vec![0.2, 0.4, 0.6]),
                ("AtmoFogIntensity".to_owned(), vec![0.0]),
                ("AtmoFogCap".to_owned(), vec![0.35]),
                ("AtmoFogZenith".to_owned(), vec![25.0]),
            ],
            ..Default::default()
        };
        let look = crate::world::level::lights::area_look_live(&layout, &[]);
        assert!(look.fog.is_none(), "AtmoFogIntensity == 0 leaves AreaLook::fog as None");
        let area = look.water_sky;

        let mut app = atmosphere();
        *app.world_mut().resource_mut::<AreaLook>() = look;
        let sky = app.world_mut().resource_mut::<Assets<DaoSky>>().add(DaoSky {
            params: area,
            disc: default(),
            order: 0.0,
            state: Draw::opaque(),
        });
        let cloud = app.world_mut().resource_mut::<Assets<DaoClouds>>().add(DaoClouds {
            params: DaoCloudsParams {
                sky: area,
                opacity: Vec4::X * 0.4,
                ..default()
            },
            texture_a: default(),
            texture_b: default(),
            perlin: default(),
            order: 0.0,
            state: Draw::opaque(),
        });
        let check = |app: &App, expected: DaoSkyParams| {
            let dome = app.world().resource::<Assets<DaoSky>>().get(&sky).unwrap();
            let clouds = app.world().resource::<Assets<DaoClouds>>().get(&cloud).unwrap();
            assert_eq!(dome.params, expected);
            assert_eq!(clouds.params.sky, expected);
        };
        let cutscene = DaoSkyParams {
            fog_colour: Vec3::Y.extend(1.0),
            fog: Vec4::new(1.0 - RECORD_CAP, 0.0, RECORD_ZENITH.to_radians(), area.fog.w),
            ..area
        };
        ask(&mut app, Some(record()));
        check(&app, cutscene);
        ask(&mut app, None);
        check(&app, area);

        // Even with `look.sky == None`, clearing an override restores from `look.water_sky`.
        app.world_mut().resource_mut::<AreaLook>().sky = None;
        ask(&mut app, Some(record()));
        check(&app, cutscene);
        ask(&mut app, None);
        check(&app, area);
    }

    /// `ISceneInstance::UpdateSky` (0x00538FA0) feeds `sky[0..4]` from `liveAtmosphere` on every `SetAtmosphere`
    /// (0x00664A10) or `ResetAtmosphere` (0x00664E80) change. `script_atmosphere` updates `DaoWater::params.sky`
    /// whenever `water_sky.params[0..4]` changes and emits zero `AssetEvent::Modified` events when it is unchanged.
    #[test]
    fn script_atmosphere_updates_water_sky_only_when_it_differs() {
        use crate::render::material::water::DaoWaterParams;
        use crate::render::state::Draw;
        use bevy::asset::{AssetEvent, AssetPlugin};
        use bevy::ecs::message::Messages;
        use paragon_assets::LevelLayout;

        #[derive(Resource, Default)]
        struct LiveSets(Vec<(i32, [f32; 3])>);

        let layout = LevelLayout {
            sky_dome: "sb_day".to_owned(),
            atmosphere: vec![
                ("AtmoSunColor".to_owned(), vec![0.8, 0.7, 0.6]),
                ("AtmoSunIntensity".to_owned(), vec![2.0]),
                ("AtmoTurbidity".to_owned(), vec![2.0]),
                ("AtmoFogIntensity".to_owned(), vec![0.1]),
            ],
            ..Default::default()
        };
        let initial_look = crate::world::level::lights::area_look_live(&layout, &[]);
        let [s0, s1, s2, s3, _] = initial_look.water_sky.params;
        let initial_water_sky = [s0, s1, s2, s3];

        let mut app = App::new();
        app.add_plugins(AssetPlugin::default())
            .init_asset::<DaoSky>()
            .init_asset::<DaoClouds>()
            .init_asset::<DaoWater>()
            .insert_resource(AreaLayout(Some(layout)))
            .insert_resource(initial_look)
            .init_resource::<SkyRedraw>()
            .init_resource::<LiveSets>()
            .add_systems(
                Update,
                (|sets: Res<LiveSets>| Some(sets.0.clone())).pipe(script_atmosphere),
            );

        let preserved_water_fog = Vec4::new(0.25, 0.5, 0.0, 0.0);
        let preserved_sun_color = Vec4::new(0.9, 0.8, 0.7, 1.0);
        let water_handle = app.world_mut().resource_mut::<Assets<DaoWater>>().add(DaoWater {
            params: DaoWaterParams {
                sky: initial_water_sky,
                water_fog: preserved_water_fog,
                sun_color: preserved_sun_color,
                ..default()
            },
            normal_map: default(),
            reflection: default(),
            order: 0.0,
            state: Draw::opaque(),
        });

        let modified_count = |app: &App| {
            app.world()
                .resource::<Messages<AssetEvent<DaoWater>>>()
                .iter_current_update_messages()
                .filter(|e| matches!(e, AssetEvent::Modified { .. }))
                .count()
        };
        let water_sky_of = |app: &App| {
            app.world()
                .resource::<Assets<DaoWater>>()
                .get(&water_handle)
                .unwrap()
                .params
                .sky
        };

        // Frame 1: still atmosphere with empty sets dirties nothing.
        app.world_mut().resource_mut::<Messages<AssetEvent<DaoWater>>>().clear();
        app.update();
        assert_eq!(modified_count(&app), 0);
        assert_eq!(water_sky_of(&app), initial_water_sky);

        // Frame 2: fog-only change (`AtmoFogIntensity`, id 24) leaves `water_sky.params[0..4]` unchanged -> no dirtying.
        app.world_mut().resource_mut::<Messages<AssetEvent<DaoWater>>>().clear();
        app.world_mut().resource_mut::<LiveSets>().0 = vec![(24, [0.5, 0.0, 0.0])];
        app.update();
        assert_eq!(modified_count(&app), 0);
        assert_eq!(water_sky_of(&app), initial_water_sky);

        // Frame 3: `AtmoSunIntensity` (id 3) changes `water_sky.params[0..4]` -> updates `DaoWater::params.sky` once.
        app.world_mut().resource_mut::<Messages<AssetEvent<DaoWater>>>().clear();
        app.world_mut().resource_mut::<LiveSets>().0 = vec![(3, [4.0, 0.0, 0.0])];
        app.update();
        let [u0, u1, u2, u3, _] = app.world().resource::<AreaLook>().water_sky.params;
        let updated_water_sky = [u0, u1, u2, u3];
        assert_ne!(updated_water_sky, initial_water_sky);
        assert_eq!(modified_count(&app), 1);
        assert_eq!(water_sky_of(&app), updated_water_sky);
        let water = app.world().resource::<Assets<DaoWater>>().get(&water_handle).unwrap();
        assert_eq!(water.params.water_fog, preserved_water_fog);
        assert_eq!(water.params.sun_color, preserved_sun_color);

        // Frame 4: still atmosphere with the same sets dirties nothing.
        app.world_mut().resource_mut::<Messages<AssetEvent<DaoWater>>>().clear();
        app.update();
        assert_eq!(modified_count(&app), 0);

        // Frame 5: `ResetAtmosphere` (empty sets) restores the layout's original water sky constants.
        app.world_mut().resource_mut::<Messages<AssetEvent<DaoWater>>>().clear();
        app.world_mut().resource_mut::<LiveSets>().0.clear();
        app.update();
        assert_eq!(modified_count(&app), 1);
        assert_eq!(water_sky_of(&app), initial_water_sky);
    }

    /// Asks for an override (or none, the null) and lets the atmosphere take it.
    fn ask(app: &mut App, record: Option<FogRecord>) {
        app.world_mut().write_message(SetFogOverride(record));
        app.update();
    }

    /// The fog in force once the atmosphere has taken what was asked.
    fn fog_in_force(app: &App) -> Option<(Vec3, f32, f32)> {
        app.world()
            .resource::<AreaLook>()
            .fog_now(app.world().resource::<FogOverride>())
    }

    fn record() -> FogRecord {
        FogRecord {
            colour: Vec3::Y,
            intensity: RECORD_INTENSITY,
            cap: RECORD_CAP,
            zenith: RECORD_ZENITH,
        }
    }

    /// SetFogOverride (0x005389B0) copies the entire record, and null restores the area fog.
    #[test]
    fn a_cut_can_replace_clear_and_reapply_the_fog_override() {
        let area = (Vec3::X, AREA_INTENSITY, AREA_CAP);
        let first = (Vec3::Y, RECORD_INTENSITY, RECORD_CAP);
        let later = FogRecord {
            colour: Vec3::Z,
            intensity: 1.0,
            cap: 0.5,
            zenith: 10.0,
        };
        let next = FogRecord {
            colour: Vec3::ONE,
            intensity: 3.0,
            cap: 0.2,
            zenith: 60.0,
        };
        let given = FogRecord {
            colour: Vec3::new(0.1, 0.2, 0.3),
            intensity: 4.0,
            cap: 0.6,
            zenith: 45.0,
        };
        let mut app = atmosphere();
        assert_eq!(fog_in_force(&app), Some(area));
        for (request, expected) in [
            (Some(given), (given.colour, 4.0, 0.6)),
            (Some(record()), first),
            (Some(later), (Vec3::Z, 1.0, 0.5)),
            (Some(record()), first),
            (None, area),
            (Some(next), (Vec3::ONE, 3.0, 0.2)),
        ] {
            ask(&mut app, request);
            assert_eq!(app.world().resource::<FogOverride>().0, request);
            assert_eq!(fog_in_force(&app), Some(expected));
        }
    }

    /// The level's row of the scenes' fog.
    fn level_row(app: &App) -> crate::render::material::scene_fog::SceneFogRow {
        app.world()
            .resource::<crate::render::material::scene_fog::SceneFogs>()
            .row(crate::render::material::scene_fog::FogScene::Level)
    }

    /// The fog in force shall be the level scene's row, which every level material reads, from the first frame, under
    /// an override, once it is cleared, on a scripted atmosphere redraw, and across tactical zoom blends; and a still
    /// atmosphere shall leave the row unchanged, so nothing is written to the GPU or prepared again (#597: the fog
    /// lived in every material's uniform, and an atmosphere a script animates had them all modified each tick).
    /// [`UpdateSky` 0x00538FA0 applies the live atmosphere every frame; `Graphics::SetFogOverride` 0x005389B0]
    #[test]
    fn the_fog_in_force_is_the_level_scenes_row_written_only_on_a_change() {
        use crate::camera::cutoff::SceneCutoff;
        use crate::camera::projection::SplitBlend;
        use crate::render::material::scene_fog::{SceneFogRow, SceneFogs};
        #[derive(Resource, Default)]
        struct Changes(u32);

        let mut app = atmosphere();
        app.init_resource::<Changes>()
            .add_systems(PostUpdate, |fogs: Res<SceneFogs>, mut count: ResMut<Changes>| {
                if fogs.is_changed() {
                    count.0 += 1;
                }
            });
        app.world_mut().resource_mut::<AreaLook>().fog_tactical_multiplier = Some(0.5);
        app.insert_resource(SceneCutoff(1.0));
        app.insert_resource(SplitBlend(0.0));
        app.update();
        assert_eq!(level_row(&app), SceneFogRow::of(fog_in_force(&app)));
        assert_eq!(level_row(&app).params.y, 1.0, "the area has fog");
        assert_eq!(app.world().resource::<Changes>().0, 1);
        app.update();
        assert_eq!(
            app.world().resource::<Changes>().0,
            1,
            "a still atmosphere leaves the row as it is"
        );
        // Tactical roof-cutoff (`SceneCutoff` 1.0 -> 0.0) scales fog intensity; `SplitBlend` writes `params.z`.
        app.world_mut().resource_mut::<SceneCutoff>().0 = 0.0;
        app.world_mut().resource_mut::<SplitBlend>().0 = 0.75;
        app.update();
        assert_eq!(app.world().resource::<Changes>().0, 2);
        assert_eq!(
            level_row(&app),
            SceneFogRow::for_level(Some((Vec3::X, AREA_INTENSITY * 0.5, AREA_CAP)), Vec3::ZERO, 0.75)
        );
        app.update();
        assert_eq!(
            app.world().resource::<Changes>().0,
            2,
            "holding tactical zoom leaves the row unchanged"
        );
        app.world_mut().resource_mut::<SceneCutoff>().0 = 1.0;
        app.world_mut().resource_mut::<SplitBlend>().0 = 0.0;
        app.update();
        assert_eq!(app.world().resource::<Changes>().0, 3);
        assert_eq!(
            level_row(&app),
            SceneFogRow::of(Some((Vec3::X, AREA_INTENSITY, AREA_CAP)))
        );
        ask(&mut app, Some(record()));
        assert_eq!(app.world().resource::<Changes>().0, 4);
        // The override is recomputed with a blend of 0: its intensity by the area's multiplier (0.5 here).
        assert_eq!(
            level_row(&app),
            SceneFogRow::of(Some((Vec3::Y, RECORD_INTENSITY * 0.5, RECORD_CAP)))
        );
        ask(&mut app, None);
        assert_eq!(app.world().resource::<Changes>().0, 5);
        assert_eq!(
            level_row(&app),
            SceneFogRow::of(Some((Vec3::X, AREA_INTENSITY, AREA_CAP)))
        );
        // A script's set made the area's look again with a new fog (`script_atmosphere`).
        app.world_mut().resource_mut::<AreaLook>().fog = Some((Vec3::Z, AREA_INTENSITY * 2.0, AREA_CAP));
        app.world_mut().resource_mut::<SkyRedraw>().0 = true;
        app.update();
        assert_eq!(app.world().resource::<Changes>().0, 6);
        assert_eq!(
            level_row(&app),
            SceneFogRow::of(Some((Vec3::Z, AREA_INTENSITY * 2.0, AREA_CAP)))
        );
    }

    /// Animated sky ticks (Ostagar night lightning) and tactical camera zoom blends write only the shared `SceneFogs`
    /// row and emit zero `AssetEvent::Modified` events across every world and VFX material store (#597).
    #[test]
    fn animated_fog_and_tactical_zoom_dirty_no_level_materials() {
        use crate::camera::cutoff::SceneCutoff;
        use crate::camera::projection::SplitBlend;
        use crate::render::material::effects::{DaoVfx, DaoVfxMesh, DaoVfxMeshParams, DaoVfxParams};
        use crate::render::material::scene_fog::{FogScene, SceneFogRow, SceneFogs};
        use crate::render::state::Draw;
        use bevy::asset::{AssetEvent, AssetPlugin};
        use bevy::ecs::message::Messages;

        let mut app = App::new();
        app.add_plugins(AssetPlugin::default())
            .init_asset::<DaoStatic>()
            .init_asset::<DaoCharacter>()
            .init_asset::<DaoTerrain>()
            .init_asset::<DaoVista>()
            .init_asset::<DaoTree>()
            .init_asset::<DaoWater>()
            .init_asset::<DaoFlowingWater>()
            .init_asset::<DaoVfx>()
            .init_asset::<DaoVfxMesh>()
            .init_asset::<DaoSky>()
            .init_asset::<DaoClouds>()
            .insert_resource(AreaLook {
                fog: Some((Vec3::X, AREA_INTENSITY, AREA_CAP)),
                fog_tactical_multiplier: Some(0.5),
                ..Default::default()
            })
            .insert_resource(SceneCutoff(1.0))
            .insert_resource(SplitBlend(0.0))
            .init_resource::<FogOverride>()
            .init_resource::<SkyRedraw>()
            .init_resource::<SceneFogs>()
            .add_message::<SetFogOverride>()
            .add_systems(Update, update_sky);

        let level_fog = FogScene::Level.uniform();
        let _static_h = app.world_mut().resource_mut::<Assets<DaoStatic>>().add(DaoStatic {
            origin: None,
            params: crate::render::material::static_mesh::DaoStaticParams {
                fog_scene: level_fog,
                ..default()
            },
            instances: default(),
            decal: default(),
            lightmap: default(),
            normal_map: default(),
            specular_mask: default(),
            emissive_mask: default(),
            reflection: default(),
            relief_map: default(),
            pbr_mask: default(),
            state: Draw::opaque(),
            order: 0.0,
            orders: default(),
        });
        let _char_h = app
            .world_mut()
            .resource_mut::<Assets<DaoCharacter>>()
            .add(DaoCharacter {
                origin: None,
                params: crate::render::material::character::DaoCharacterParams {
                    fog_scene: level_fog,
                    ..default()
                },
                decal: default(),
                tint_mask: default(),
                normal_map: default(),
                specular_mask: default(),
                noise: default(),
                reflection: default(),
                emissive: default(),
                emotions_mask0: default(),
                emotions_mask1: default(),
                emotions_normal: default(),
                age_normal: default(),
                brow_stubble: default(),
                brow_stubble_normal: default(),
                gore: default(),
                remote_decal: default(),
                state: Draw::opaque(),
                order: 0.0,
                orders: default(),
                after_opaque: false,
            });
        let _terrain_h = app.world_mut().resource_mut::<Assets<DaoTerrain>>().add(DaoTerrain {
            params: crate::render::material::terrain::DaoTerrainParams {
                fog_scene: level_fog,
                ..default()
            },
            palette: default(),
            lightmap: default(),
            mask_v: default(),
            mask_a: default(),
            mask_a2: default(),
            normal_palette: default(),
            orm: default(),
            height: default(),
            reflection: default(),
            state: Draw::opaque(),
        });
        let _vista_h = app.world_mut().resource_mut::<Assets<DaoVista>>().add(DaoVista {
            params: crate::render::material::terrain::DaoVistaParams {
                fog_scene: level_fog,
                ..default()
            },
            diffuse: default(),
            lightmap: default(),
            state: Draw::opaque(),
        });
        let _tree_h = app.world_mut().resource_mut::<Assets<DaoTree>>().add(DaoTree {
            params: crate::render::material::tree::DaoTreeParams {
                fog_scene: level_fog,
                ..default()
            },
            ..default()
        });
        let _water_h = app.world_mut().resource_mut::<Assets<DaoWater>>().add(DaoWater {
            params: crate::render::material::water::DaoWaterParams {
                fog_scene: level_fog,
                ..default()
            },
            normal_map: default(),
            reflection: default(),
            order: 0.0,
            state: Draw::opaque(),
        });
        let _flow_h = app
            .world_mut()
            .resource_mut::<Assets<DaoFlowingWater>>()
            .add(DaoFlowingWater {
                params: crate::render::material::water::DaoFlowingWaterParams {
                    fog_scene: level_fog,
                    ..default()
                },
                normal_map: default(),
                reflection: default(),
                decal: default(),
                water_mask: default(),
                order: 0.0,
                state: Draw::opaque(),
            });
        let _vfx_h = app.world_mut().resource_mut::<Assets<DaoVfx>>().add(DaoVfx {
            params: DaoVfxParams {
                fog_scene: level_fog,
                ..default()
            },
            decal: default(),
            volume: default(),
            state: Draw::opaque(),
        });
        let _vfx_mesh_h = app.world_mut().resource_mut::<Assets<DaoVfxMesh>>().add(DaoVfxMesh {
            params: DaoVfxMeshParams {
                fog_scene: level_fog,
                misc: Vec4::ZERO,
                ..DaoVfxMeshParams::default()
            },
            ..DaoVfxMesh::default()
        });

        app.update();
        macro_rules! clear_events {
            ($($ty:ty),+) => {
                $(app.world_mut().resource_mut::<Messages<AssetEvent<$ty>>>().clear();)+
            };
        }
        clear_events!(
            DaoStatic,
            DaoCharacter,
            DaoTerrain,
            DaoVista,
            DaoTree,
            DaoWater,
            DaoFlowingWater,
            DaoVfx,
            DaoVfxMesh
        );

        // Simulate an animated lightning tick + tactical zoom shift.
        app.world_mut().resource_mut::<AreaLook>().fog = Some((Vec3::Z, AREA_INTENSITY * 1.5, AREA_CAP));
        app.world_mut().resource_mut::<SkyRedraw>().0 = true;
        app.world_mut().resource_mut::<SceneCutoff>().0 = 0.0;
        app.world_mut().resource_mut::<SplitBlend>().0 = 1.0;
        app.update();

        assert_eq!(
            level_row(&app),
            SceneFogRow::for_level(Some((Vec3::Z, AREA_INTENSITY * 1.5 * 0.5, AREA_CAP)), Vec3::ZERO, 1.0)
        );
        macro_rules! assert_no_modified {
            ($($ty:ty),+) => {
                $(
                    let modified = app
                        .world()
                        .resource::<Messages<AssetEvent<$ty>>>()
                        .iter_current_update_messages()
                        .filter(|e| matches!(e, AssetEvent::Modified { .. }))
                        .count();
                    assert_eq!(modified, 0, "{} must not be modified on fog updates", stringify!($ty));
                )+
            };
        }
        assert_no_modified!(
            DaoStatic,
            DaoCharacter,
            DaoTerrain,
            DaoVista,
            DaoTree,
            DaoWater,
            DaoFlowingWater,
            DaoVfx,
            DaoVfxMesh
        );
    }

    #[test]
    fn insert_rendered_mesh_preserves_tags_and_shadow_classification() {
        use crate::render::shadow::{CastsShadow, Sorted};
        for row in [None, Some(17)] {
            for casts in [false, true] {
                let mut world = World::new();
                let mut commands = world.commands();
                let mut entity = commands.spawn_empty();
                let path = PathMaterials::new(Vanilla::Static(Handle::default()), row);
                insert_rendered_mesh(&mut entity, Name::new("mesh"), path, casts);
                let id = entity.id();
                world.flush();
                let mesh = world.entity(id);
                assert!(mesh.contains::<Name>() && mesh.contains::<PathMaterials>());
                assert!(mesh.contains::<MeshMaterial3d<DaoStatic>>());
                assert!(mesh.contains::<AppliedMaterial>() && mesh.contains::<Sorted>());
                assert_eq!(
                    mesh.get::<MeshTag>().cloned(),
                    row.map(MeshTag::with_type::<StaticInstance>)
                );
                assert_eq!(mesh.contains::<CastsShadow>(), casts);
                assert_eq!(mesh.contains::<bevy::light::NotShadowCaster>(), !casts);
            }
        }
    }

    #[test]
    fn insert_rendered_mesh_preserves_distortion_and_tree_lod() {
        use crate::render::{distortion_mask::DistortionDraw, trees::TreeLod};
        let mut world = World::new();
        let mut commands = world.commands();
        let mut distortion = commands.spawn_empty();
        let path = PathMaterials::new(Vanilla::Distortion(Handle::default()), None);
        insert_rendered_mesh(&mut distortion, (), path, false);
        let distortion = distortion.id();
        let mut tree = commands.spawn_empty();
        let tag = MeshTag::with_type::<TreeLod>(0x10002);
        let path = PathMaterials::new(Vanilla::Tree(Handle::default()), None);
        insert_rendered_mesh(&mut tree, tag.clone(), path, true);
        let tree = tree.id();
        world.flush();
        assert!(world.entity(distortion).contains::<DistortionDraw>());
        assert!(world.entity(tree).contains::<MeshMaterial3d<DaoTree>>());
        assert_eq!(world.get::<MeshTag>(tree), Some(&tag));
    }

    /// Meshes spawned late in `Update` (e.g. `redraw_hero` inside `CutsceneDressSet`) must receive `MeshMaterial3d`
    /// in the same frame via `PostUpdate` so they never disappear for one frame.
    #[test]
    fn apply_materials_attaches_mesh_material_same_frame_after_update_spawn() {
        let mut app = App::new();
        app.add_plugins(RenderPathPlugin)
            .init_resource::<Assets<DaoClouds>>()
            .insert_resource(Assets::<DaoSky>::default())
            .insert_resource(Assets::<DaoClouds>::default())
            .insert_resource(Assets::<DaoWater>::default());
        let spawned = std::sync::Arc::new(std::sync::Mutex::new(None));
        let slot = spawned.clone();
        app.add_systems(Update, move |mut commands: Commands| {
            let mut slot = slot.lock().unwrap();
            if slot.is_none() {
                let entity = commands
                    .spawn(PathMaterials::new(Vanilla::Character(Handle::default()), None))
                    .id();
                *slot = Some(entity);
            }
        });
        app.update();
        let entity = spawned.lock().unwrap().expect("mesh spawned in Update");
        assert!(
            app.world().get::<MeshMaterial3d<DaoCharacter>>(entity).is_some(),
            "MeshMaterial3d must be attached in the same frame after an Update spawn"
        );
    }

    /// If a mesh spawned via `insert_rendered_mesh` (with `AppliedMaterial`) has its `PathMaterials` swapped in the
    /// same frame (for example by `FadeAssets::set`), `apply_materials` must still update `MeshMaterial3d`.
    #[test]
    fn apply_materials_updates_mesh_material_when_swapped_on_spawn_frame() {
        let mut app = App::new();
        app.add_plugins(RenderPathPlugin)
            .init_resource::<Assets<DaoClouds>>()
            .insert_resource(Assets::<DaoSky>::default())
            .insert_resource(Assets::<DaoClouds>::default())
            .insert_resource(Assets::<DaoWater>::default());
        let first = Handle::<DaoCharacter>::default();
        let second: Handle<DaoCharacter> = bevy::asset::uuid_handle!("00000000-0000-0000-0000-000000000001");
        let entity = app
            .world_mut()
            .spawn((
                PathMaterials::new(Vanilla::Character(first.clone()), None),
                MeshMaterial3d(first),
                AppliedMaterial,
            ))
            .id();
        // Mutate PathMaterials in the same frame before PostUpdate::apply_materials runs.
        app.world_mut()
            .entity_mut(entity)
            .get_mut::<PathMaterials>()
            .unwrap()
            .vanilla = Vanilla::Character(second.clone());
        app.update();
        assert_eq!(
            app.world().get::<MeshMaterial3d<DaoCharacter>>(entity).unwrap().0.id(),
            second.id(),
            "same-frame PathMaterials swap must not be skipped by is_added() && AppliedMaterial"
        );
    }
}
