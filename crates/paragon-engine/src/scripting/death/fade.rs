//! Corpse opacity and per-part material state.

use crate::scripting::Draws;
use bevy::prelude::*;
use paragon_core::game::combat::CreatureData;
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object::model_state::ModelState;
use std::collections::VecDeque;
use std::sync::Arc;

/// A figure's mesh while its corpse fades (`fade_corpses`): its material made its own, and the pass's own state and
/// draw-group order, which the fade's end gives back (`MaterialStateOverride::End` 0x004F3200).
#[derive(Component)]
#[component(storage = "SparseSet")]
pub(crate) struct Fading(crate::render::state::Draw, f32, crate::render::state::GroupOrders);

/// A decaying corpse's fade (decay.rs, the creature's alpha at +0x190, 1 to 0 over its last 2 s): drawn as the game's
/// mml_fOpacityMultiplier over its character materials, which blend while it is below 1 (the corpse is destroyed when
/// the fade ends, so nothing is put back). The character materials are the figure's own (level.rs makes one per part).
pub(in crate::scripting) fn fade_corpses(
    In(fades): In<Arc<Vec<(Entity, f32)>>>,
    mut commands: Commands,
    children: Query<&Children>,
    mut meshes: Query<(&mut crate::render::render_path::PathMaterials, Option<&Fading>)>,
    mut characters: ResMut<Assets<crate::render::material::DaoCharacter>>,
    mut pending: Local<VecDeque<Entity>>,
) {
    for &(entity, alpha) in fades.iter() {
        if let Ok(parts) = children.get(entity) {
            pending.extend(parts.iter());
        }
        while let Some(part) = pending.pop_front() {
            // Keep breadth-first order while reusing the traversal queue across corpses and frames.
            if let Ok(parts) = children.get(part) {
                pending.extend(parts.iter());
            }
            if let Ok((mut materials, fading)) = meshes.get_mut(part) {
                fade_part(&mut commands, part, &mut materials, fading, alpha, &mut characters);
            }
        }
    }
}

/// [`fade_corpses`]'s reading of the rules: each decaying corpse's opacity, by its drawing.
pub(in crate::scripting) fn corpse_fades(
    creatures: Query<(Entity, &Draws)>,
    objects: Query<(&CreatureData, &ModelState), With<Object>>,
    mut fades: Local<Arc<Vec<(Entity, f32)>>>,
) -> Arc<Vec<(Entity, f32)>> {
    // The pipe consumes its share before the next run, so the collection keeps its capacity.
    let buffer = Arc::make_mut(&mut fades);
    buffer.clear();
    buffer.extend(creatures.iter().filter_map(|(entity, draws)| {
        let (creature, model) = objects.get(draws.0).ok()?;
        // ApplyFade multiplies the stored corpse fade by the object's alpha-effects scale.
        Some((entity, creature.decay.fade? * model.fade_scale))
    }));
    Arc::clone(&fades)
}

