//! An object made from its template (`CreateObject`, and the remote's spawn).

use super::shapes::kind_of;
use crate::animation::character;
use crate::game::Game;
use crate::game::abilities::lists;
use crate::game::combat::perception;
use crate::game::commands::Location;
use crate::game::items::inventory;
use crate::game::party::selection;
use crate::game::performing::PAUSE_ROW;
use crate::scripting::strings::string_left;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::creature::life;
use crate::world::creature::restore_state;
use crate::world::creature::set_sound_set;
use crate::world::objects::scene;
use crate::world::objects::script_commands;
use crate::world::placement;
use crate::world::pool;
use crate::world::pool::PARKING;
use crate::world::state::object::ObjectType;

/// `ScriptCommand::CREATEOBJECT` (0x00669550), the script's `CreateObject` once its arguments are popped, over
/// `CCArea::CreateObject` (0x00687830, [`create_in_area`]); the remote's spawn is the same function with
/// `no_perm_death` 0. The area asked is the controlled creature's, not the location's: where
/// it has a pool of the template (+0x1D0, [`crate::world::pool`]) the creature is one taken from it (`take_pooled`),
/// else a new one is made. The handler then, for a creature that has a pool reference, runs `ResetPooledCreature` again
/// and keeps a non-zero `bNoPermDeath` as its +0xBD8.
pub fn create_object(
    game: &mut Game<'_>,
    kind: i32,
    template: &str,
    l: Location,
    script: &str,
    active: bool,
    no_perm_death: i32,
) -> u32 {
    let name = pool::pool_key(template);
    // The controlled creature's area (`CClientExoApp::GetControlledCreatureArea` 0x005D6B30, ID 10549): `CREATEOBJECT`
    // (0x00669550) with no area makes nothing and answers OBJECT_INVALID (the jump to 0x0066979B with the result still
    // -1); there is no fallback to the location's area.
    let Some(area) = game
        .world
        .object(selection::controlled(game.world.party_state()))
        .and(game.world.place(selection::controlled(game.world.party_state())))
        .map(|c| c.area)
        .filter(|&a| game.world.get(a).is_some())
    else {
        return OBJECT_INVALID;
    };
    // The handler hands the factory not the mask but its exe type, `(int)(log(nType) / log(2)) + 1` (0x006696A3 to
    // 0x006696C4): the mask's highest set bit alone, so a combined mask makes the type of its highest bit (creature and
    // placeable together a placeable), and a mask of 0 or less (a log of -inf or NaN, truncated to the integer
    // indefinite) none.
    let kind = if kind > 0 { 1 << kind.ilog2() } else { 0 };
    // A creature taken from the area's pool keeps a non-zero `bNoPermDeath` (the handler, after the area's call).
    let pooled = game.world.pool(area, &name).is_some();
    let id = create_in_area(game, area, kind, template, l, script, active);
    if pooled
        && no_perm_death != 0
        && let Some(c) = game.world.creature_mut(id)
    {
        c.profile.no_permanent_death = true;
    }
    id
}

/// `CCArea::CreateObject` (0x00687830) on `area`, for an object of type `kind` (an object type's bit) from `template`:
/// where the area has a pool of the template (+0x1D0, [`crate::world::pool`]) the first creature available in it
/// (`take_pooled`, then `ResetPooledCreature`), else a new object from the template (`CreateObjectFromTemplate`
/// 0x006861F0, [`make_object`]), made in `area` whatever area the location names; OBJECT_INVALID where neither is
/// made. The script's CreateObject (0x00669550) calls it on the controlled creature's area, SpawnBodyBag
/// (0x006A91E0, CALL at 0x006A92D3) on the dead creature's.
pub(crate) fn create_in_area(
    game: &mut Game<'_>,
    area: u32,
    kind: i32,
    template: &str,
    l: Location,
    script: &str,
    active: bool,
) -> u32 {
    let name = pool::pool_key(template);
    // The pool map (+0x1D0) is looked up whatever the type asked (0x0068789F tests only the map's answer; the type
    // matters to the factory alone): a placeable asked for by a pooled creature's name takes a pooled creature, or
    // nothing when none is available.
    if game.world.pool(area, &name).is_some() {
        let id = take_pooled(game, area, &name, l, script, active);
        if id != OBJECT_INVALID {
            reset_pooled_creature(game, id);
        }
        return id;
    }
    // The factory is called on `this` with the type, the template and the position (the CALL at 0x0068793B).
    make_object(game, kind, &name, Location { area, ..l }, script, active)
}

