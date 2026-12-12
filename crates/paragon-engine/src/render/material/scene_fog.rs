//! The fog of each scene drawn, one row a scene in a shared storage buffer that the level's material families read
//! (static, character, terrain, vista, tree, water, flowing water, VFX sprites, VFX meshes): a material holds only
//! which scene's fog it takes ([`FogScene`]).
//!
//! The exe sets the fog as frame constants from the live atmosphere (`UpdateSky` 0x00538FA0 applies the area's live
//! block every frame; `Graphics::SetFogOverride` 0x005389B0 puts a cutscene's over it), so a change reaches every draw
//! at once and costs nothing per material. Held in each material's own uniform instead, a script that animates the
//! atmosphere (pre100ar_kings_camp_night's sky cycle, which re-arms itself with DelayEvent and sets the fog among the
//! sky's ids) or tactical camera zoom scaling made every level material modified each tick: Bevy then rebuilt all of
//! their bind groups, a new uniform buffer each, about 6,000 a frame at Ostagar's night camp, and the frame fell to
//! about one a second (#597). The rows here are written in place, as the character lights are (`lights.rs`), and no
//! material is touched.

use bevy::prelude::*;
use bevy::render::Extract;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::BufferId;
use bevy::render::renderer::RenderQueue;
use bevy::render::storage::{GpuShaderBuffer, ShaderBuffer};

/// The scenes' fog rows for the level's materials, bound at 40 by each family that takes a scene's fog (its shader's
/// `scene_fog`).
pub const SCENE_FOG: Handle<ShaderBuffer> = bevy::asset::uuid_handle!("5f0d8f86-3c1e-4c55-9a43-1d7b8a2e6c91");

/// Which scene's fog a material takes: its row in [`SCENE_FOG`], given to the shader as the x of the material's
/// `fog_scene`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum FogScene {
    /// No fog: a portrait's figure, a figure made in a level without fog, a material made for no scene. Its row is
    /// never written.
    None = 0,
    /// The area shown: its atmosphere's fog (with tactical zoom scaling), or a cutscene's over it
    /// (`AreaLook::fog_for_blend`).
    Level = 1,
    /// The party picker's stage (picker_stage/lighting.rs): its stage set's own fog.
    PickerStage = 2,
}

impl FogScene {
    /// The scenes with a row, in row order.
    const ROWS: usize = 3;

    /// The material's `fog_scene` uniform: x the row.
    pub const fn uniform(self) -> UVec4 {
        UVec4::new(self as u32, 0, 0, 0)
    }
}

/// A scene's fog as the level's shaders take it (mml_vFogParams): the colour with its intensity squared in w, then x
/// one less the cap and y 1 where the scene has fog, plus outdoor sun direction (Bevy world space, toward sun, w > 0
/// when active) and linear sun colour for aerial perspective fog in-scattering.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SceneFogRow {
    pub colour: Vec4,
    pub params: Vec4,
    pub sun_dir: Vec4,
    pub sun_colour: Vec4,
}

impl SceneFogRow {
    const BYTES: usize = 64;

    /// A scene's fog: its colour, intensity and cap (`AreaLook::fog`), none where it has no fog.
    #[cfg(test)]
    pub fn of(fog: Option<(Vec3, f32, f32)>) -> Self {
        Self::of_with_sun(fog, None)
    }

    /// A scene's fog paired with an optional outdoor sun `(dao_light_dir, linear_sun_colour)` for aerial
    /// perspective fog in-scattering.
    pub fn of_with_sun(fog: Option<(Vec3, f32, f32)>, sun: Option<(Vec3, Vec3)>) -> Self {
        let Some((colour, intensity, cap)) = fog else {
            return Self::default();
        };
        let (sun_dir, sun_colour) = sun
            .and_then(|(dao_dir, rgb)| {
                let clean = rgb.max(Vec3::ZERO);
                if !clean.is_finite() || clean.max_element() <= 1e-4 {
                    return None;
                }
                let to_sun = crate::coords::to_bevy(-dao_dir);
                let len_sq = to_sun.length_squared();
                if !len_sq.is_finite() || len_sq <= 1e-8 {
                    return None;
                }
                Some(((to_sun / len_sq.sqrt()).extend(1.0), clean.extend(0.0)))
            })
            .unwrap_or((Vec4::ZERO, Vec4::ZERO));
        Self {
            colour: colour.extend(intensity * intensity),
            params: Vec4::new(1.0 - cap, 1.0, 0.0, 0.0),
            sun_dir,
            sun_colour,
        }
    }

