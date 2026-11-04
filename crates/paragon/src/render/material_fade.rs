//! A mesh faded by a camera-side rule: its materials copied at the first fade, the opacity written on the copy, the
//! original given back at 1 (the roofs' and the near fade's, camera/; the open doors', world/doors.rs).

use crate::render::material::{DaoCharacter, DaoStatic};
use crate::render::render_path::{PathMaterials, Vanilla};
pub(crate) use crate::render::state::FadeMode;
use bevy::prelude::*;

/// A mesh faded by the camera: the materials it had and its own copies, which the fade writes.
#[derive(Component)]
pub(crate) struct CameraFaded {
    original: PathMaterials,
    own: PathMaterials,
}

impl CameraFaded {
    /// The character material the mesh had before the fade, which it gets back after: what an effect's remote
    /// material must reach as well as the copy bound meanwhile (render/vfx/remote.rs `remote_materials`).
    pub(crate) fn original_character(&self) -> Option<&Handle<DaoCharacter>> {
        match &self.original.vanilla {
            Vanilla::Character(h) => Some(h),
            _ => None,
        }
    }
}

#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct FadeAssets<'w> {
    statics: ResMut<'w, Assets<DaoStatic>>,
    characters: ResMut<'w, Assets<DaoCharacter>>,
    standard: ResMut<'w, Assets<StandardMaterial>>,
}

impl FadeAssets<'_> {
    /// One mesh at `alpha`: its own copies made at the first fade, the opacity and the enhanced alpha the original's
    /// times `alpha`, blended and under the render state `mode` (the caller's) overrides; at 1 its materials given back
    /// (or, where something else has since given it others, those set back to the original's opacity and blending).
    pub(crate) fn set(
        &mut self,
        commands: &mut Commands,
        entity: Entity,
        materials: &mut PathMaterials,
        faded: Option<&CameraFaded>,
        alpha: f32,
        mode: FadeMode,
    ) {
        if alpha >= 1.0 {
            let Some(faded) = faded else { return };
            if same(materials, &faded.own) {
                *materials = faded.original.clone();
            } else {
                self.write(materials, &faded.original, 1.0, mode);
            }
            commands.entity(entity).try_remove::<CameraFaded>();
            return;
        }
        let original = match faded {
            Some(f) => f.original.clone(),
            None => {
                let original = materials.clone();
                let own = PathMaterials {
                    vanilla: match &original.vanilla {
                        Vanilla::Static(h) => self
                            .statics
                            .get(h)
                            .cloned()
                            .map_or(original.vanilla.clone(), |m| Vanilla::Static(self.statics.add(m))),
                        Vanilla::Character(h) => self
                            .characters
                            .get(h)
                            .cloned()
                            .map_or(original.vanilla.clone(), |m| Vanilla::Character(self.characters.add(m))),
                        other => other.clone(),
                    },
                    instance: original.instance,
                    enhanced: self
                        .standard
                        .get(&original.enhanced)
                        .cloned()
                        .map_or(original.enhanced.clone(), |m| self.standard.add(m)),
                };
                *materials = own.clone();
                commands.entity(entity).try_insert(CameraFaded {
                    original: original.clone(),
                    own,
                });
                original
            }
        };
        self.write(materials, &original, alpha, mode);
    }

    /// `alpha` times the original's opacity on `materials`, blended below 1, the original's blending at 1.
    fn write(&mut self, materials: &PathMaterials, original: &PathMaterials, alpha: f32, mode: FadeMode) {
        match (&materials.vanilla, &original.vanilla) {
            (Vanilla::Static(h), Vanilla::Static(o)) => {
                let Some((opacity, state)) = self.statics.get(o).map(|m| (m.params.misc.x, m.state)) else {
                    return;
                };
                if let Some(mut m) = self.statics.get_mut(h) {
                    m.params.misc.x = opacity * alpha;
                    m.state = if alpha < 1.0 { state.faded(mode) } else { state };
                }
            }
            (Vanilla::Character(h), Vanilla::Character(o)) => {
                let Some((opacity, state)) = self.characters.get(o).map(|m| (m.params.misc.x, m.state)) else {
                    return;
                };
                if let Some(mut m) = self.characters.get_mut(h) {
                    m.params.misc.x = opacity * alpha;
                    m.state = if alpha < 1.0 { state.faded(mode) } else { state };
                }
            }
            _ => {}
        }
        let Some((base, mode)) = self
            .standard
            .get(&original.enhanced)
            .map(|m| (m.base_color.alpha(), m.alpha_mode))
        else {
            return;
        };
        if let Some(mut m) = self.standard.get_mut(&materials.enhanced) {
            m.base_color.set_alpha(base * alpha);
            m.alpha_mode = if alpha < 1.0 { AlphaMode::Blend } else { mode };
        }
    }
}

/// Whether two meshes' materials are the same handles.
fn same(a: &PathMaterials, b: &PathMaterials) -> bool {
    let vanilla = match (&a.vanilla, &b.vanilla) {
        (Vanilla::Static(x), Vanilla::Static(y)) => x == y,
        (Vanilla::Character(x), Vanilla::Character(y)) => x == y,
        _ => true,
    };
    vanilla && a.enhanced == b.enhanced
}