/// `CCCreature::LoadTemplate` (0x006A27B0) with its read (`CCCreature::ReadFields` 0x006C06F0): the template `t`, read
/// from `file` (a `.utc`), over the creature `id`, as every creature is made from its template, the hero, a pool
/// member, an area's and a script's alike:
/// - CCObject's part first (`CCObject::ReadFields` 0x0069AAD0 at 0x006C0745: GroupId, TeamId, Plot, Immortal,
///   IsDestroyable, the name, InteractRadius) and its script and variables;
/// - the appearance, sized with the creature's gender (`CAppearance::ReadFromGff3` 0x00748AE0: `SizeFromAprBase`
///   0x00748A40), the head-morph name (`SetMorphName` at 0x00748CB9) and the template's state;
/// - the sound set, its default too (0x006C0972 to 0x006C09DE), and the conversation (0x006C0B87);
/// - the stats' template (`CCCreatureStats::LoadFromTemplate` 0x0071F520): the perception range and the ability lists
///   (`LoadTemplateAbilityLists` 0x0071F1F0), given `how` (quietly where a save's record is read after);
/// - the GroupId's `SetGroupId` (0x006C0833), which caches the creature's IsHostile (`OnGroupChanged` 0x006B8250).
///
/// The template's file not loading is the caller's to answer (0x006A2564: `LoadTemplate` answers 0 and reads nothing).
pub fn load_creature_template(
    game: &mut Game<'_>,
    id: u32,
    file: &str,
    t: crate::world::game::ObjectTemplate,
    how: crate::game::abilities::giving::Acquisition,
) {
    let d = game.tables;
    d.with_template_fields(file, &mut |s| {
        crate::world::state::object::saved::read_fields(game.world, id, s);
    });
    if let Some(st) = game.world.script_state_mut(id) {
        st.script = t.script;
        st.locals = t.locals;
    }
    if let Some(m) = game.world.model_state_mut(id) {
        m.appearance = t.appearance;
    }
    // ReadFields creates the base from the template before a saved form can replace the row (0x006C0738).
    crate::world::creature::appearance::create_anim_base(game.world, id, t.appearance);
    for (key, v) in t.state {
        let v = if key == "creature.identity.gender" {
            crate::world::creature::appearance::set_gender(v)
        } else {
            v
        };
        game.world
            .set_object_field(id, key, crate::world::state::record::Value::Int(v));
    }
    crate::world::creature::appearance::size_from_apr_base(game.world, d, id);
    if let Some(c) = game.world.creature_mut(id) {
        c.morph_name = character::set_morph_name(&t.head_morph).to_owned();
        if let Some(range) = t.perception_range {
            c.perception.set_range(range);
        }
    }
    set_sound_set::load_sound_set(game.world, id, &t.sound_set);
    if let Some(o) = game.world.get_mut(id) {
        crate::world::area::load_template_dialog(o, &t.dialog);
    }
    lists::give_template_abilities(game, id, &t.abilities, how);
    perception::cache_hostility(game.world, id);
}

