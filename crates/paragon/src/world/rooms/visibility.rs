//! Resolves the party's rooms, updates visibility, and hides drawings in unseen rooms.

use super::{DoorParts, RoomParty, RoomVisibility};
use crate::movement::ground::Ground;
use crate::scripting::Draws;
use crate::scripting::install_data::InstallData;
use crate::world::level::{Install, LevelName, ShownArea};
use bevy::ecs::system::Command;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::game::party::PartyData;
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::gui::GameMode;
use paragon_core::world::objects::door::door_blocks_sight;
use paragon_core::world::objects::placeable::Placeable;
use paragon_core::world::resources::AreaObjects;
use paragon_core::world::rooms::{Door, FADE_SECONDS, collect_doors, update_room_visibility};
use paragon_core::world::state::object::{Object, ObjectType};
use paragon_core::world::state::object_table::Objects;
use std::collections::HashSet;

/// Takes the level's room graph when the ground changes and resolves the party's rooms using Ground's cached rays.
pub(super) fn prepare_rooms(
    mut commands: Commands,
    mut access: ParamSet<(&World, (ResMut<RoomVisibility>, ResMut<RoomParty>))>,
    ground: Option<Res<Ground>>,
    area: Option<Res<ShownArea>>,
    install: Option<Res<Install>>,
    name: Option<Res<LevelName>>,
    party: Option<Res<PartyData>>,
    object_table: Option<Res<Objects>>,
    time: Option<Res<Time<crate::frame::Frame>>>,
    mut rooms: Local<Vec<i32>>,
) {
    let (area, ground, party) = {
        let (mut vis, input) = access.p1();
        let prepared = (|| {
            object_table.as_ref()?;
            time.as_ref()?;
            let (Some(area), Some(ground), Some(_)) = (
                area.as_ref().and_then(|s| s.0),
                ground.as_ref().filter(|g| g.walk().is_some()),
                install,
            ) else {
                if vis.engaged || !vis.hidden.is_empty() {
                    *vis = RoomVisibility::default();
                }
                return None;
            };
            if ground.is_changed() {
                let name = name.map_or_default(|l| l.0.to_ascii_lowercase());
                let (sees, connects) = ground.room_lists();
                let lists = |m: &HashMap<i32, Vec<i32>>| m.iter().map(|(k, v)| (*k, v.clone())).collect();
                *vis = RoomVisibility(paragon_core::world::rooms::RoomVisibility::for_level(
                    name,
                    lists(sees),
                    lists(connects),
                ));
                // This core entry point marks the area's private dirty flag before the visibility pass.
                commands.queue(MarkRoomsChanged(area));
            }
            let party = party.as_ref().filter(|p| !p.membership.active().is_empty());
            if let Some(party) = party.filter(|_| !ground.chunked() && !vis.sees.is_empty()) {
                return Some((area, ground, party));
            }
            if vis.engaged || !vis.hidden.is_empty() {
                vis.disengage();
            }
            None
        })();
        let Some(prepared) = prepared else {
            input.map_unchanged(|input| &mut input.area).set_if_neq(None);
            return;
        };
        prepared
    };
    let rules = paragon_core::world::World::from_ecs(access.p0());
    rooms.clear();
    // Keep each member's room once, in party order, as in core's gather_member_rooms.
    for room in party
        .membership
        .active()
        .iter()
        .filter_map(|&id| ground.room_of(rules, id))
    {
        if !rooms.contains(&room) {
            rooms.push(room);
        }
    }
    let (_, mut input) = access.p1();
    if input.area != Some(area) {
        input.area = Some(area);
    }
    if input.rooms != *rooms {
        std::mem::swap(&mut input.rooms, &mut *rooms);
    }
}

struct MarkRoomsChanged(u32);

impl Command for MarkRoomsChanged {
    type Out = ();

