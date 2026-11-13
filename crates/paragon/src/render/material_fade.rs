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
}

/// The opacity below which `AnimBase::ApplyModelOpacity` raises it (the FLDZ at 0x00A612D3, stored over it at 0x00A612E0).
pub(crate) const MODEL_OPACITY_FLOOR: f32 = 0.0;
/// The opacity from which `AnimBase::ApplyModelOpacity` ends the fade instead (the FLD1 at 0x00A61344).
pub(crate) const MODEL_OPACITY_FULL: f32 = 1.0;
/// The mml_fOpacityMultiplier `MaterialStateOverride::End` leaves (the FLD1 at 0x004F3289), whatever the material had.
pub(crate) const ENDED_MULTIPLIER: f32 = 1.0;

/// What a model's opacity does to each of its meshes' materials.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ModelOpacity {
    /// Below 1: mml_fOpacityMultiplier is the opacity itself (`SetMaterialOpacity` 0x004F4900 -> `SetOpacity` 0x004F43C0
    /// writes it over the instance's own), the pass blended under mode 4 ([`FadeMode::Model`]).
    Faded(f32),
    /// At 1 or more, or NaN: `MaterialStateOverride::End` (0x004F3200): the pass's own state again, the multiplier
    /// [`ENDED_MULTIPLIER`].
    Ended,
}

/// `AnimBase::ApplyModelOpacity` (0x00A61280): a model given an opacity. Below 0 it is 0 (0x00A612D5-0x00A612E0; a NaN is
/// kept, the FCOM being unordered); below 1 every mesh is faded to it, else every mesh's fade ends (the FCOMP at 0x00A61346,
/// whose JNZ at 0x00A6134F takes the end for 1, more, or a NaN). A mesh is faded only from idle or from mode 4 already
/// (`IsIdle` 0x004F25B0, `SetMaterialOpacity`'s mode test 0x004F4907): Paragon's model fades and its roof cutoff never
/// share a mesh. Not drawn here: the nodes' flag 0x10 (Umbra's occluder property, 0x0053AD40) and the caller's 0x80000,
/// the object's flag 0x4000 (slots 0x9C and 0xA0, its Umbra proxy) and the last opacity kept at 0x00C4C150, none of which
/// Paragon has a reader of.
pub(crate) fn apply_model_opacity(opacity: f32) -> ModelOpacity {
    let opacity = if opacity < MODEL_OPACITY_FLOOR {
        MODEL_OPACITY_FLOOR
    } else {
        opacity
    };
    if opacity < MODEL_OPACITY_FULL {
        ModelOpacity::Faded(opacity)
    } else {
        ModelOpacity::Ended
    }
}