/// `CCArea::CreateObjectFromTemplate` (0x006861F0): a creature (type 6) or a placeable (10) made from its template,
/// nothing for another type or a template that does not load; its `RestoreState` (slot 0x158); then its class's
/// SetLocation, slot +0xF8, with the area, the location's x and y on the ground (`GroundHeight` 0x00685430) and mode 0
/// ([`class_set_location`](crate::game::commands::script_commands::class_set_location)): its SPAWN, its entry into the
/// area's lists, team and scene, its effects applied, and for a creature its own tail, the physics controller with
/// its forced snap outside the loading mode among it. Until then the object is in no area, as the exe's is.
///
/// The script handler's steps after it (`CREATEOBJECT` 0x00669550: `SetOrientation`, `SetActive(active)`, the event
/// script) are made here too, the orientation, the activity and the script before the placement: a creature asked
/// for inactive has no controller when it is placed, so is not snapped then, where the exe's, made active, is snapped
/// and then deactivated; its activation snaps it either way.
fn make_object(game: &mut Game<'_>, kind: i32, template: &str, l: Location, script: &str, active: bool) -> u32 {
    let name = crate::world::area::template_name(template);
    match kind_of(kind) {
        Some(k) if game.world.get(l.area).is_some() => {
            // The factory (0x006861F0) makes only a creature (type 6) and a placeable (10), and nothing when the
            // template does not load (its loaders 0x006A2900 and 0x0074BB30 answering 0): the script then gets
            // OBJECT_INVALID (objects.md, CreateObject).
            // CREATEOBJECT (0x00669550) hands the resource through unchanged, just as CreatePoolCreatures
            // does. LoadTemplate (0x006A27B0) keeps its ToCString (+0x1CC), including any .utc suffix.
            let (resref, file) = match k {
                ObjectType::Creature => (template, format!("{name}.utc")),
                ObjectType::Placeable => (name, format!("{name}.utp")),
                _ => return OBJECT_INVALID,
            };
            let Some(t) = game.tables.object_template(&file) else {
                return OBJECT_INVALID;
            };
            let tag = if t.tag.is_empty() { name } else { t.tag.as_str() };
            // The factory (0x006861F0) takes only the location's x and y: its z is the
            // ground's (GroundHeight, 0x00685430).
            let mut position = l.position;
            if let Some(z) = game.tables.ground_height(game.world, position) {
                position.z = z;
            }
            let id = game.world.add(k, tag, resref, OBJECT_INVALID, position);
            // The location's orientation vector as it is (`CCObject::SetOrientation` at 0x00669734), (0, 0, 0) for a
            // default location's.
            if let Some(at) = game.world.place_mut(id) {
                at.orientation = l.vector();
            }
            game.world.set_loaded_active(id, active);
            // A made object is out of the scene until something shows it: `CCObject`'s constructor (0x00699670) zeroes
            // the shown byte (+0x18C), the visibility target (+0x18D) and the fade's alpha (+0x190). `SetActive`
            // (0x00698CD0) then asks the band pass for its `SetVisible(1)` (0x0069A950), which fades it in over half a
            // second in explore and combat and shows it at once in any other mode (`party::set_visible`).
            let made_active = active && matches!(k, ObjectType::Creature | ObjectType::Placeable);
            if made_active {
                game.world.make_unshown(id);
            }
            if k == ObjectType::Creature {
                load_creature_template(game, id, &file, t, crate::game::abilities::giving::Acquisition::Live);
            } else {
                // A placeable's template read (`CCPlaceable::ReadFields` 0x00750370, from the template's load
                // 0x0074BB30: its records' fields by name and its setters, in the function's order, its BaseType by
                // the appearance set here among them) over what the template file gives of its script, variables,
                // appearance, state and conversation.
                let st = game.world.script_state_mut(id).expect("just added");
                st.script = t.script;
                st.locals = t.locals;
                game.world.model_state_mut(id).expect("just added").appearance = t.appearance;
                for (key, v) in t.state {
                    game.world
                        .set_object_field(id, key, crate::world::state::record::Value::Int(v));
                }
                let o = game.world.get_mut(id).expect("just added");
                crate::world::area::load_template_dialog(o, &t.dialog);
                let d = game.tables;
                d.with_template_fields(&file, &mut |s| {
                    crate::world::objects::placeable::saved::read_fields(game, id, s);
                });
            }
            // The handler's own event script over the template's (`CREATEOBJECT` 0x00669550 -> `SetEventScript`
            // 0x00651A90, which also sets `eventScriptSet` so the override persists across save/load).
            if !script.is_empty()
                && let Some(st) = game.world.script_state_mut(id)
            {
                st.set_event_script(script);
            }
            // Template items (`LoadItemsFromTemplate` 0x00761EC0): creatures from `.utc` (`Equip_ItemList` + `ItemList`),
            // placeables from `.utp` (`ItemList`, matching `CCPlaceable::ReadFields` 0x00750370 / 0x007503A0).
            // A placeable's template load ends in `FinishLoad` (`InitFromTemplate` 0x0074BB30), before it has an area.
            match k {
                ObjectType::Creature => inventory::load_items_from_template(game, id, name, true),
                ObjectType::Placeable => {
                    crate::game::items::give_placeable_items(game, id, name);
                    crate::world::objects::placeables::finish_load(game, id);
                }
                _ => {}
            }
            // The loaded object's slot 0x158, `RestoreState`, runs before SetLocation (0x00686320): a creature's is
            // 0x006A8AC0 (the AI level, the hero and follower handling, the hostility cache); a placeable's is
            // 0x007500D0, `SetTrapDetected(+0x5EC, 1)`, the flag set to itself and its stamp asked of an area the
            // object does not have yet (+0x254 is the constructor's none until SetLocation, so `StampPlaceablePatch`
            // 0x00A46E60 finds no grid): nothing to do here ([`crate::world::World::for_script_set_trap_detected`]
            // finds no grid either).
            if k == ObjectType::Creature {
                restore_state::restore_state(game.world, game.tables, id);
                // Finish the template load just as for area creatures. In particular, OnModelLoaded
                // builds the melee rings even for parked pool members, which get no SPAWN on loan.
                crate::world::creature::model_loaded::on_created(game, id);
            }
            // The class's SetLocation (CALL of slot 0xF8 in 0x006861F0).
            crate::game::commands::script_commands::class_set_location(
                game,
                id,
                l.area,
                position,
                crate::game::commands::script_commands::SET_LOCATION_MODE_MOVE,
            );
            if made_active {
                scene::active_changed(game, id, true);
            }
            id
        }
        _ => OBJECT_INVALID,
    }
}