/// One mesh given the model's opacity `alpha` (`AnimBase::ApplyModelOpacity` 0x00A61280,
/// `render::material_fade::apply_model_opacity`): below 1 mml_fOpacityMultiplier on its character material is `alpha`,
/// blended; at 1 it is 1, under the pass's own state. The first fade makes the material its own (`Fading`), as a model
/// drawn at run time (an arrow, arrows.rs) shares its materials with those drawn with it.
pub(crate) fn fade_part(
    commands: &mut Commands,
    part: Entity,
    materials: &mut crate::render::render_path::PathMaterials,
    fading: Option<&Fading>,
    alpha: f32,
    characters: &mut Assets<crate::render::material::DaoCharacter>,
) {
    use crate::render::material_fade::{ENDED_MULTIPLIER, faded_state};
    use crate::render::render_path::Vanilla;
    use paragon_core::rendering::material_instance::{ModelOpacity, apply_model_opacity};
    let (own_state, own_order, own_orders) = if let Some(fading) = fading {
        (fading.0, fading.1, fading.2)
    } else {
        let Vanilla::Character(handle) = &materials.vanilla else {
            return;
        };
        let original = materials.original_character().unwrap_or(handle);
        let Some((state, order, orders)) = characters.get(original).map(|m| (m.state, m.order, m.orders)) else {
            return;
        };
        let Some(own) = characters.get(handle).cloned() else {
            return;
        };
        materials.vanilla = Vanilla::Character(characters.add(own));
        materials.override_state = None;
        commands.entity(part).insert(Fading(state, order, orders));
        (state, order, orders)
    };
    if let Vanilla::Character(handle) = &materials.vanilla
        && let Some(mut m) = characters.get_mut(handle)
    {
        match apply_model_opacity(alpha) {
            // At exactly 0 (the fade's end) the passes are not drawn (`MaterialObjectInstance::Render` 0x004F5840).
            // Corpse decay passes `flag = true` to `AnimBase::ApplyModelOpacity` (0x00A61280), setting
            // `FADEOUT_OBJECT | FADEOUT_PRE_EMITTER` (0x80010 -> `PreEmitterFadeoutGeometry`, excluded from shadow maps).
            ModelOpacity::Faded(alpha) => {
                m.params.misc.x = alpha;
                m.state = faded_state(own_state, Some(alpha), crate::render::state::FadeMode::Model);
                m.order = own_orders.faded_order(own_order, crate::render::state::FadeMode::Model, true);
                commands.entity(part).try_insert(crate::render::shadow::FadeoutObject);
            }
            ModelOpacity::Ended => {
                m.params.misc.x = ENDED_MULTIPLIER;
                m.state = own_state;
                m.order = own_order;
                commands
                    .entity(part)
                    .try_remove::<crate::render::shadow::FadeoutObject>();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::material::{DaoCharacter, DaoCharacterParams};
    use crate::render::material_fade::ENDED_MULTIPLIER;
    use crate::render::render_path::{PathMaterials, Vanilla};
    use crate::render::state::{Draw, FadeMode};
    use bevy::ecs::system::RunSystemOnce;
    use paragon_core::rendering::material_instance::MODEL_OPACITY_FLOOR;

    fn world() -> World {
        let mut world = World::new();
        world.init_resource::<Assets<DaoCharacter>>();
        world
    }

    /// A character material whose own mml_fOpacityMultiplier is `opacity`.
    fn material(world: &mut World, opacity: f32) -> Handle<DaoCharacter> {
        world.resource_mut::<Assets<DaoCharacter>>().add(DaoCharacter {
            origin: None,
            params: DaoCharacterParams {
                misc: Vec4::new(opacity, 1.0, 0.0, 0.0),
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
            order: -18_000.0,
            orders: crate::render::state::GroupOrders {
                base: -18_000.0,
                cutoff: -19_000.0,
                fadeout: -12_000.0,
                pre_emitter: -13_000.0,
                lod_fade: -8_000.0,
            },
            after_opaque: false,
        })
    }

    fn part(world: &mut World, vanilla: Vanilla) -> Entity {
        world.spawn(PathMaterials::new(vanilla, None)).id()
    }

    fn fade(world: &mut World, part: Entity, alpha: f32) {
        world
            .run_system_once(
                move |mut commands: Commands,
                      mut meshes: Query<(&mut PathMaterials, Option<&Fading>)>,
                      mut characters: ResMut<Assets<DaoCharacter>>| {
                    let (mut materials, fading) = meshes.get_mut(part).unwrap();
                    fade_part(&mut commands, part, &mut materials, fading, alpha, &mut characters);
                },
            )
            .unwrap();
    }

    fn handle(world: &World, part: Entity) -> Handle<DaoCharacter> {
        match &world.get::<PathMaterials>(part).unwrap().vanilla {
            Vanilla::Character(h) => h.clone(),
            _ => panic!("a character mesh"),
        }
    }

    /// The multiplier and the state the part is drawn with.
    fn drawn(world: &World, part: Entity) -> (f32, Draw) {
        let m = world
            .resource::<Assets<DaoCharacter>>()
            .get(&handle(world, part))
            .unwrap();
        (m.params.misc.x, m.state)
    }

    /// `ApplyModelOpacity` 0x00A61280 below 1: the multiplier is the opacity itself (0x004F43C0), not times the
    /// material's own, blended under mode 4; the material shared with others is untouched.
    #[test]
    fn a_corpse_part_below_one_is_drawn_at_the_opacity_blended() {
        let mut world = world();
        let material = material(&mut world, 0.5);
        let part = part(&mut world, Vanilla::Character(material.clone()));
        fade(&mut world, part, 0.25);
        assert_eq!(drawn(&world, part), (0.25, Draw::opaque().faded(FadeMode::Model)));
        assert_eq!(
            world
                .resource::<Assets<DaoCharacter>>()
                .get(&material)
                .unwrap()
                .params
                .misc
                .x,
            0.5
        );
    }

    /// Below 0 is 0 (0x00A612D3-0x00A612E0), and a faded instance at exactly 0 draws none of its passes
    /// (`MaterialObjectInstance::Render` 0x004F5840, 0x004F58DD to 0x004F58EA): neither colour nor depth is written, at
    /// the fade's own 0 as well. Just above 0 the part is drawn, blended under mode 4.
    #[test]
    fn a_corpse_part_at_zero_or_below_draws_nothing() {
        let mut world = world();
        let material = material(&mut world, 1.0);
        let part = part(&mut world, Vanilla::Character(material));
        for alpha in [-1.0, 0.0] {
            fade(&mut world, part, alpha);
            let (opacity, state) = drawn(&world, part);
            assert_eq!(opacity, MODEL_OPACITY_FLOOR);
            assert_eq!(state, Draw::opaque().faded(FadeMode::Model).skipped());
            assert!(!state.depth_write && state.color_write_mask == 0);
        }
        fade(&mut world, part, 0.01);
        assert_eq!(drawn(&world, part), (0.01, Draw::opaque().faded(FadeMode::Model)));
    }

    /// 1 or more ends it (End 0x004F3200): multiplier 1 and the pass's own state, unblended, whether faded before or
    /// not.
    #[test]
    fn a_corpse_part_at_one_is_drawn_unblended_at_one() {
        let mut world = world();
        let material = material(&mut world, 0.5);
        let at_once = part(&mut world, Vanilla::Character(material.clone()));
        fade(&mut world, at_once, 1.0);
        assert_eq!(drawn(&world, at_once), (ENDED_MULTIPLIER, Draw::opaque()));
        let after = part(&mut world, Vanilla::Character(material));
        fade(&mut world, after, 0.5);
        fade(&mut world, after, 1.0);
        assert_eq!(drawn(&world, after), (ENDED_MULTIPLIER, Draw::opaque()));
        fade(&mut world, after, 0.25);
        assert_eq!(drawn(&world, after), (0.25, Draw::opaque().faded(FadeMode::Model)));
    }

    /// A NaN ends the fade (the unordered FCOMP at 0x00A61346).
    #[test]
    fn a_corpse_part_given_nan_is_drawn_unblended_at_one() {
        let mut world = world();
        let material = material(&mut world, 1.0);
        let part = part(&mut world, Vanilla::Character(material));
        fade(&mut world, part, 0.5);
        fade(&mut world, part, f32::NAN);
        assert_eq!(drawn(&world, part), (ENDED_MULTIPLIER, Draw::opaque()));
    }

    /// Every part of the model at the same opacity (0x00A61371-0x00A6143A), each on its own copy of a shared material.
    #[test]
    fn every_part_of_a_corpse_is_given_the_same_opacity_on_its_own_material() {
        let mut world = world();
        let material = material(&mut world, 1.0);
        let parts = [
            part(&mut world, Vanilla::Character(material.clone())),
            part(&mut world, Vanilla::Character(material.clone())),
        ];
        for p in parts {
            fade(&mut world, p, 0.25);
        }
        for p in parts {
            assert_eq!(drawn(&world, p).0, 0.25);
            assert_ne!(handle(&world, p), material);
        }
        assert_ne!(handle(&world, parts[0]), handle(&world, parts[1]));
    }

    /// No model, nothing done (0x00A612C1): a part with no character material is left as it is.
    #[test]
    fn a_part_with_no_model_material_is_left_alone() {
        let mut world = world();
        let part = part(&mut world, Vanilla::Character(Handle::default()));
        fade(&mut world, part, 0.25);
        assert_eq!(handle(&world, part), Handle::default());
        assert!(world.get::<Fading>(part).is_none());
    }

    #[test]
    fn corpse_fade_routes_to_pre_emitter_fadeout_order_and_excludes_from_shadows() {
        let mut world = world();
        let material = material(&mut world, 1.0);
        let part = part(&mut world, Vanilla::Character(material));
        fade(&mut world, part, 0.4);
        assert_eq!(
            world
                .resource::<Assets<DaoCharacter>>()
                .get(&handle(&world, part))
                .unwrap()
                .order,
            -13_000.0
        );
        assert!(world.get::<crate::render::shadow::FadeoutObject>(part).is_some());

        fade(&mut world, part, 1.0);
        assert_eq!(
            world
                .resource::<Assets<DaoCharacter>>()
                .get(&handle(&world, part))
                .unwrap()
                .order,
            -18_000.0
        );
        assert!(world.get::<crate::render::shadow::FadeoutObject>(part).is_none());
    }
}