impl FadeAssets<'_> {
    /// One mesh at `alpha`: its own copies made at the first fade, blended and under the render state `mode` (the caller's)
    /// overrides. A cutoff's opacity is the original's times `alpha`, and at 1 its materials are given back (or, where
    /// something else has since given it others, those set back to the original's opacity and blending). A model's is
    /// [`apply_model_opacity`]'s: the opacity itself, and at its end the multiplier 1 and the pass's own state (the
    /// original given back when that is what it has), on a mesh never faded too: `End` (0x004F3200) writes 1 through the
    /// instance's parameter where it has one (`GetFloatParameter` 0x004F2FD0), and a multiplier other than 1 is one its
    /// material gave it.
    pub(crate) fn set(
        &mut self,
        commands: &mut Commands,
        entity: Entity,
        materials: &mut PathMaterials,
        faded: Option<&CameraFaded>,
        alpha: f32,
        mode: FadeMode,
    ) {
        let alpha = match mode {
            FadeMode::Model => match apply_model_opacity(alpha) {
                ModelOpacity::Faded(alpha) => Some(alpha),
                ModelOpacity::Ended => None,
            },
            _ => (!(alpha >= 1.0)).then_some(alpha),
        };
        let Some(alpha) = alpha else {
            let Some(faded) = faded else {
                // `End` (0x00A61493) is run on every mesh, faded before or not: one whose multiplier is not the one it
                // leaves is given it on a copy of its own, the material being shared.
                if !self.ends_as_original(materials, mode) {
                    let original = materials.clone();
                    *materials = self.own(&original);
                    self.write(materials, &original, None, mode);
                }
                return;
            };
            if same(materials, &faded.own) && self.ends_as_original(&faded.original, mode) {
                *materials = faded.original.clone();
            } else {
                self.write(materials, &faded.original, None, mode);
            }
            commands.entity(entity).try_remove::<CameraFaded>();
            return;
        };
        let original = match faded {
            Some(f) => f.original.clone(),
            None => {
                let original = materials.clone();
                let own = self.own(&original);
                *materials = own.clone();
                commands.entity(entity).try_insert(CameraFaded {
                    original: original.clone(),
                    own,
                });
                original
            }
        };
        self.write(materials, &original, Some(alpha), mode);
    }

    /// Copies of `original`'s materials, a mesh's own to write.
    fn own(&mut self, original: &PathMaterials) -> PathMaterials {
        PathMaterials {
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
        }
    }

    /// Whether the fade's end leaves the original's materials as they are: a cutoff's always, a model's when the original's
    /// multiplier is already the one `End` leaves.
    fn ends_as_original(&self, original: &PathMaterials, mode: FadeMode) -> bool {
        if mode != FadeMode::Model {
            return true;
        }
        let opacity = match &original.vanilla {
            Vanilla::Static(o) => self.statics.get(o).map(|m| m.params.misc.x),
            Vanilla::Character(o) => self.characters.get(o).map(|m| m.params.misc.x),
            _ => None,
        };
        opacity.is_none_or(|x| x == ENDED_MULTIPLIER)
    }

    /// The fade at `alpha` (none: ended) on `materials`, from the original's opacity and state: blended while faded, the
    /// original's blending at the end; the opacity [`multiplier`]'s.
    fn write(&mut self, materials: &PathMaterials, original: &PathMaterials, alpha: Option<f32>, mode: FadeMode) {
        match (&materials.vanilla, &original.vanilla) {
            (Vanilla::Static(h), Vanilla::Static(o)) => {
                let Some((opacity, state)) = self.statics.get(o).map(|m| (m.params.misc.x, m.state)) else {
                    return;
                };
                if let Some(mut m) = self.statics.get_mut(h) {
                    m.params.misc.x = multiplier(opacity, alpha, mode);
                    m.state = if alpha.is_some() { state.faded(mode) } else { state };
                }
            }
            (Vanilla::Character(h), Vanilla::Character(o)) => {
                let Some((opacity, state)) = self.characters.get(o).map(|m| (m.params.misc.x, m.state)) else {
                    return;
                };
                if let Some(mut m) = self.characters.get_mut(h) {
                    m.params.misc.x = multiplier(opacity, alpha, mode);
                    m.state = if alpha.is_some() { state.faded(mode) } else { state };
                }
            }
            _ => {}
        }
    }
}

/// The mml_fOpacityMultiplier of a mesh whose original has `opacity`, faded to `alpha` (none: ended) by `mode`: a model's
/// is the alpha itself, [`ENDED_MULTIPLIER`] at the end (`ApplyModelOpacity` 0x00A61280); a cutoff's the original's times
/// the alpha, the original's at the end.
fn multiplier(opacity: f32, alpha: Option<f32>, mode: FadeMode) -> f32 {
    match (alpha, mode) {
        (Some(alpha), FadeMode::Model) => alpha,
        (None, FadeMode::Model) => ENDED_MULTIPLIER,
        (Some(alpha), _) => opacity * alpha,
        (None, _) => opacity,
    }
}

