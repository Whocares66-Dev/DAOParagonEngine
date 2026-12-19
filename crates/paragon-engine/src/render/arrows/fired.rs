//! Models for ownerless script projectiles and projectiles whose owner has no drawn entity.

use super::creature::{Drawn, StickQueries, StickRequest, StickScene, along, stick_in_target};
use super::{ArrowPhase, ArrowSeen, model_of, place_crust};
use crate::scripting::ObjectDrawings;
use crate::vector::ToGlam;
use crate::world::level::{Install, LevelRoot, ShownArea, drawing::DrawModel};
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use paragon_core::game::effects::projectiles::{Projectile, drawn_projectile};
use paragon_core::scripting::value::OBJECT_INVALID;
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object::place::Place;
use paragon_core::world::state::object_table::{ObjectId, Objects};

/// A projectile of the script world drawn: its object, its prj_base row (+0x4A4) and its crust effect (+0x4AC); whether
/// the crust has been placed, and whether it has landed (`Landed` then runs it).
#[derive(Component, Debug)]
pub(super) struct Fired {
    pub(super) id: u32,
    pub(super) row: i32,
    pub(super) crust: i32,
    pub(super) crust_placed: bool,
    pub(super) landed: bool,
}
/// The projectiles of the script world drawn each frame, after core has flown them ([`FiredFrame::draw`]).
pub(super) fn draw_fired(mut commands: Commands, install: Res<Install>, shown: Res<ShownArea>, mut frame: FiredFrame) {
    frame.draw(
        &mut commands,
        shown.0,
        |row| model_of(&install.0, row),
        |row| crate::render::vfx::Landed::of_row(&install.0, row),
    );
}

