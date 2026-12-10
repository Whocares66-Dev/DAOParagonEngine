//! Models for projectiles fired by scripts and placeables.

use super::{model_of, place_crust};
use crate::vector::ToGlam;
use crate::world::level::{Install, LevelRoot, ShownArea, drawing::DrawModel};
use bevy::platform::collections::HashSet;
use bevy::prelude::*;
use paragon_core::game::effects::projectiles::Projectile;
use paragon_core::world::state::object::place::Place;
use paragon_core::world::state::object::{Object, ObjectType};
use paragon_core::world::state::object_table::Objects;

/// A projectile of the script world drawn: its object, its prj_base row (+0x4A4) and its crust effect (+0x4AC); whether
/// the crust has been placed, and whether it has landed (`Landed` then runs it).
#[derive(Component, Debug)]
pub(super) struct Fired {
    pub(super) id: u32,
    pub(super) row: i32,
    crust: i32,
    crust_placed: bool,
    landed: bool,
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
    objects: Query<'w, 's, &'static Object>,
    places: Query<'w, 's, &'static Place>,
    projectiles: Query<'w, 's, &'static Projectile>,
    table: Res<'w, Objects>,
    drawn: Query<'w, 's, (Entity, &'static mut Fired, &'static mut Transform)>,
    roots: Query<'w, 's, Entity, With<LevelRoot>>,
    ids: Local<'s, HashSet<u32>>,
    object_ids: Local<'s, Option<Vec<u32>>>,
}

/// One frame of the script world's projectiles drawn from what the object table, `model` and `landed` reading
/// prj_base. Each `CProjectile` drawn in the area shown (core's `drawn_projectile`: flying, in no area or the one
/// shown) gets its model, as `LoadModel` (0x007E7390) loads row +0x4A4's ModelName (the string at +0xC of its cache
/// entry) and the launch (0x007E80E0) plays its anim 501 (the ModelEffect), under the level's root at its object's
/// place (+0x4D0, the source, for a script's: `AttachToHoldNode` 0x007E6F70 sets the position there at 0x007E705D, as
/// it has no owner +0x4BC to hold it). Each frame the drawn model follows its object, turned as the flight turns it
/// ([`paragon_core::game::combat::projectile::Flying::rotation`]). Its crust effect (+0x4AC, not 0) is placed on it, a
/// visual effect row owned by the projectile at scale 1 (`VfxManager::Place` from 0x007E7062, `FLD1` at 0x007E706E):
/// asked the frame after the model is made, once its nodes (and crust hooks) are drawn. Its object landed or gone (the
/// impact destroys it, `land_projectiles`), it stays where it was last seen and `Landed` runs it, as for an arrow.
impl FiredFrame<'_, '_> {
    pub(super) fn draw(
        &mut self,
        commands: &mut Commands,
        shown: Option<u32>,
        model: impl Fn(i32) -> Option<String>,
        landed: impl Fn(i32) -> crate::render::vfx::Landed,
    ) {
        // Keep the rules' id order and reuse the snapshot between changes to the object table.
        let object_ids = match &mut *self.object_ids {
            Some(ids) => {
                if self.table.is_changed() {
                    ids.clear();
                    ids.extend(self.table.iter().map(|(id, _)| id));
                }
                ids
            }
            ids => ids.insert(self.table.iter().map(|(id, _)| id).collect()),
        };
        let Ok(root) = self.roots.single() else { return };
        self.ids.clear();
        for (entity, mut d, mut place) in &mut self.drawn {
            self.ids.insert(d.id);
            if d.landed {
                continue;
            }
            let object = self.table.entity(d.id);
            if let Some(at) = object.and_then(|e| self.places.get(e).ok()) {
                place
                    .reborrow()
                    .map_unchanged(|t| &mut t.translation)
                    .set_if_neq(at.position.glam());
            }
            if let Some(projectile) = object
                .and_then(|e| self.projectiles.get(e).ok())
                .filter(|p| p.in_flight())
            {
                if let Some(turn) = projectile.flying.rotation() {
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

        let invalid = paragon_core::scripting::value::OBJECT_INVALID;
        for &id in object_ids.iter() {
            if self.ids.contains(&id) {
                continue;
            }
            let Some(entity) = self.table.entity(id) else {
                continue;
            };
            let (Ok(projectile), Ok(place)) = (self.projectiles.get(entity), self.places.get(entity)) else {
                continue;
            };
            if !self.objects.contains(entity)
                || !projectile.in_flight()
                || (place.area != invalid && place.area != shown.unwrap_or(invalid))
                || self
                    .table
                    .entity(projectile.owner)
                    .and_then(|e| self.objects.get(e).ok())
                    .is_some_and(|owner| owner.kind == ObjectType::Creature)
            {
                continue;
            }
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