/// Whether two meshes' materials are the same handles.
fn same(a: &PathMaterials, b: &PathMaterials) -> bool {
    match (&a.vanilla, &b.vanilla) {
        (Vanilla::Static(x), Vanilla::Static(y)) => x == y,
        (Vanilla::Character(x), Vanilla::Character(y)) => x == y,
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::material::DaoStaticParams;
    use crate::render::state::Draw;
    use bevy::ecs::system::RunSystemOnce;
    use bevy::render::render_resource::{BlendFactor, CompareFunction, Face};

    /// Fixture: a pass's own state, opaque and depth-written.
    fn pass() -> Draw {
        Draw {
            depth_test: true,
            depth_write: true,
            depth_compare: CompareFunction::LessEqual,
            cull: Some(Face::Back),
            blend: None,
            color_write_mask: 0xF,
            depth_bias: 0,
            slope_bias: 0,
            alpha_test: None,
        }
    }

    fn world() -> World {
        let mut world = World::new();
        world.init_resource::<Assets<DaoStatic>>();
        world.init_resource::<Assets<DaoCharacter>>();
        world
    }

    /// A static material whose own mml_fOpacityMultiplier is `opacity`.
    fn material(world: &mut World, opacity: f32) -> Handle<DaoStatic> {
        world.resource_mut::<Assets<DaoStatic>>().add(DaoStatic {
            params: DaoStaticParams {
                misc: Vec4::new(opacity, 1.0, 0.0, 0.0),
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
            state: pass(),
        })
    }

    fn mesh(world: &mut World, material: &Handle<DaoStatic>) -> Entity {
        world
            .spawn(PathMaterials {
                vanilla: Vanilla::Static(material.clone()),
                instance: None,
            })
            .id()
    }

    fn fade(world: &mut World, mesh: Entity, alpha: f32, mode: FadeMode) {
        world
            .run_system_once(
                move |mut commands: Commands,
                      mut assets: FadeAssets,
                      mut meshes: Query<(&mut PathMaterials, Option<&CameraFaded>)>| {
                    let (mut materials, faded) = meshes.get_mut(mesh).unwrap();
                    assets.set(&mut commands, mesh, &mut materials, faded, alpha, mode);
                },
            )
            .unwrap();
    }

    fn handle(world: &World, mesh: Entity) -> Handle<DaoStatic> {
        match &world.get::<PathMaterials>(mesh).unwrap().vanilla {
            Vanilla::Static(h) => h.clone(),
            _ => panic!("a static mesh"),
        }
    }

    /// The multiplier and the state the mesh is drawn with.
    fn drawn(world: &World, mesh: Entity) -> (f32, Draw) {
        let m = world.resource::<Assets<DaoStatic>>().get(&handle(world, mesh)).unwrap();
        (m.params.misc.x, m.state)
    }

    fn own(world: &World, material: &Handle<DaoStatic>) -> f32 {
        world
            .resource::<Assets<DaoStatic>>()
            .get(material)
            .unwrap()
            .params
            .misc
            .x
    }

    /// 0x004F43C0 writes the opacity over the instance's multiplier: a material whose own is 0.5, given 0.25, is drawn at
    /// 0.25, not 0.125; the material it shares with others keeps its 0.5.
    #[test]
    fn a_model_below_one_is_drawn_at_the_opacity_itself_not_times_its_own() {
        let mut world = world();
        let material = material(&mut world, 0.5);
        let part = mesh(&mut world, &material);
        fade(&mut world, part, 0.25, FadeMode::Model);
        assert_eq!(apply_model_opacity(0.25), ModelOpacity::Faded(0.25));
        assert_eq!(drawn(&world, part).0, 0.25);
        assert_eq!(own(&world, &material), 0.5);
    }

    /// Mode 4's states (0x00A613B1-0x00A613CB): blend on, SRCALPHA over INVSRCALPHA; the depth test and write untouched.
    #[test]
    fn a_faded_model_blends_over_its_pass_with_its_depth_left() {
        let mut world = world();
        let material = material(&mut world, 1.0);
        let part = mesh(&mut world, &material);
        fade(&mut world, part, 0.5, FadeMode::Model);
        let (_, state) = drawn(&world, part);
        let blend = state.blend.expect("blended");
        assert_eq!(blend.color.src_factor, BlendFactor::SrcAlpha);
        assert_eq!(blend.color.dst_factor, BlendFactor::OneMinusSrcAlpha);
        assert!(state.depth_test && state.depth_write);
        assert_eq!(state.depth_compare, pass().depth_compare);
        assert_eq!(state.cull, pass().cull);
    }

    /// 0x00A612D3-0x00A612E0: below 0 is 0, faded to a multiplier of 0.
    #[test]
    fn an_opacity_below_zero_is_drawn_as_zero() {
        assert_eq!(apply_model_opacity(-0.5), ModelOpacity::Faded(MODEL_OPACITY_FLOOR));
        let mut world = world();
        let material = material(&mut world, 1.0);
        let part = mesh(&mut world, &material);
        fade(&mut world, part, -0.5, FadeMode::Model);
        let (opacity, state) = drawn(&world, part);
        assert_eq!(opacity, MODEL_OPACITY_FLOOR);
        assert!(state.blend.is_some());
    }

    /// The FCOMP at 0x00A61346: 1 or more ends the fade (End 0x004F3200): multiplier 1, the pass's own state.
    #[test]
    fn an_opacity_of_one_or_more_ends_the_fade() {
        assert_eq!(apply_model_opacity(0.999), ModelOpacity::Faded(0.999));
        assert_eq!(apply_model_opacity(MODEL_OPACITY_FULL), ModelOpacity::Ended);
        assert_eq!(apply_model_opacity(2.0), ModelOpacity::Ended);
        for given in [MODEL_OPACITY_FULL, 2.0] {
            let mut world = world();
            let material = material(&mut world, 1.0);
            let part = mesh(&mut world, &material);
            fade(&mut world, part, 0.5, FadeMode::Model);
            fade(&mut world, part, given, FadeMode::Model);
            assert_eq!(drawn(&world, part), (ENDED_MULTIPLIER, pass()));
            assert!(world.get::<CameraFaded>(part).is_none());
        }
    }

    /// End writes 1.0 (0x004F3289), not the material's own: a material whose own multiplier is 0.5, faded and brought back,
    /// is drawn at 1.
    #[test]
    fn the_end_leaves_the_multiplier_at_one_whatever_the_material_had() {
        let mut world = world();
        let material = material(&mut world, 0.5);
        let part = mesh(&mut world, &material);
        fade(&mut world, part, 0.25, FadeMode::Model);
        fade(&mut world, part, 1.0, FadeMode::Model);
        assert_eq!(drawn(&world, part), (ENDED_MULTIPLIER, pass()));
        assert_eq!(own(&world, &material), 0.5);
    }

    /// The exe ends every mesh on every opacity of 1 it is given, faded before or not (End 0x004F3200 needs no fade
    /// before it): a mesh never faded, whose own multiplier is 0.5, given 1 is drawn at 1 under its own state.
    #[test]
    fn a_mesh_never_faded_given_one_is_drawn_at_one() {
        let mut world = world();
        let material = material(&mut world, 0.5);
        let part = mesh(&mut world, &material);
        fade(&mut world, part, 1.0, FadeMode::Model);
        assert_eq!(drawn(&world, part), (ENDED_MULTIPLIER, pass()));
    }

    /// End's write of 1.0 (0x004F3289) over a multiplier already 1 changes nothing: a mesh never faded whose material is
    /// at 1 keeps the material it shares, unblended, and is not marked faded; a NaN given does the same.
    #[test]
    fn a_mesh_never_faded_already_at_one_keeps_its_shared_material() {
        for given in [MODEL_OPACITY_FULL, 3.0, f32::NAN] {
            let mut world = world();
            let material = material(&mut world, 1.0);
            let part = mesh(&mut world, &material);
            fade(&mut world, part, given, FadeMode::Model);
            assert_eq!(handle(&world, part), material);
            assert_eq!(drawn(&world, part), (ENDED_MULTIPLIER, pass()));
            assert!(world.get::<CameraFaded>(part).is_none());
        }
    }

    /// The end on a mesh never faded writes its own instance only (slot 0x18, 0x00A6148B): the material it shares with
    /// others keeps its 0.5, and a fade after it is the opacity itself again, blended.
    #[test]
    fn the_end_on_a_mesh_never_faded_leaves_the_shared_material_and_fades_again() {
        let mut world = world();
        let material = material(&mut world, 0.5);
        let part = mesh(&mut world, &material);
        fade(&mut world, part, 1.0, FadeMode::Model);
        assert_eq!(own(&world, &material), 0.5);
        fade(&mut world, part, 0.25, FadeMode::Model);
        assert_eq!(drawn(&world, part), (0.25, pass().faded(FadeMode::Model)));
        fade(&mut world, part, 1.0, FadeMode::Model);
        assert_eq!(drawn(&world, part), (ENDED_MULTIPLIER, pass()));
        assert_eq!(own(&world, &material), 0.5);
    }

    /// A NaN is not clamped (unordered FCOM at 0x00A612D5) and takes the end (unordered FCOMP at 0x00A61346).
    #[test]
    fn a_nan_opacity_ends_the_fade() {
        assert_eq!(apply_model_opacity(f32::NAN), ModelOpacity::Ended);
        let mut world = world();
        let material = material(&mut world, 1.0);
        let part = mesh(&mut world, &material);
        fade(&mut world, part, 0.5, FadeMode::Model);
        fade(&mut world, part, f32::NAN, FadeMode::Model);
        assert_eq!(drawn(&world, part), (ENDED_MULTIPLIER, pass()));
    }

    /// Already in mode 4, `SetMaterialOpacity` succeeds (0x00A61395): the multiplier is the new opacity, still blended.
    #[test]
    fn a_fade_again_rewrites_the_opacity_and_stays_blended() {
        let mut world = world();
        let material = material(&mut world, 0.5);
        let part = mesh(&mut world, &material);
        fade(&mut world, part, 0.75, FadeMode::Model);
        fade(&mut world, part, 0.25, FadeMode::Model);
        let (opacity, state) = drawn(&world, part);
        assert_eq!(opacity, 0.25);
        assert_eq!(state, pass().faded(FadeMode::Model));
    }

    /// The loop over every mesh (0x00A61371-0x00A6143A): two meshes sharing one material are each drawn at the opacity,
    /// each on its own copy, the shared material untouched.
    #[test]
    fn every_mesh_of_a_model_is_given_the_same_opacity() {
        let mut world = world();
        let material = material(&mut world, 1.0);
        let parts = [mesh(&mut world, &material), mesh(&mut world, &material)];
        for part in parts {
            fade(&mut world, part, 0.25, FadeMode::Model);
        }
        for part in parts {
            assert_eq!(drawn(&world, part).0, 0.25);
        }
        assert_ne!(handle(&world, parts[0]), handle(&world, parts[1]));
        assert_eq!(own(&world, &material), 1.0);
    }

    /// The roof cutoff shares `set` but not the model's rule (`ApplyCutoffToMesh` 0x00466930 never calls End): its opacity
    /// is the material's own times the alpha, and at 1 the material is given back.
    #[test]
    fn a_roof_cutoff_keeps_its_own_rule() {
        let mut world = world();
        let material = material(&mut world, 0.5);
        let part = mesh(&mut world, &material);
        fade(&mut world, part, 0.5, FadeMode::Cutoff);
        assert_eq!(drawn(&world, part).0, 0.25);
        fade(&mut world, part, 1.0, FadeMode::Cutoff);
        assert_eq!(handle(&world, part), material);
        assert_eq!(drawn(&world, part), (0.5, pass()));
    }
}
