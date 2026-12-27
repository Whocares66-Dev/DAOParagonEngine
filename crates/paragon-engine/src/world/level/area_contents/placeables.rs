//! Build an area’s placeables and restore saved state.

use super::drawing::{AreaDrawn, Finish};
use super::objects::{ContentsEnv, add_placed_waiting};
use crate::save::savegame::{SavedObject, saved_objects};
use crate::scripting::install_data::{InstallData, with_install_data};
use crate::vector::ToCore;
use crate::world::area::{Area, Placed};
use bevy::prelude::*;
use paragon_assets::Index;
use paragon_core::world::objects::placeables::{finish_load, on_model_ready};
use paragon_core::world::state::activity::Activity;
use paragon_core::world::state::object::ObjectType;

/// The model name a placed placeable loads (`CCPlaceable::FinishLoad` 0x007528D0): none for an intact body bag
/// (`IsBodyBag`), `GetBodyBagModelName` (0x0074CB80, falling back to `PLC_BonePile_01_0`) for a decayed corpse bag
/// with a valid `LootableObject`, else its template's `placeable_types.ModelName`.
fn placeable_model_for(install: &Index, placed: &Placed) -> Option<String> {
    if let Some(SavedObject::Placeable(saved)) = &placed.saved {
        if saved.body_bag == Some(true) {
            return None;
        }
        let valid_lootable = saved
            .lootable_object
            .is_some_and(|id| id != 0 && id != paragon_core::scripting::value::OBJECT_INVALID);
        if valid_lootable {
            let appearance = i32::from(saved.lootable_appearance.unwrap_or(0));
            let data = InstallData::new(install, None);
            return Some(paragon_core::world::doors::body_bag_model_name(&data, appearance));
        }
    }
    crate::world::area::placeable_model(install, &placed.template)
}

/// Each placeable's model ([`placeable_model_for`]), none for one that has none.
pub(super) fn placeable_models(install: &Index, area: &Area) -> Vec<Option<String>> {
    area.placeables
        .iter()
        .map(|placed| placeable_model_for(install, placed))
        .collect()
}

