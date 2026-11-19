//! An object made from its template (`CreateObject`, and the remote's spawn).

use super::shapes::kind_of;
use crate::game::commands::Location;
use crate::gui::GameMode;
use crate::scripting::commands::Functions;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::pool::PARKING;
use crate::world::state::object::ObjectType;

impl Functions<'_> {
    /// `CCArea::CreateObject` (0x00687830) as the script's `CreateObject` handler (0x00669550) uses it; the remote's spawn is the same function with `no_perm_death` 0. The area asked is the
    /// controlled creature's, not the location's: where it has a pool of the template (+0x1D0, [`crate::world::pool`]) the
    /// creature is one taken from it ([`Self::take_pooled`]), else a new one is made. The handler then, for a creature that
    /// has a pool reference, runs `ResetPooledCreature` again and keeps a non-zero `bNoPermDeath` as its +0xBD8.
    pub fn create_object(
        &mut self,
        kind: i32,
        template: &str,
        l: Location,
        script: &str,
        active: bool,
        no_perm_death: i32,
    ) -> u32 {
        let name = crate::world::pool::pool_key(template);
        // The controlled creature's area (`CClientExoApp::GetControlledCreatureArea` 0x005D6B30, ID 10549): `CREATEOBJECT`
        // (0x00669550) with no area makes nothing and answers OBJECT_INVALID (the jump to 0x0066979B with the result still -1);
        // there is no fallback to the location's area.
        let Some(area) = self
            .game
            .world
            .object(crate::game::party::selection::controlled(self.game.world))
            .map(|c| c.area)
            .filter(|&a| self.game.world.get(a).is_some())
        else {
            return OBJECT_INVALID;
        };
        // The pool map (+0x1D0) is looked up whatever the type asked (0x0068789F tests only the map's answer; the type
        // matters to the factory alone): a placeable asked for by a pooled creature's name takes a pooled creature, or
        // nothing when none is available.
        if self.game.world.pool(area, &name).is_some() {
            let id = self.take_pooled(area, &name, l, script, active);
            if id != OBJECT_INVALID {
                self.reset_pooled_creature(id);
                if no_perm_death != 0
                    && let Some(c) = self.game.world.creature_mut(id)
                {
                    c.profile.no_permanent_death = true;
                }
            }
            return id;
        }
        // The handler hands the factory not the mask but its exe type, `(int)(log(nType) / log(2)) + 1` (0x006696A3 to
        // 0x006696C4): the mask's highest set bit alone, so a combined mask makes the type of its highest bit (creature and
        // placeable together a placeable), and a mask of 0 or less (a log of -inf or NaN, truncated to the integer
        // indefinite) none.
        let kind = if kind > 0 { 1 << kind.ilog2() } else { 0 };
        // The factory is called on `this`, the controlled creature's area, with the type, the template and the position
        // (the CALL at 0x0068793B): the object is made in that area, whatever area the location names.
        self.make_object(kind, template, Location { area, ..l }, script, active)
    }

    /// A new object from its template (`CCArea::CreateObjectFromTemplate` 0x006861F0).
    fn make_object(&mut self, kind: i32, template: &str, l: Location, script: &str, active: bool) -> u32 {
        let name = template.strip_suffix(".utc").or_else(|| template.strip_suffix(".utp"));
        let name = name.unwrap_or(template).to_ascii_lowercase();
        match kind_of(kind) {
            Some(k) if self.game.world.get(l.area).is_some() => {
                // The factory (0x006861F0) makes only a creature (type 6) and a placeable (10), and nothing when the
                // template does not load (its loaders 0x006A2900 and 0x0074BB30 answering 0): the script then gets
                // OBJECT_INVALID (objects.md, CreateObject).
                let extension = match k {
                    ObjectType::Creature => "utc",
                    ObjectType::Placeable => "utp",
                    _ => return OBJECT_INVALID,
                };
                let read = self
                    .game
                    .tables
                    .map(|d| d.object_template(&format!("{name}.{extension}")));
                if read.as_ref().is_some_and(Option::is_none) {
                    return OBJECT_INVALID;
                }
                let read = read.flatten();
                let tag = read.as_ref().map_or(name.as_str(), |t| {
                    if t.tag.is_empty() {
                        name.as_str()
                    } else {
                        t.tag.as_str()
                    }
                });
                // The factory (0x006861F0) takes only the location's x and y: its z is the
                // ground's (GroundHeight, 0x00685430).
                let mut position = l.position;
                if let Some(z) = self.game.tables.and_then(|d| d.ground_height(position)) {
                    position.z = z;
                }
                let id = self.game.world.add(k, tag, &name, l.area, position);
                // The template load's sound set (0x006C06F0): its default and its set.
                if let Some(t) = read.as_ref().filter(|_| k == ObjectType::Creature) {
                    crate::world::creature::set_sound_set::load_sound_set(self.game.world, id, &t.sound_set);
                }
                let o = self.game.world.get_mut(id).expect("just added");
                // The template's head-morph name (`CAppearance::ReadFromGff3` 0x00748AE0, `SetMorphName` at 0x00748CB9).
                if let Some(t) = read.as_ref()
                    && let Some(c) = o.creature_data_mut()
                {
                    c.morph_name = crate::animation::character::set_morph_name(&t.head_morph).to_owned();
                }
                // The location's orientation vector as it is (`CCObject::SetOrientation` at 0x00669734), (0, 0, 0) for a
                // default location's.
                o.orientation = l.vector();
                o.set_loaded_active(active);
                // A made object is out of the scene until something shows it: `CCObject`'s constructor (0x00699670) zeroes the
                // shown byte (+0x18C), the visibility target (+0x18D) and the fade's alpha (+0x190). `SetActive` (0x00698CD0)
                // then asks the band pass for its `SetVisible(1)` (0x0069A950), which fades it in over half a second in explore
                // and combat and shows it at once in any other mode (`party::set_visible`).
                let made_active = active && matches!(k, ObjectType::Creature | ObjectType::Placeable);
                if made_active {
                    self.game.world.make_unshown(id);
                }
                let o = self.game.world.get_mut(id).expect("just added");
                let mut template_abilities = Vec::new();
                if let Some(t) = read {
                    o.script = t.script;
                    o.locals = t.locals;
                    for (key, v) in t.state {
                        o.set_word(key, v);
                    }
                    template_abilities = t.abilities;
                    o.appearance = t.appearance;

                    if let Some(range) = t.perception_range
                        && let Some(c) = o.creature_data_mut()
                    {
                        c.perception.set_range(range);
                    }
                    crate::world::area::load_template_dialog(o, &t.dialog);
                }
                if !script.is_empty() {
                    o.script = script.to_string();
                }
                // The template's lists (`LoadTemplateAbilityLists` 0x0071F1F0, from `LoadFromTemplate`): each ability given
                // with its passive, before the items.
                crate::game::abilities::lists::give_template_abilities(
                    &mut self.game,
                    id,
                    &template_abilities,
                    crate::game::abilities::giving::Acquisition::Live,
                );
                // A placeable's template read by its class (`CCPlaceable::ReadFields` 0x00750370, from the template's load
                // 0x0074BB30): its records' fields by name and its setters, in the function's order.
                if k == ObjectType::Placeable
                    && let Some(d) = self.game.tables
                {
                    d.with_template_fields(&format!("{name}.{extension}"), &mut |s| {
                        crate::world::objects::placeable::saved::read_fields(self, id, s)
                    });
                }
                // The template's GroupId goes through `SetGroupId` (`CCCreature::ReadFields` 0x006C0833), which caches the
                // creature's IsHostile (`OnGroupChanged` 0x006B8250).
                if k == ObjectType::Creature {
                    crate::game::combat::perception::cache_hostility(self.game.world, id);
                }
                if k == ObjectType::Creature && self.game.tables.is_some() {
                    crate::game::items::inventory::load_items_from_template(&mut self.game, id, &name, true);
                }
                // The loaded object's slot 0x158, `RestoreState`, runs before SetLocation (0x00686320): a creature's is
                // 0x006A8AC0 (the AI level, the hero and follower handling, the hostility cache); a placeable's is 0x007500D0,
                // `SetTrapDetected(+0x5EC, 1)`, the flag set to itself and its stamp asked of an area the object does not have
                // yet (+0x254 is the constructor's none until SetLocation, so `StampPlaceablePatch` 0x00A46E60 finds no
                // grid): nothing to do here ([`crate::world::World::for_script_set_trap_detected`] finds no grid either).
                if k == ObjectType::Creature {
                    crate::world::creature::restore_state::restore_state(self.game.world, id);
                }
                // AddToArea (SetLocation 0x006B6BC0) makes the physics controller (CreatePhysicsController 0x006B1ED0),
                // which outside the loading mode calls SnapToGround(1) (0x006B1790): the overlap test skipped, the
                // nearest safe place (GetSafeLocation within 10 m) always asked for, so a spot that is not safe (in
                // the void, beyond a wall) moves the creature to one that is. Read 2026-11-04; Eluvian's spawns agree.
                if k == ObjectType::Creature && self.game.world.game_mode_controller.mode() != GameMode::Loading {
                    let landed = self.snap_placement_forced(id, position);
                    if let Some(o) = self.game.world.get_mut(id) {
                        o.position = landed;
                    }
                }
                // Added to the area (0x006861F0 → the class's add-to-area), which queues a creature's or a placeable's
                // SPAWN on its first entry (DAOLib dev/LOAD_EVENTS.md "SPAWN at the first entry").
                self.game.world.add_to_area(id);
                if made_active {
                    crate::world::objects::scene::active_changed(self.game.world, id, true);
                }
                id
            }
            _ => OBJECT_INVALID,
        }
    }
}