/// The pooled branch of `CCArea::CreateObject` (0x00687830, GOG): the first creature of the pool that is available
/// (`CreaturePoolRef::GetAvailable` 0x0069E310) is made unavailable (0x0069E300), `ResetPooledCreature` (0x006AB900,
/// `reset_pooled_creature`) and `CCObject::SetPosition(location, 0)` (0x00695540,
/// [`crate::world::placement::set_position`]: the place stored, then `CCCreature::OnPositionChanged` 0x006B5EF0, which
/// snaps to the ground through a physics controller, +0x770. A parked member that is inactive has none,
/// `SetActive(false)` destroyed it, and is put as given, its z the location's; one a script's team call made active
/// where it is parked, still available, has one and is snapped: the ground's height, and the nearest safe place where
/// its capsule overlaps). Then the handler's orientation and `SetActive(bSpawnActive)` (0x006B5D90), whose activation
/// of an inactive member makes the controller (`CreatePhysicsController` 0x006B1ED0, with the forced snap outside the
/// loading mode: [`crate::world::placement::snap_placement_forced`] as `make_object` has it), and the override script
/// (0x00669550). A pooled creature sends no SPAWN (DAOLib
/// dev/LOAD_EVENTS.md). A pool with none available gives null (`CCArea::CreateObject` 0x00687830: EBP, the result, is
/// set only to the object made or the pooled creature taken and moved to EAX at the exit, 0x0068787E, 0x0068792A,
/// 0x00687953), which the script command's result is as OBJECT_INVALID.
fn take_pooled(game: &mut Game<'_>, area: u32, name: &str, l: Location, script: &str, active: bool) -> u32 {
    let Some(id) = game.world.first_available_pooled(area, name) else {
        return OBJECT_INVALID;
    };
    game.note(format!(
        "create_object: pooled {name} -> {id:x} given location ({:.2}, {:.2}, {:.2}) area {:x} (from {:?})",
        l.position.x,
        l.position.y,
        l.position.z,
        l.area,
        game.world.place(id).map(|o| o.position)
    ));
    game.world.set_pool_available(id, false);
    reset_pooled_creature(game, id);
    // `CCObject::SetPosition(location, 0)` (0x00695540, CALL in 0x00687830).
    placement::set_position(game.world, game.tables, id, l.position, false);
    // The handler's `SetOrientation` (0x00694CE0 at 0x00669734): the location's orientation vector as it is.
    if let Some(o) = game.world.place_mut(id) {
        o.orientation = l.vector();
    }
    // An activation makes the controller and its snap ([`crate::world::objects::script_commands::set_active`]).
    script_commands::set_active(game, id, active);
    if !script.is_empty()
        && let Some(o) = game.world.script_state_mut(id)
    {
        o.set_event_script(script);
    }
    game.note(format!(
        "create_object: {id:x} after the snap at {:?}",
        game.world.place(id).map(|o| o.position)
    ));
    game.world.after_set_location(id);
    id
}