    fn to_bytes(self) -> [u8; Self::BYTES] {
        let mut bytes = [0; Self::BYTES];
        for (dst, component) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(
            self.colour
                .to_array()
                .into_iter()
                .chain(self.params.to_array())
                .chain(self.sun_dir.to_array())
                .chain(self.sun_colour.to_array()),
        ) {
            *dst = component.to_ne_bytes();
        }
        bytes
    }
}

/// Every scene's fog, written by the scene's owner ([`SceneFogs::set`]) and taken to the shared buffer by
/// [`sync_scene_fog`] and [`write_scene_fog`].
#[derive(Resource, Default)]
pub struct SceneFogs {
    rows: [SceneFogRow; FogScene::ROWS],
    revision: u64,
}

impl SceneFogs {
    /// Gives `scene` its fog, and says whether its row changed: writing the fog it has already changes nothing.
    pub fn set(&mut self, scene: FogScene, fog: Option<(Vec3, f32, f32)>) -> bool {
        self.set_with_sun(scene, fog, None)
    }

    /// Gives `scene` its fog and optional outdoor sun `(dao_light_dir, linear_sun_colour)` for distance-fog
    /// in-scattering, returning whether the row changed.
    pub fn set_with_sun(&mut self, scene: FogScene, fog: Option<(Vec3, f32, f32)>, sun: Option<(Vec3, Vec3)>) -> bool {
        debug_assert_ne!(scene, FogScene::None, "the no-fog row is never written");
        let row = SceneFogRow::of_with_sun(fog, sun);
        let slot = &mut self.rows[scene as usize];
        if *slot == row {
            return false;
        }
        *slot = row;
        self.revision = self.revision.wrapping_add(1);
        true
    }

    /// The fog `scene` has.
    pub fn row(&self, scene: FogScene) -> SceneFogRow {
        self.rows[scene as usize]
    }

    fn bytes(&self) -> [u8; FogScene::ROWS * SceneFogRow::BYTES] {
        let mut bytes = [0; FogScene::ROWS * SceneFogRow::BYTES];
        for (dst, row) in bytes
            .as_chunks_mut::<{ SceneFogRow::BYTES }>()
            .0
            .iter_mut()
            .zip(self.rows)
        {
            *dst = row.to_bytes();
        }
        bytes
    }
}

/// The shared buffer kept as the rows are: made once, then its data written in place untracked (so no material bound
/// to it is prepared again; the prepared GPU buffer is written by [`write_scene_fog`]), the asset's own data kept for a
/// buffer prepared again.
pub(in crate::render::material) fn sync_scene_fog(fogs: Res<SceneFogs>, mut buffers: ResMut<Assets<ShaderBuffer>>) {
    let bytes = fogs.bytes();
    let Some(buffer) = buffers.get_mut_untracked(SCENE_FOG.id()) else {
        let mut buffer = ShaderBuffer::with_size(bytes.len() as u64, default());
        buffer.extend_from_slice(&bytes);
        buffers
            .insert(SCENE_FOG.id(), buffer)
            .expect("the scene fog buffer uses a UUID handle");
        return;
    };
    if fogs.is_changed()
        && let Some(data) = buffer.cast_slice_mut::<u8>()
        && data.len() == bytes.len()
    {
        data.copy_from_slice(&bytes);
    }
}