impl Functions<'_> {
    /// The pooled branch of `CCArea::CreateObject` (0x00687830, GOG): the first creature of the pool that is available
    /// (`CreaturePoolRef::GetAvailable` 0x0069E310) is made unavailable (0x0069E300), `ResetPooledCreature` (0x006AB900,
    /// [`Self::reset_pooled_creature`]) and `CCObject::SetPosition(location, 0)` (0x00695540: the place stored as given, its z
    /// the location's, then `CCCreature::OnPositionChanged` 0x006B5EF0, which snaps to the ground only through a physics
    /// controller, +0x770, and a parked creature has none: `SetActive(false)` destroyed it). Then the handler's orientation
    /// and `SetActive(bSpawnActive)` (0x006B5D90), whose activation makes the controller (`CreatePhysicsController`
    /// 0x006B1ED0, with the forced snap outside the loading mode: [`Self::snap_placement_forced`] as `make_object` has it), and the
    /// override script (0x00669550). A pooled creature sends no SPAWN (DAOLib dev/LOAD_EVENTS.md). A pool with none available gives
    /// null (`CCArea::CreateObject` 0x00687830: EBP, the result, is set only to the object made or the pooled creature taken and
    /// moved to EAX at the exit, 0x0068787E, 0x0068792A, 0x00687953), which the script command's result is as OBJECT_INVALID.
    fn take_pooled(&mut self, area: u32, name: &str, l: Location, script: &str, active: bool) -> u32 {
        let Some(id) = self.game.world.first_available_pooled(area, name) else {
            return OBJECT_INVALID;
        };
        self.game.print(format!(
            "create_object: pooled {name} -> {id:x} given location ({:.2}, {:.2}, {:.2}) area {:x} (from {:?})",
            l.position.x,
            l.position.y,
            l.position.z,
            l.area,
            self.game.world.get(id).map(|o| o.position)
        ));
        self.game.world.set_pool_available(id, false);
        self.reset_pooled_creature(id);
        if let Some(o) = self.game.world.get_mut(id) {
            o.position = l.position;
            o.orientation = l.vector();
        }
        // An activation makes the controller and its snap ([`crate::world::World::set_active`]).
        self.set_active(id, active);
        if !script.is_empty()
            && let Some(o) = self.game.world.get_mut(id)
        {
            o.script = script.to_string();
        }
        self.game.print(format!(
            "create_object: {id:x} after the snap at {:?}",
            self.game.world.get(id).map(|o| o.position)
        ));
        self.game.world.place(id);
        id
    }

    /// `CCCreature::ResetPooledCreature` (0x006AB900): for a creature with a pool reference that is not available (it has just
    /// been taken), its health (property 7) and its property 8 set to their totals (`SetCurrent(p, total, 1)`, 0x0071B320:
    /// the health handler runs, so a corpse is revived by it, `OnHealthChanged` 0x006BC4B0), its team taken out of the area's
    /// team of the current one and put in the original's, and its slot 0xB0 `Play(1, 1.0, -1.0, 1)` (the idle row at once,
    /// which stands a corpse up: the host's, from its health). The original team (+0x3C8) is the team the creature had before
    /// a script first changed it: `ReadFields` stores the saved TeamId into +0x3C4 and +0x3C8 alike (0x0069B154; DAOLib
    /// dev/COMBAT.md), so a loaded creature's original team is its team at the load.
    ///
    /// Not ported: a null stats object (+0x7C4, `JZ` at 0x006AB935) skipping both `SetCurrent` calls. Every pooled
    /// creature is made from a creature template by `CreatePoolCreatures` ([`Self::create_pool_creatures`]), and
    /// `CCCreature`'s constructor (0x006B9ED0) builds its stats, so neither caller (0x00669550, 0x00687830) passes one
    /// without.
    pub(crate) fn reset_pooled_creature(&mut self, id: u32) {
        if self.game.world.creature(id).is_none_or(|o| o.pool.is_none()) || self.game.world.get_pool_available(id) {
            return;
        }
        for property in [crate::game::combat::HEALTH, 8] {
            let total = crate::world::creature::life::property(
                self.game.world,
                self.game.tables(),
                id,
                property,
                crate::world::properties::TOTAL,
            )
            .unwrap_or(0.0);
            crate::world::creature::life::set_property(
                &mut self.game,
                id,
                property,
                crate::world::properties::CURRENT,
                total,
            );
        }
        // 0x006AB9F6: the creature's area (slot 0xA0), when it has one, takes it out of its team (RemoveObjectFromTeam) and the
        // current team becomes the original (0x006AB9FB, unconditional: the team its last template or instance read gave it,
        // the constructor's -1 where none gave one) and puts it back at the end of that team's list (AddObjectToTeam), as
        // `SetTeamId` does.
        // With no area (slot 0xA0 null, `JZ 0x006ABA10` at 0x006AB9EA: `GetArea` 0x00695CD0 answers null too where the area
        // id names an object that is not an area) the team is left as it is: the copy of the original into the current
        // team is made inside the area's branch.
        if self.game.world.area(id).is_some() {
            let original = self
                .game
                .world
                .get(id)
                .map_or(crate::world::area_objects::NO_TEAM, |o| o.allegiance.original_team);
            self.game.world.change_team(id, original);
        }
        // 0x006ABA30: slot 0xB0, `Play(1, 1.0, -1.0, 1)`, after the reset whatever it did: the idle row at once, which the
        // host plays (`World::idle_plays`).
        self.game.world.idle_plays.push(id);
    }

    /// `CCArea::CreatePool` (0x00687410) for the script's `CreatePool` (0x006598D0, DAOLib dev/script_commands/objects.md), in
    /// the controlled creature's area: the pool opened with its slots empty (`World::open_pool`; the creatures come at the
    /// load's step 5, [`Self::create_pool_creatures`]). Answers whether it made one.
    pub fn create_pool(&mut self, area: u32, template: &str, size: i32) -> bool {
        self.game.world.get(area).is_some() && self.game.world.create_pool(area, template, size)
    }

    /// `CCArea::CreatePoolCreatures` (0x00687570, from the area load's step 5, 0x006C9186): for each pool of the area, each
    /// slot still empty gets a creature made from the template (`CreateObjectFromTemplate` type 6) at [`PARKING`], its id put
    /// in the slot, a pool reference ensured (0x0069FCC0), tagged `pool_<template><index>` and `SetActive(false)` (slot
    /// 0x140), which makes it available (`World::set_active`). A template that does not load leaves its slot empty. The
    /// template, the reference's name and the tag's stem are the pool's key (the map node's string, copied at 0x0068762A):
    /// the resource's text as `CreatePool` made it (`ResRef::ToString`, lower case), not as the script wrote it.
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
    pub fn create_pool_creatures(&mut self, area: u32) {
        for (name, slots) in self.game.world.empty_pool_slots(area) {
            for index in slots {
                let at = Location {
                    area,
                    position: PARKING,
                    facing: 180.0,
                    orientation: None,
                };
                let id = self.make_object(32, &name, at, "", false);
                if id == OBJECT_INVALID {
                    continue;
                }
                self.game.world.fill_pool_slot(area, &name, index, id);
                self.game.world.ensure_pool_ref(id, &name);
                // `ECString::Left(name, length - 4)`: the exe cuts the extension's four characters whatever the name is.
                let stem = name.char_indices().rev().nth(3).map_or("", |(at, _)| &name[..at]);
                self.game.world.retag(id, &format!("pool_{stem}{index}"));
                self.game.world.set_active(id, false);
            }
        }
    }
}