/// `CCCreature::ResetPooledCreature` (0x006AB900): for a creature with a pool reference that is not available (it has
/// just been taken), its health (property 7) and its property 8 set to their totals (`SetCurrent(p, total, 1)`,
/// 0x0071B320: the health handler runs, so a corpse is revived by it, `OnHealthChanged` 0x006BC4B0), its team taken out
/// of the area's team of the current one and put in the original's, and its slot 0xB0 `Play(1, 1.0, -1.0, 1)` (the idle
/// row at once, which stands a corpse up: the host's, from its health; the play begins the creature's root motion anew
/// at its place and lets it go of its pair, [`crate::animation::play::played`]). The original team (+0x3C8) is the team the
/// creature had before a script first changed it: `ReadFields` stores the saved TeamId into +0x3C4 and +0x3C8 alike
/// (0x0069B154; DAOLib dev/COMBAT.md), so a loaded creature's original team is its team at the load.
///
/// Not ported: a null stats object (+0x7C4, `JZ` at 0x006AB935) skipping both `SetCurrent` calls. Every pooled
/// creature is made from a creature template by `CreatePoolCreatures` ([`create_pool_creatures`]), and
/// `CCCreature`'s constructor (0x006B9ED0) builds its stats, so neither caller (0x00669550, 0x00687830) passes one
/// without.
pub(crate) fn reset_pooled_creature(game: &mut Game<'_>, id: u32) {
    if game.world.creature(id).is_none_or(|o| o.pool.is_none()) || game.world.get_pool_available(id) {
        return;
    }
    for property in [crate::game::combat::HEALTH, 8] {
        let total =
            life::property(game.world, game.tables, id, property, crate::world::properties::TOTAL).unwrap_or(0.0);
        life::set_property(game, id, property, crate::world::properties::CURRENT, total);
    }
    // 0x006AB9F6: the creature's area (slot 0xA0), when it has one, takes it out of its team (RemoveObjectFromTeam) and
    // the current team becomes the original (0x006AB9FB, unconditional: the team its last template or instance read
    // gave it, the constructor's -1 where none gave one) and puts it back at the end of that team's list
    // (AddObjectToTeam), as `SetTeamId` does. With no area (slot 0xA0 null, `JZ 0x006ABA10` at 0x006AB9EA: `GetArea`
    // 0x00695CD0 answers null too where the area id names an object that is not an area) the team is left as it is: the
    // copy of the original into the current team is made inside the area's branch.
    if game.world.area(id).is_some() {
        let original = game
            .world
            .standing(id)
            .map_or(crate::world::area_objects::NO_TEAM, |o| o.allegiance.original_team);
        game.world.change_team(id, original);
    }
    // 0x006ABA30: slot 0xB0, `Play(1, 1.0, -1.0, 1)`, after the reset whatever it did: the idle row at once
    // (`CCCreature::Play` 0x006AA7E0, [`crate::animation::play::played`]), the host showing it; the creature's root
    // motion begun anew at the place it has as each reset runs (the pool's first, before `CCArea::CreateObject` moves
    // it, 0x00687830; the handler's second, where it was put, 0x00669550) and its pair let go. A clip the record held
    // is let go with it. A pooled creature the script's team call made active at the parking spot can hold one: a
    // creature out of the scene has no movement update (`ClientAIMaster::Update` 0x0064A2D0 walks its list alone), so
    // a clip begun there (a knockback's) is never stepped to its end; left held, it would carry the creature taken
    // back to where that clip began once it is shown.
    crate::animation::play::played(game.world, game.tables, id, PAUSE_ROW, 1.0, -1.0, true);
}