/// The rows written to the prepared GPU buffer when they changed or the buffer was made again.
pub(in crate::render::material) fn write_scene_fog(
    fogs: Extract<Res<SceneFogs>>,
    buffers: Res<RenderAssets<GpuShaderBuffer>>,
    queue: Res<RenderQueue>,
    mut last: Local<Option<(BufferId, u64)>>,
) {
    let Some(gpu) = buffers.get(SCENE_FOG.id()) else {
        return;
    };
    let current = (gpu.buffer.id(), fogs.revision);
    let bytes = fogs.bytes();
    if *last != Some(current) && (bytes.len() as u64) <= gpu.buffer.size() {
        queue.write_buffer(&gpu.buffer, 0, &bytes);
        *last = Some(current);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn floats(bytes: &[u8]) -> Vec<f32> {
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| f32::from_ne_bytes(*c))
            .collect()
    }

    /// A scene's fog row is mml_vFogParams as the families' shaders read it: the colour with the intensity squared,
    /// one less the cap and the flag; a scene without fog has the flag clear.
    #[test]
    fn a_row_is_the_fog_as_the_shaders_take_it() {
        let row = SceneFogRow::of(Some((Vec3::new(0.1, 0.2, 0.3), 0.5, 0.75)));
        assert_eq!(row.colour, Vec4::new(0.1, 0.2, 0.3, 0.25));
        assert_eq!(row.params, Vec4::new(0.25, 1.0, 0.0, 0.0));
        assert_eq!(SceneFogRow::of(None).params.y, 0.0);
    }

    /// Writing a scene's fog changes its row and only its row; writing the same fog again is no change.
    #[test]
    fn a_scene_is_written_to_its_row_and_the_same_fog_is_no_change() {
        let mut fogs = SceneFogs::default();
        fogs.set(FogScene::Level, Some((Vec3::ONE, 1.0, 0.5)));
        let revision = fogs.revision;
        assert_eq!(fogs.row(FogScene::Level).params.y, 1.0);
        assert_eq!(fogs.row(FogScene::None), SceneFogRow::default());
        assert_eq!(fogs.row(FogScene::PickerStage), SceneFogRow::default());
        fogs.set(FogScene::Level, Some((Vec3::ONE, 1.0, 0.5)));
        assert_eq!(fogs.revision, revision);
        fogs.set(FogScene::Level, None);
        assert_ne!(fogs.revision, revision);
    }

    /// The shared buffer is made once with every row, and a change of fog reaches its data without a modification
    /// of the buffer asset: nothing bound to it is prepared again (#597).
    #[test]
    fn a_fog_change_reaches_the_buffer_without_modifying_it() {
        let mut app = App::new();
        app.add_plugins(bevy::asset::AssetPlugin::default())
            .init_asset::<ShaderBuffer>()
            .init_resource::<SceneFogs>()
            .add_systems(PostUpdate, sync_scene_fog);
        app.update();
        app.world_mut()
            .resource_mut::<Messages<AssetEvent<ShaderBuffer>>>()
            .clear();

        app.world_mut()
            .resource_mut::<SceneFogs>()
            .set(FogScene::Level, Some((Vec3::new(0.5, 0.25, 0.125), 2.0, 0.25)));
        app.update();

        let buffers = app.world().resource::<Assets<ShaderBuffer>>();
        let data = floats(buffers.get(&SCENE_FOG).unwrap().cast_slice::<u8>().unwrap());
        assert_eq!(data.len(), FogScene::ROWS * 16);
        let level = FogScene::Level as usize * 16;
        assert_eq!(
            data[level..level + 16],
            [
                0.5, 0.25, 0.125, 4.0, 0.75, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0
            ]
        );
        assert!(data[..16].iter().all(|f| *f == 0.0), "the no-fog row stays clear");
        let modified = app
            .world()
            .resource::<Messages<AssetEvent<ShaderBuffer>>>()
            .iter_current_update_messages()
            .filter(|e| matches!(e, AssetEvent::Modified { .. }))
            .count();
        assert_eq!(modified, 0);
    }

    #[test]
    fn fog_row_encodes_outdoor_sun_direction_and_colour_for_inscattering() {
        let row = SceneFogRow::of_with_sun(
            Some((Vec3::new(0.2, 0.3, 0.4), 0.1, 0.8)),
            Some((Vec3::new(0.0, 0.0, -1.0), Vec3::new(1.0, 0.8, 0.5))),
        );
        assert_eq!(row.sun_dir.w, 1.0);
        // DAO -Z travel -> toward sun is DAO +Z -> Bevy +Y.
        assert!((row.sun_dir.truncate() - Vec3::Y).length() < 1e-5);
        assert_eq!(row.sun_colour, Vec4::new(1.0, 0.8, 0.5, 0.0));
        // Black sun disables in-scattering cleanly.
        let dark = SceneFogRow::of_with_sun(
            Some((Vec3::new(0.2, 0.3, 0.4), 0.1, 0.8)),
            Some((Vec3::new(0.0, 0.0, -1.0), Vec3::ZERO)),
        );
        assert_eq!(dark.sun_dir, Vec4::ZERO);
    }
}