#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct FiredFrame<'w, 's> {
    objects: ObjectDrawings<'w, 's>,
    places: Query<'w, 's, &'static Place>,
    projectiles: Query<'w, 's, (&'static ObjectId, &'static Projectile, &'static Place), With<Object>>,
    table: Res<'w, Objects>,
    drawn: Query<'w, 's, (Entity, &'static mut Fired)>,
    drawn_arrows: Query<'w, 's, &'static Drawn>,
    transforms: ParamSet<
        'w,
        's,
        (
            Query<'w, 's, &'static mut Transform, With<Fired>>,
            bevy::transform::helper::TransformHelper<'w, 's>,
        ),
    >,
    stick: StickQueries<'w, 's>,
    roots: Query<'w, 's, (Entity, &'static GlobalTransform), With<LevelRoot>>,
    arrived: Option<Res<'w, Messages<ArrowSeen>>>,
    arrived_cursor: Local<'s, bevy::ecs::message::MessageCursor<ArrowSeen>>,
    arrivals: Local<'s, HashMap<u32, ArrowSeen>>,
    ids: Local<'s, HashSet<u32>>,
}

/// One frame of the script world's projectiles drawn from the object table, `model` and `landed` reading prj_base.
/// Each `CProjectile` drawn in the area shown (core's [`drawn_projectile`]: flying, in no area or the one shown,
/// with no drawn owner — projectiles owned by a drawn creature or placeable run through [`super::creature::draw_arrows`])
/// gets its model, as `LoadModel` (0x007E7390) loads row +0x4A4's ModelName (the string at +0xC of its cache entry) and
/// the launch (0x007E80E0) plays its anim 501 (`ModelEffect`), under the level's root at its object's place (+0x4D0,
/// the source: `AttachToHoldNode` 0x007E6F70 sets the position there at 0x007E705D when it has no owner +0x4BC to hold
/// it). Each frame the drawn model follows its object, turned as the flight turns it
/// ([`paragon_core::game::combat::projectile::Flying::rotation`]). Its crust effect (+0x4AC, not 0) is placed on it, a
/// visual effect row owned by the projectile at scale 1 (`VfxManager::Place` from 0x007E7062, `FLD1` at 0x007E706E):
/// asked the frame after the model is made, once its nodes (and crust hooks) are drawn. On arrival
/// (`CProjectile::Arrive` 0x007E90B0), it attaches to its target's crust hook via [`stick_in_target`]
/// (`CProjectile::StickInTarget` 0x007E79D0) and is left to `Landed`.
impl FiredFrame<'_, '_> {
    pub(super) fn draw(
        &mut self,
        commands: &mut Commands,
        shown: Option<u32>,
        model: impl Fn(i32) -> Option<String>,
        landed: impl Fn(i32) -> crate::render::vfx::Landed,
    ) {
        let Ok((root, root_at)) = self.roots.single() else {
            return;
        };
        let to_level = root_at.affine().inverse();
        self.arrivals.clear();
        if let Some(messages) = &self.arrived {
            for &ev in self.arrived_cursor.read(messages) {
                if matches!(ev.phase, ArrowPhase::Arrived { .. }) {
                    self.arrivals.insert(ev.key, ev);
                }
            }
        }
        self.ids.clear();
        for (entity, mut d) in &mut self.drawn {
            self.ids.insert(d.id);
            if d.landed {
                continue;
            }
            if let Some(ev) = self.arrivals.remove(&d.id)
                && let ArrowPhase::Arrived {
                    at,
                    heading,
                    target,
                    kept,
                    hook,
                } = ev.phase
            {
                let rotation = along(heading);
                if let Ok(mut place) = self.transforms.p0().get_mut(entity) {
                    place.set_if_neq(Transform::from_translation(at).with_rotation(rotation));
                }
                d.landed = true;
                commands.entity(entity).insert(landed(d.row));
                let _ = stick_in_target(
                    commands,
                    StickRequest {
                        entity,
                        at,
                        rotation,
                        target,
                        kept,
                        hook,
                    },
                    &StickScene {
                        to_level,
                        objects: &self.objects,
                        transforms: &self.transforms.p1(),
                        queries: &self.stick,
                    },
                );
                continue;
            }
            let object = self.table.entity(d.id);
            if let Some(at) = object.and_then(|e| self.places.get(e).ok())
                && let Ok(mut place) = self.transforms.p0().get_mut(entity)
            {
                place
                    .reborrow()
                    .map_unchanged(|t| &mut t.translation)
                    .set_if_neq(at.position.glam());
            }
            if let Some(projectile) = object
                .and_then(|e| self.projectiles.get(e).ok())
                .map(|(_, p, _)| p)
                .filter(|p| p.in_flight())
            {
                if let Some(turn) = projectile.flying.rotation()
                    && let Ok(place) = self.transforms.p0().get_mut(entity)
                {
                    place.map_unchanged(|t| &mut t.rotation).set_if_neq(turn.glam());
                }
                if !d.crust_placed {
                    let crust = d.crust;
                    place_crust(commands, entity, crust, &mut d.crust_placed);
                }
            } else {
                d.landed = true;
                commands.entity(entity).insert(landed(d.row));
            }
        }

        let mut same_frame_arrivals: Vec<ArrowSeen> = self
            .arrivals
            .drain()
            .map(|(_, ev)| ev)
            .filter(|ev| {
                ev.shooter == OBJECT_INVALID
                    && !self.ids.contains(&ev.key)
                    && !self.drawn_arrows.iter().any(|d| d.key == ev.key)
            })
            .collect();
        same_frame_arrivals.sort_unstable_by_key(|ev| ev.key);
        for ev in same_frame_arrivals {
            let ArrowPhase::Arrived {
                at,
                heading,
                target,
                kept,
                hook,
            } = ev.phase
            else {
                continue;
            };
            let Some(model) = model(ev.row) else { continue };
            let rotation = along(heading);
            let entity = commands
                .spawn((
                    Name::new(format!("projectile {model}")),
                    Fired {
                        id: ev.key,
                        row: ev.row,
                        crust: ev.crust,
                        crust_placed: false,
                        landed: true,
                    },
                    Transform::from_translation(at).with_rotation(rotation),
                    Visibility::default(),
                    DrawModel {
                        model: model.clone(),
                        at,
                    },
                    crate::render::vfx::ModelEffect(model),
                    landed(ev.row),
                    ChildOf(root),
                ))
                .id();
            self.ids.insert(ev.key);
            let _ = stick_in_target(
                commands,
                StickRequest {
                    entity,
                    at,
                    rotation,
                    target,
                    kept,
                    hook,
                },
                &StickScene {
                    to_level,
                    objects: &self.objects,
                    transforms: &self.transforms.p1(),
                    queries: &self.stick,
                },
            );
        }

        let mut pending: Vec<(u32, &Projectile, &Place)> = self
            .projectiles
            .iter()
            .filter_map(|(&ObjectId(id), projectile, place)| {
                let owner_drawn =
                    self.objects.entity(projectile.owner).is_some() || self.drawn_arrows.iter().any(|d| d.key == id);
                (!self.ids.contains(&id) && drawn_projectile(projectile, place.area, shown, owner_drawn))
                    .then_some((id, projectile, place))
            })
            .collect();
        pending.sort_unstable_by_key(|&(id, _, _)| id);
        for (id, projectile, place) in pending {
            let Some(model) = model(projectile.kind) else { continue };
            let at = place.position.glam();
            let turn = projectile.flying.rotation().map_or(Quat::IDENTITY, ToGlam::glam);
            commands.spawn((
                Name::new(format!("projectile {model}")),
                Fired {
                    id,
                    row: projectile.kind,
                    crust: projectile.crust,
                    crust_placed: false,
                    landed: false,
                },
                Transform::from_translation(at).with_rotation(turn),
                Visibility::default(),
                DrawModel {
                    model: model.clone(),
                    at,
                },
                crate::render::vfx::ModelEffect(model),
                ChildOf(root),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::creature::model_parts::CrustHook;
    use crate::scripting::objects::spawn_drawing;
    use paragon_core::game::effects::projectiles::Phase;
    use paragon_core::world::state::object::ObjectType;

    const ROW: i32 = 1;

    fn frame_system(mut commands: Commands, mut frame: FiredFrame) {
        frame.draw(
            &mut commands,
            None,
            |row| (row == ROW).then(|| "prj_script".to_owned()),
            |_| crate::render::vfx::Landed {
                timeout: 2.0,
                alpha_fade: false,
                t: 0.0,
                ceasing: None,
            },
        );
    }

    /// An ownerless script projectile drawn by [`FiredFrame`] sticks into its target's crust hook on arrival
    /// (`CProjectile::Arrive` 0x007E90B0 -> `CProjectile::StickInTarget` 0x007E79D0), while a drawn placeable's
    /// projectile is left to `draw_arrows` instead of spawning a duplicate `Fired` entity.
    #[test]
    fn fired_script_projectile_sticks_in_target_and_skips_drawn_placeable_owner() {
        let mut app = App::new();
        app.add_message::<ArrowSeen>().add_systems(Update, frame_system);
        let ecs = app.world_mut();
        let world = paragon_core::world::World::install(ecs);
        let area = world.add(ObjectType::Area, "", "", world.module(), default());
        let ballista = world.add(ObjectType::Placeable, "ballista", "", area, default());
        let target = world.add(ObjectType::Creature, "target", "", area, default());
        let script_shot = world.add(ObjectType::Projectile, "", "", OBJECT_INVALID, default());
        world.insert_part(
            script_shot,
            Projectile {
                owner: OBJECT_INVALID,
                kind: ROW,
                phase: Phase::Flying,
                ..default()
            },
        );
        let placeable_shot = world.add(ObjectType::Projectile, "", "", OBJECT_INVALID, default());
        world.insert_part(
            placeable_shot,
            Projectile {
                owner: ballista,
                kind: ROW,
                phase: Phase::Flying,
                ..default()
            },
        );

        let root = ecs
            .spawn((LevelRoot, Transform::IDENTITY, GlobalTransform::IDENTITY))
            .id();
        let _ballista_draw = spawn_drawing(
            ecs,
            ballista,
            (Transform::IDENTITY, GlobalTransform::IDENTITY, ChildOf(root)),
        );
        let target_draw = spawn_drawing(
            ecs,
            target,
            (Transform::IDENTITY, GlobalTransform::IDENTITY, ChildOf(root)),
        );
        let target_hook = ecs
            .spawn((
                CrustHook(3),
                Transform::IDENTITY,
                GlobalTransform::IDENTITY,
                ChildOf(target_draw),
            ))
            .id();

        app.update();
        let (entity, fired) = app.world_mut().query::<(Entity, &Fired)>().single(app.world()).unwrap();
        assert_eq!(fired.id, script_shot, "drawn placeable shot must not spawn Fired");

        // Arrival sticks the Fired projectile into the target's CrustHook(3).
        paragon_core::world::World::from_ecs_mut(app.world_mut())
            .projectile_mut(script_shot)
            .unwrap()
            .phase = Phase::Removed;
        app.world_mut().write_message(ArrowSeen {
            shooter: OBJECT_INVALID,
            key: script_shot,
            row: ROW,
            crust: 0,
            phase: ArrowPhase::Arrived {
                at: Vec3::new(1.0, 2.0, 0.5),
                heading: Vec3::Y,
                target: Some(target),
                kept: false,
                hook: 3,
            },
        });
        app.update();
        assert!(app.world().get::<Fired>(entity).unwrap().landed);
        assert!(app.world().get::<crate::render::vfx::Landed>(entity).is_some());
        assert_eq!(app.world().get::<ChildOf>(entity).unwrap().parent(), target_hook);
    }
}