    fn apply(self, world: &mut World) {
        paragon_core::world::World::from_ecs_mut(world).mark_rooms_changed(self.0);
    }
}

/// Works out the area's visibility and steps its fades on the frame clock, including while the world is paused.
pub(crate) fn update_rooms(
    party: Res<RoomParty>,
    mut vis: ResMut<RoomVisibility>,
    areas: Option<ResMut<AreaObjects>>,
    table: Option<Res<Objects>>,
    install: Option<Res<Install>>,
    mode: Option<Res<GameModeController>>,
    cutscenes: Option<Res<crate::conversation::cutscene::Cutscenes>>,
    time: Option<Res<Time<crate::frame::Frame>>>,
    parts: Query<DoorParts>,
    mut doors: Local<Vec<Door>>,
) {
    let (Some(area), Some(mut areas), Some(table), Some(install), Some(mode), Some(time)) =
        (party.area, areas, table, install, mode, time)
    else {
        return;
    };
    let party = &party.rooms;
    if table
        .entity(area)
        .and_then(|entity| parts.get(entity).ok())
        .is_some_and(|p| p.object.kind == ObjectType::Area)
    {
        let cut = cutscenes.is_some_and(|c| c.playing.is_some());
        if !cut {
            let data = InstallData::new(&install.0, None);
            collect_doors(areas.rooms(area), &mut doors, |id| {
                let parts = parts.get(table.entity(id)?).ok()?;
                Some(door_blocks_sight(
                    parts.placeable,
                    parts.activity,
                    parts.model,
                    Some(&data),
                ))
            });
        }
        let loading = mode.mode() == GameMode::Loading;
        let suspension_changed = cut != vis.suspended;
        // Core may update the party's area record without a recompute if the graph was cleared after preparation.
        let area_changed = areas.rooms(area).is_none() || (cut && suspension_changed) || vis.sees.is_empty();
        let view = update_room_visibility(
            areas.bypass_change_detection().rooms_mut(area),
            &mut vis.bypass_change_detection().0,
            party,
            &doors,
            cut,
            loading,
        );
        if area_changed || view.is_some() {
            areas.set_changed();
        }
        if suspension_changed || view.is_some() {
            vis.set_changed();
        }
        if let Some(view) = view {
            debug!("rooms: party in {party:?}, in view {view:?}");
        }
    }
    if !vis.suspended && (vis.first || !vis.engaged || vis.dark.values().any(|fade| fade.elapsed < FADE_SECONDS)) {
        vis.advance_fades(time.delta_secs());
    }
}

/// Hides other drawings in never-seen rooms. Creatures and placeables use their own shown-in-room flags.
pub(super) fn hide_unseen_objects(
    mut access: ParamSet<(&World, ResMut<RoomVisibility>)>,
    party: Res<RoomParty>,
    ground: Option<Res<Ground>>,
    drawings: Query<&Draws>,
    objects: Query<(&Object, Option<&Placeable>)>,
    mut hidden: Local<HashSet<u32>>,
) {
    let (Some(_), Some(ground)) = (party.area, ground) else {
        return;
    };
    let world = access.p0();
    let vis = world.resource::<RoomVisibility>();
    if vis.suspended {
        return;
    }
    let rules = paragon_core::world::World::from_ecs(world);
    hidden.clear();
    hidden.extend(drawings.iter().filter_map(|drawn| {
        let (object, placeable) = objects.get(drawn.0).ok()?;
        if matches!(object.kind, ObjectType::Creature | ObjectType::Placeable) {
            return None;
        }
        let rooms = placeable
            .map(|p| (p.rooms.room_1, p.rooms.room_2))
            .filter(|&(a, b)| a >= 0 && b >= 0 && a != b);
        vis.unseen(rooms, || ground.room_of(rules, object.id))
            .then_some(object.id)
    }));
    if *hidden != vis.hidden {
        std::mem::swap(&mut *hidden, &mut access.p1().hidden);
    }
}