/// The area's placeables: inactive too, hidden (`show_active`), as creatures are: a script wakes them with
/// `SetObjectActive` (the Fade's exit, `bhm600ip_exit_fade`, by `bhm600pt_harrowing`'s
/// `DEMON_FIGHTS_MOUSE_ENDING`).
pub(super) fn make_placeables(
    world: &mut paragon_core::world::World,
    env: &ContentsEnv<'_>,
    placeables: &[Placed],
    _models: &[Option<String>],
    saved_file: Option<&paragon_data::fields::SavedFile>,
    drawn: Option<&AreaDrawn>,
    finish: &mut Vec<Finish>,
) -> usize {
    let install = env.install;
    let mut count = 0;
    for (index, placed) in placeables.iter().enumerate() {
        // Drawn where the area is shown ([`draw_area`]); an area of the list not shown holds its objects alone, which
        // `draw_made` draws when it is.
        let entity = drawn.and_then(|d| d.placeables[index]);
        // As an object of the script world: its template's script and variables, its own ints
        // over them, usable with E.
        let object = add_placed_waiting(world, env.area_object, ObjectType::Placeable, placed);
        if let Some(o) = world.place_mut(object) {
            // Its facing from the area's orientation, as a waypoint's above, before anything reads it (#284). Its
            // shapes go into the physics scene turned by it once, the first frame `ground::placeable_shapes` sees the
            // object (the engine's AddToScene 0x0074F7A0, DAOLib dev/PLACEABLES.md); `places_to_world`, which then gave
            // a placeable its facing from its drawn turn (no longer: the drawing follows the place), ran in that frame
            // in no set order. So Haven's bricked doorway (facing -90, a wall-wide box) could be put in with facing 0,
            // its box laid along the alcove, where it held the hero's walk to the use spot. The walk grid's patch was
            // right: `doors::placeable_patches` stamps again when the facing changes (#80).
            // INFERRED: the engine's load sets the orientation before AddToScene (CCPlaceable's load order not read).
            o.load_rotation(placed.turn.core());
        }
        let utp = format!("{}.utp", placed.template);
        let template = {
            let _phase = paragon_assets::profile::phase("template_script utp");
            paragon_data::templates::template_script(install, &utp)
        };
        // Its Appearance, for its state controller (paragon-core's objects.rs).
        let appearance = template.as_ref().map(|t| t.appearance.unwrap_or(0));
        if let (Some(m), Some(appearance)) = (world.model_state_mut(object), appearance) {
            m.appearance = appearance;
        }
        if let Some(t) = template {
            if let Some(o) = world.get_mut(object) {
                // sf-creatures: its conversation (the template's Conversation, the object's +0x3D8, in lower case:
                // `CCObject::ReadFields` 0x0069AAD0, `CopyLowered` at 0x0069B21F), which BeginConversation with none
                // named plays and HasConversation asks, which placeable_core asks before BeginConversation (the
                // basement's talking statue).
                paragon_core::world::area::load_template_dialog(o, &t.dialog);
            }
            if let Some(s) = world.script_state_mut(object) {
                s.script = t.script;
                s.locals = t.locals;
            }
        }
        // Its fields as the engine's load reads them (`CCPlaceable::LoadFromAreaInstance` 0x0074EFE0): the template's
        // (slot +0x1C0 at 0x0074F0BE) by its class's reader (`CCPlaceable::ReadFields` 0x00750370, core's
        // `placeable::saved::read_fields`), with the template's items at its end (0x007503A0 calling 0x00761EC0: a
        // restored one's inventory is the save's), then for a fresh instance the .are instance's struct by the same
        // reader (slot +0x5C, flag 2, 0x0074F0FA), each field with the current value as the default: a field the
        // instance has replaces the template's and one it lacks leaves it (#275). The Circle tower's second floor's
        // barriers are team 134 in the .are and -1 in cir210ip_barrier.utp; the area script drops them on the blood
        // mages' TEAM_DESTROYED with UT_TeamAppears(134, FALSE, OBJECT_TYPE_PLACEABLE), which finds them by GetTeam
        // (#268). Useable is the engine's interactive flag (+0x42C), which a script reads with GetObjectInteractive
        // (the Fade's portal, fire and weapon racks are 0 in the .are; Eluvian's GetObjectInteractive agrees): the
        // portal's spawn script picks its effect on it (cir000ip_raw_fade_jump: 4045 active, 4046 inactive).
        with_install_data(world, install, |f| {
            f.game.tables.with_template_fields(&utp, &mut |s| {
                paragon_core::world::objects::placeable::saved::read_fields(&mut f.game, object, s);
            });
            if placed.saved.is_none() {
                paragon_core::game::items::give_placeable_items(&mut f.game, object, &placed.template);
                let instance = paragon_data::fields::InstanceFields(&placed.fields);
                paragon_core::world::objects::placeable::saved::read_fields(&mut f.game, object, &instance); // CALL 0x0074F0FA
            }
        });
        // Applied after `.utp` `read_fields` so `.are` `InitialState` and `RoomID1`/`RoomID2` win over template
        // values (matching `CCPlaceable::LoadFromAreaInstance` 0x0074EFE0); for saved placeables `rooms` comes from
        // the `.are` X/Y match (`saved_placeable_rooms`) because saves omit RoomIDs, while `apply_saved` restores
        // state and interaction radius below.
        if let Some(h) = world.placeable_mut(object) {
            if placed.saved.is_none() {
                h.load(placed.state.max(0));
            }
            h.rooms.room_1 = placed.rooms.0;
            h.rooms.room_2 = placed.rooms.1;
        }
        // The rest of CCObject's part of the reader (0x0069AAD0, called by the placeable's ReadFields at 0x007503C9)
        // over the template's values just set: EventScript, IsDestroyable, Plot, Immortal, EnabledEvents, the
        // listeners, the reaction block, GroupId, AILevel and Conversation, each only where the instance has it.
        if placed.saved.is_none() {
            world.read_instance_reactions(object, &placed.instance_reactions()); // call 0x007503C9
        }
        // One a save restored: `CCPlaceable::LoadFromAreaInstance` (0x0074EFE0) with the save's struct loads the
        // template (slot +0x1C0 at 0x0074F193), then the saved state over it (`LoadFromStruct` 0x0074FE30, slot +0x88
        // at 0x0074F1A3), and only then `FinishLoad` (slot +0x1C4 at 0x0074F1D2): its action labels are those of the
        // state as saved (a chest opened, a lock picked), not the template's.
        with_install_data(world, install, |f| {
            if let Some(saved) = &placed.saved {
                saved_objects::apply_saved(f, object, saved, saved_file); // CALL 0x0074F1A3
            }
            finish_load(&mut f.game, object); // CALL 0x0074F1D2
        });
        let has_model = world.placeable(object).is_some_and(|p| !p.no_model);
        // One restored gets no SPAWN; the rest get theirs, once, when the area's waiting list is entered (lib-agent-2:
        // placed objects are added from the area's waiting list before the party is placed,
        // `World::enter_waiting_objects`), after its load (0x0074EFE0) is done: an instance whose EnabledEvents
        // switches SPAWN off gets none.
        if placed.saved.is_some() {
            world.mark_spawned(object);
        }
        if has_model {
            // Its model made: `CSAreaList::LoadAreas` (0x006FABB0) -> `CCPlaceable::OnModelReady` (0x00751FB0) runs
            // once at list-load for every modelled placeable, including unshown areas in the list, so use points,
            // blend tree, initial state, collision mask, and door blocking are ready before scripts query them.
            with_install_data(world, install, |f| on_model_ready(&mut f.game, object, false));
        }
        count += 1;
        let Some(entity) = entity else {
            continue;
        };
        finish.push(Finish::Placeable {
            entity,
            object,
            hidden: !world.activity(object).is_some_and(Activity::is_active),
            usable: has_model,
        });
    }
    count
}