/// `CCArea::CreatePoolCreatures` (0x00687570, from the area load's step 5, 0x006C9186): for each pool of the area, each
/// slot still empty gets a creature made from the template (`CreateObjectFromTemplate` type 6) at [`PARKING`], its id
/// put in the slot, a pool reference ensured (0x0069FCC0), tagged `pool_<template><index>` and `SetActive(false)` (slot
/// 0x140), which makes it available ([`crate::world::objects::script_commands::set_active`]). A template that does not
/// load leaves its slot empty. The template, the reference's name and the tag's stem are the pool's key (the map node's
/// string, copied at 0x0068762A): the resource's text as `CreatePool` made it (`ResRef::ToString`, lower case), not as
/// the script wrote it.
///
/// Not ported:
/// - A map entry whose vector is null (`JZ` at 0x00687612) skipped: `CreatePool` (0x00687410) and `AddPooledObject`
///   (0x00687360) store a vector with every key, null only when `operator new` fails; a pool's slots here are a `Vec`.
/// - The made object's slot 0x10 answering null (`JZ` at 0x006876D5): the factory is asked for type 6 (0x006876B9), so
///   what it makes is a creature.
/// - `ECDynArray::s_default` (0x00C313C0) for an index past the vector's end (0x0068769A, 0x00687701): the index stays
///   below `size()` (0x006877A2), and making a creature adds none to the vector (it has no pool reference when
///   `SetLocation` asks, 0x006B6DF7).
/// - The checked iterator's `_invalid_parameter_noinfo` (0x006875FE, 0x00687608, 0x0068761D, 0x006877DB, 0x006877FB):
///   it fires only on a list the map did not build.
pub fn create_pool_creatures(game: &mut Game<'_>, area: u32) {
    for (name, slots) in game.world.empty_pool_slots(area) {
        for index in slots {
            let at = Location {
                area,
                position: PARKING,
                facing: 180.0,
                orientation: None,
            };
            let id = make_object(game, 32, &name, at, "", false);
            if id == OBJECT_INVALID {
                continue;
            }
            game.world.fill_pool_slot(area, &name, index, id);
            game.world.ensure_pool_ref(id, &name);
            // `ECString::Left(name, length - 4)` (0x004C30F0): the exe cuts the extension's four UTF-16 units whatever
            // the name is, and keeps a shorter name whole.
            let stem = string_left(&name, name.encode_utf16().count() as i32 - 4);
            game.world.retag(id, &format!("pool_{stem}{index}"));
            crate::world::objects::script_commands::set_active(game, id, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::GameMode;
    use crate::math::Vec3;
    use crate::world::World;
    use crate::world::game::{Data, ObjectTemplate};
    use crate::world::objects::door::{DOOR_BASE_TYPE, is_door};

    const DOOR_APPEARANCE: i32 = 42;

    struct CreateData;

    impl Data for CreateData {
        fn object_template(&self, resref: &str) -> Option<ObjectTemplate> {
            match resref {
                "wolf.utc" => Some(ObjectTemplate {
                    tag: "wolf".into(),
                    script: "template_script".into(),
                    ..Default::default()
                }),
                "door_tpl.utp" => Some(ObjectTemplate {
                    tag: "door_tpl".into(),
                    script: "plc_default".into(),
                    appearance: DOOR_APPEARANCE,
                    ..Default::default()
                }),
                _ => None,
            }
        }

        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            (table == crate::tables::placeable_types::ID && column == "BaseType" && row == DOOR_APPEARANCE)
                .then_some(DOOR_BASE_TYPE)
        }

        /// The door's template as its class's reader walks it: a file with none of the fields that reader takes.
        fn with_template_fields(
            &self,
            resref: &str,
            read: &mut dyn FnMut(&dyn crate::world::state::record::Source),
        ) -> bool {
            let found = resref == "door_tpl.utp";
            if found {
                read(&crate::test_support::Fields::default());
            }
            found
        }
    }

    fn world_with_area() -> (World, u32) {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "area", "area", world.module(), Vec3::ZERO);
        let hero = world.hero();
        world.place_mut(hero).unwrap().area = area;
        (world, area)
    }

    /// `CreateObject` (0x00669550) calls `CCObject::SetEventScript` (0x00651A90) whenever `sOverrideScript` is
    /// non-empty, setting `script_set` on both newly created objects (`make_object`) and pooled creatures
    /// (`take_pooled`) so the override persists across save/load.
    #[test]
    fn create_object_sets_event_script_override_for_new_and_pooled_objects() {
        let (mut world, area) = world_with_area();
        let at = Location {
            area,
            position: Vec3::ZERO,
            ..Location::default()
        };

        let (plain, overridden, placeable) = {
            let mut game = Game::new(&mut world, &CreateData, None);
            (
                create_object(&mut game, ObjectType::Creature.bit(), "wolf", at, "", true, 0),
                create_object(&mut game, ObjectType::Creature.bit(), "wolf", at, "custom_ai", true, 0),
                create_object(
                    &mut game,
                    ObjectType::Placeable.bit(),
                    "door_tpl",
                    at,
                    "plc_override",
                    true,
                    0,
                ),
            )
        };

        assert_eq!(world.script_state(plain).unwrap().script, "template_script");
        assert_eq!(world.script_state(plain).unwrap().event_script_override(), None);
        assert_eq!(world.script_state(overridden).unwrap().script, "custom_ai");
        assert_eq!(
            world
                .script_state(overridden)
                .unwrap()
                .event_script_override()
                .map(String::as_str),
            Some("custom_ai")
        );
        assert_eq!(
            world
                .script_state(placeable)
                .unwrap()
                .event_script_override()
                .map(String::as_str),
            Some("plc_override")
        );

        world.game_mode_controller_mut().set_mode_for_test(GameMode::Loading);
        assert!(world.create_pool(area, "wolf.utc", 1));
        {
            let mut game = Game::new(&mut world, &CreateData, None);
            create_pool_creatures(&mut game, area);
        }
        world.game_mode_controller_mut().set_mode_for_test(GameMode::Explore);
        let pooled = {
            let mut game = Game::new(&mut world, &CreateData, None);
            create_object(
                &mut game,
                ObjectType::Creature.bit(),
                "wolf.utc",
                at,
                "pooled_override",
                true,
                0,
            )
        };
        assert_eq!(world.script_state(pooled).unwrap().script, "pooled_override");
        assert_eq!(
            world
                .script_state(pooled)
                .unwrap()
                .event_script_override()
                .map(String::as_str),
            Some("pooled_override")
        );
    }

    /// `CCPlaceable::ReadFields` (0x00750370): dynamically created placeables populate `Placeable::base_type` from
    /// `placeable_types.BaseType` so `&NO_TABLES` door checks recognize them immediately.
    #[test]
    fn create_object_placeable_populates_base_type_from_placeable_types() {
        let (mut world, area) = world_with_area();
        let at = Location {
            area,
            position: Vec3::ZERO,
            ..Location::default()
        };
        let id = {
            let mut game = Game::new(&mut world, &CreateData, None);
            create_object(&mut game, ObjectType::Placeable.bit(), "door_tpl", at, "", true, 0)
        };
        assert_eq!(world.placeable(id).unwrap().base_type, Some(DOOR_BASE_TYPE));
        assert!(is_door(&world, &crate::game::NO_TABLES, id));
    }
}
