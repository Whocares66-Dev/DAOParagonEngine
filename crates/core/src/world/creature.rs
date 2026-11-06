//! Script functions of an object's own state (dev/plan.md, workstream 3): its group and team,
//! combat state, rank, plot flag, AI level, weapon set, interactivity, its template's gender,
//! race and packages; distances, group hostility, roaming, `RandomFloat`. Each value is the
//! template's where it has one (the host sets them), else as scripts set it, else its default.

use crate::vm::functions::Functions;
use crate::vm::machine::Machine;
use crate::vm::value::Value;
use crate::world::ObjectType;

/// A state's getter and setter by their script.ldf numbers (0 for none), its key in the
/// object's state and its default.
const STATES: &[(u16, u16, &str, i32)] = &[
    (167, 0, "weapon_set", 0),
    (469, 470, "group", 0),
    (807, 806, "team", -1),
    (526, 525, "combat_state", 0),
    (677, 676, "interactive", 1),
    (183, 766, "rank", 0),
    (221, 222, "ai_level", 0),
    (217, 218, "plot", 0),
    (263, 264, "gender", 1),
    (269, 270, "race", 0),
    (317, 0, "package", 0),
    (318, 0, "package_ai", 0),
    (763, 0, "combatant", 0), // CREATURE_TYPE_COMBATANT unless the template says otherwise
    // Immortal: read and set by is_immortal and set_immortal; a creature's health kept from
    // falling below 1 (properties.rs).
    (219, 220, "immortal", 0),
    // IsHumanoid (0x00666450): apr_base's CombatModelTree contains "combat_humanoid"; the host says.
    (363, 0, "humanoid", 0),
    // In stealth.
    (759, 758, "stealth", 0),
    // GetWeaponsUnsheathedStatus (0x00668A20 case 0, 0x007C34C0; DAOLib dev/script_commands/inventory.md): the combat
    // block's drawn bytes, the main hand's (+0x08) for weapon styles -1, 0 and 2, both hands' for 1 and 3. Paragon draws
    // and sheathes both hands together (the host's Sheathing command writes it), so one state answers for both.
    (160, 0, "weapons_unsheathed", 0),
    // The template's TreasureCategory, where the host gives it.
    (315, 0, "treasure_category", 0),
    // Frozen as a statue (+0xC94: the update's statue block, creature_update.rs, is skipped); a ghost; what an item's
    // usability test answered: kept, nothing reads the last two yet.
    (0, 642, "statue", 0),
    (0, 643, "ghost", 0),
    (0, 813, "can_use_item", 0),
    // Hostile (1) or not (0) whatever its group (combat.rs's hostile_to); ResetReaction (669)
    // removes it.
    (0, 471, "reaction_override", 0),
    // Whether the Survival skill can track it: a creature can until a script says otherwise.
    (765, 764, "can_be_tracked", 1),
    // Drawn however far or hidden: kept, but nothing in the exe reads the byte (+0x2C6) it writes,
    // and it is not saved (DAOLib dev/script_commands/objects.md), so the host culls nothing by it.
    (0, 187, "always_visible", 0),
    // Whether the player may change its equipment: kept for the interface, which has none yet.
    (0, 391, "can_change_equipment", 1),
    // background_defaults' row for chargen: the host's where it gives it, else the first row.
    (637, 0, "background_defaults_index", 0),
    // ShowAsAllyOnMap (0x006665C0): the creature's +0xCB4, which the map lists a perceived creature by (map.rs).
    (0, 364, "show_as_ally_on_map", 0),
];

/// A state's key by its name, for setting one an object has not been given yet.
pub fn state_key(name: &str) -> Option<&'static str> {
    STATES.iter().map(|s| s.2).find(|k| *k == name)
}

/// The states a creature alone has (the exe's shared object getter and setter, 0x00668A20 and
/// 0x0066BE50, fall through for anything else: DAOLib dev/script_commands/Party.md and
/// spells_combat.md): their getters answer 0 and their setters do nothing for another object.
/// GetStealthEnabled, SetStealthEnabled, GetCreatureCanBeTracked, SetCreatureCanBeTracked,
/// SetCreatureRank.
/// SetCanChangeEquipment too, which keeps the int as a flag (inventory.md, 0x00665C80).
/// SetCreatureRacialType (0x0065A600, bio_appearance.md): any int, on a creature; the model rebuilt
/// from its own appearance is the host's, the scripts doing the rest (Chargen_SelectRace).
const CREATURE_ONLY: &[u16] = &[759, 758, 765, 764, 766, 391, 270];

/// The flags of a `CCObject` (DAOLib dev/script_commands/objects.md): SetObjectAlwaysVisible,
/// IsPlot, SetPlot, IsImmortal, Engine_SetImmortal. Their handlers find the object with
/// `GetObjectById`, so an area, the module or the party answers 0 and is not set.
const OBJECT_ONLY: &[u16] = &[187, 217, 218, 219, 220];

/// A creature's Health "don't regenerate" flag (the property's +0x74), which `SetPlot` sets: the
/// key in its state, read by properties.rs's regeneration.
pub(crate) const HEALTH_NO_REGEN: &str = "health_no_regen";

/// A creature's Health minimum (the property's +0x78), 1 while `Engine_SetImmortal` has made it
/// immortal: the key in its state, read by properties.rs's clamp of the current.
pub(crate) const HEALTH_MINIMUM: &str = "health_minimum";

/// `IsImmortal` (219, main-vtable slot +0x168, objects.md): the immortal int as stored (+0x2C0)
/// for an object not a creature, so 5 set gives 5; for a creature (0x006A3750) 1 when it is
/// non-zero or the creature's command under way is a deathblow (COMMAND_TYPE_DEATHBLOW, 38), else
/// 0. No object, an area, the module or the party: 0.
pub(crate) fn is_immortal(world: &crate::world::World, o: u32) -> i32 {
    let Some(x) = world.object(o) else { return 0 };
    let stored = x.state.get("immortal").copied().unwrap_or(0);
    if x.kind != ObjectType::Creature {
        return stored;
    }
    let deathblow = x.current.as_ref().is_some_and(|c| c.kind == crate::commands::DEATHBLOW);
    i32::from(stored != 0 || deathblow)
}

/// `Engine_SetImmortal` (220, slot +0x16C, objects.md): the int stored as given (+0x2C0). A
/// creature's (0x006AD130) also sets its Health's minimum to 1 for a non-zero int, 0 for zero
/// (Health's slot 12, 0x0079C490), so any later set of its current health stays at 1 or more
/// (properties.rs). Nothing for no object, an area, the module or the party. The death effect
/// calls it with 0 on an immortal creature before it is prepared (effects.rs).
pub fn set_immortal(world: &mut crate::world::World, o: u32, v: i32) {
    let Some(x) = world.object_mut(o) else { return };
    x.state.insert("immortal", v);
    if x.kind == ObjectType::Creature {
        x.state.insert(HEALTH_MINIMUM, i32::from(v != 0));
    }
}

/// A saved object's immortal flag (SavegameObjectImmortal 16220) as the save load puts it back: `CCObject::LoadFromStruct`
/// (0x00698ED0) stores the byte alone (+0x2BC), as the template's is (area.rs), not `set_immortal`'s property write. So a
/// follower the save has immortal keeps Health's minimum at 0, as seen in the original (`SetCreatureProperty` health 0
/// took it to 0, dead with no death effect), where after `Engine_SetImmortal(1)` the same write stopped at 1.
pub fn restore_immortal(world: &mut crate::world::World, o: u32, v: i32) {
    if let Some(x) = world.object_mut(o) {
        x.state.insert("immortal", v);
    }
}

/// A creature's sound set (creature +0x96C, a name such as `ss_pc_mhuman_wise`): the one its barks play from
/// (PlaySoundSet's lines are `sst_<set>`'s and `sse_<set>`'s), kept in its `strings` under this key. None or empty: no
/// set.
pub const SOUND_SET: &str = "sound_set";
/// A creature's default sound set (+0x988, saved as SavegameDefaultSoundSet 16952): its template's, or the last
/// SetSoundSet's. A model build at the creature's own appearance goes back to it (0x006BDC70; not ported).
pub const DEFAULT_SOUND_SET: &str = "default_sound_set";

/// `CCCreature::ForScript_SetSoundSet` (0x006BD0E0, GOG; DAOLib dev/AUDIO.md "0x006BD0E0 in full", DAOLib 806d525):
/// nothing when the name is the creature's set already (0x004C0DE0 at 0x006BD12D, exact and case-sensitive); else
/// the name stored as given (+0x96C, 0x006BD155) and, with `default`, as the default too (+0x988, 0x006BD16B). Both
/// stores come before the project load (0x005BA220 at 0x006BD182), so a failed load leaves them; what follows a load
/// (the old project let go, `Disable2DAProbabilities`, the `sse_` faces) is the host's audio. Its callers: SetSoundSet
/// (182, `ScriptCommand::SETSOUNDSET` 0x00664350) with `default`; the template load (`load_sound_set`); the save load
/// (0x006BE980: SavegameDefaultSoundSet 16952 into +0x988, then SavegamePlayerSoundSet 16951 through this call without
/// `default`); the GUI's SetSoundSetMessage (0x0060B9C0, directly) without it; the creature's message handler
/// (0x006BE480) without it, assigning +0x988 too. Not a creature: nothing.
pub fn set_sound_set(world: &mut crate::world::World, creature: u32, name: &str, default: bool) {
    let Some(x) = world.object_mut(creature).filter(|x| x.kind == ObjectType::Creature) else {
        return;
    };
    // An equal name skips the default's store too (that store is inside the branch).
    if x.strings.get(SOUND_SET).map_or("", String::as_str) == name {
        return;
    }
    x.strings.insert(SOUND_SET, name.to_owned());
    if default {
        x.strings.insert(DEFAULT_SOUND_SET, name.to_owned());
    }
}

/// The template load's part (0x006C06F0): the template's SoundSet resource name cut at its first '.' (0x006C0972 to
/// 0x006C099A) stored as the default (+0x988, 0x006C09C7) whatever the set is, then given through `set_sound_set`
/// without `default` (0x006C09DE). Not a creature: nothing.
pub fn load_sound_set(world: &mut crate::world::World, creature: u32, template_set: &str) {
    let Some(x) = world.object_mut(creature).filter(|x| x.kind == ObjectType::Creature) else {
        return;
    };
    let template_set = template_set.split('.').next().unwrap_or_default();
    x.strings.insert(DEFAULT_SOUND_SET, template_set.to_owned());
    set_sound_set(world, creature, template_set, false);
}

/// A creature's sound set (`SOUND_SET`, +0x96C): empty for none, or for no creature.
pub fn sound_set(world: &crate::world::World, creature: u32) -> &str {
    world
        .get(creature)
        .and_then(|x| x.strings.get(SOUND_SET))
        .map_or("", String::as_str)
}

/// What a GetNearestObject* asks for besides the type and the flags: a tag (435; empty for the
/// rest), a group (436; -1, any, for the rest) and whether only hostile objects count (127, an
/// on/off switch; off for the rest). The handler never sets the group and hostility slots for
/// 433, 435 and 436 (lib-agent-2-nearest.md): -1 and off are the evident intent.
struct Nearest {
    tag: String,
    group: i32,
    hostile: bool,
}

impl Nearest {
    fn any() -> Self {
        Nearest {
            tag: String::new(),
            group: -1,
            hostile: false,
        }
    }
}

impl Functions<'_> {
    /// The GetNearestObject* search (ScriptBackend::GetNearestObjects 0x006849C0 and its filter
    /// 0x0067FEC0; lib-agent-2's reading, 2026-10-18, lib-agent-2-nearest.md): the objects of the
    /// source's area, nearest first by squared 3-D distance from `at`, as many as asked (0 or
    /// fewer is 1), each passing, in order:
    /// - active, unless a tag is asked for (scripts find a creature they set inactive by its tag,
    ///   bhm100tr_jowan_caught's Irving, Greagoir and Duncan);
    /// - the type mask (OBJECT_TYPE_* bits);
    /// - the tag, compared exactly (the compare's body, 0x004C0350, taken as exact);
    /// - the group, unless -1;
    /// - hostile to the source by IsObjectHostile's rule (0x0064B900, both creatures), when asked;
    /// - living, when asked: the health slot (+0x120) above 0, so an item (-1) never is;
    /// - perceived, when asked: in the source creature's perceived set (+0xC18), membership alone
    ///   (sight and stealth decide what goes in the set, perception.rs). A source that is not a
    ///   creature dereferences null in the exe; here it perceives nothing.
    ///
    /// The source itself only with `include_self`. Equal distances keep the exe's scan order, the
    /// area's list sorted by x walked outward from the source; here the ids' order stands in.
    #[allow(clippy::too_many_arguments)]
    fn nearest(
        &self,
        area: u32,
        at: [f32; 3],
        from: u32,
        kind: i32,
        count: i32,
        living: bool,
        perceived: bool,
        include_self: bool,
        what: &Nearest,
    ) -> Vec<Value> {
        let seen = self
            .world
            .get(from)
            .filter(|o| o.kind == ObjectType::Creature)
            .map(|o| o.creature.perceived.clone())
            .unwrap_or_default();
        let mut found: Vec<(f32, u32)> = self
            .world
            .ids()
            .into_iter()
            .filter_map(|id| self.world.get(id))
            .filter(|o| o.area == area)
            .filter(|o| o.is_active() || !what.tag.is_empty())
            .filter(|o| kind == -1 || o.kind.bit() & kind != 0)
            .filter(|o| what.tag.is_empty() || o.tag == what.tag)
            .filter(|o| what.group == -1 || o.state.get("group").copied().unwrap_or(0) == what.group)
            .filter(|o| !what.hostile || crate::combat::hostile_to(self.world, o.id, from))
            .filter(|o| !living || crate::world::properties::health_of(self.world, o.id) > 0)
            .filter(|o| !perceived || seen.contains(&o.id))
            .filter(|o| include_self || o.id != from)
            .map(|o| {
                let d = (0..3).map(|i| (o.position[i] - at[i]).powi(2)).sum::<f32>();
                (d, o.id)
            })
            .collect();
        found.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        found
            .into_iter()
            .take(count.max(1) as usize)
            .map(|(_, id)| Value::Object(id))
            .collect()
    }

    /// An object-state function by its number (one `arity` lists).
    pub(crate) fn creature_function(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        let only_creatures = CREATURE_ONLY.contains(&command);
        let only_objects = OBJECT_ONLY.contains(&command);
        let fits = |o: &crate::world::Object| {
            (!only_creatures || o.kind == ObjectType::Creature) && (!only_objects || o.kind.is_object())
        };
        if matches!(command, 263 | 269) {
            // GetCreatureGender (0x0065A400), GetCreatureRacialType (0x0065A590): a creature's,
            // -1 for anything else and no object (DAOLib dev/script_commands/bio_appearance.md).
            let key = if command == 263 { "gender" } else { "race" };
            let o = m.pop_object()?;
            let v = match self.world.get(o) {
                Some(o) if o.kind == ObjectType::Creature => {
                    o.state.get(key).copied().unwrap_or(if command == 263 { 1 } else { 0 })
                }
                _ => -1,
            };
            m.push(Value::Int(v));
            return Ok(());
        }
        if command == 219 {
            let o = m.pop_object()?;
            m.push(Value::Int(is_immortal(self.world, o)));
            return Ok(());
        }
        if command == 220 {
            let o = m.pop_object()?;
            let v = m.pop_int()?;
            set_immortal(self.world, o, v);
            return Ok(());
        }
        // IsHumanoid is read from the creature's appearance as it stands (`ForScript_IsHumanoid`, 0x006A25A0), so a hero
        // whose race creation has just changed is answered for the new look; the state is the host's where there is no data.
        if command == 363 && self.data.is_some() {
            let o = m.pop_object()?;
            let v = i32::from(self.world.get(o).is_some() && crate::combat::attack::combat_humanoid(self, o));
            m.push(Value::Int(v));
            return Ok(());
        }
        // GetAILevel (0x00659DE0) and SetAILevel (0x00659E40), DAOLib dev/PARTY.md:519, :525: the level as
        // the engine chooses it (or the one a script pinned), -1 unlocking.
        if command == 221 {
            let o = m.pop_object()?;
            let v = if self.world.get(o).is_some_and(fits) {
                crate::party::ai_level(self.world, o)
            } else {
                0
            };
            m.push(Value::Int(v));
            return Ok(());
        }
        if command == 222 {
            let o = m.pop_object()?;
            let v = m.pop_int()?;
            if self.world.get(o).is_some_and(fits) {
                crate::party::set_ai_level(self.world, o, v);
            }
            return Ok(());
        }
        if let Some(&(_, _, key, default)) = STATES.iter().find(|s| s.0 == command) {
            let o = m.pop_object()?;
            let v = match self.world.get(o) {
                Some(o) if fits(o) => o.state.get(key).copied().unwrap_or(default),
                Some(_) => 0,
                None => default,
            };
            m.push(Value::Int(v));
            return Ok(());
        }
        if command == 470 {
            // SetGroupId (0x0065BB00, reaction.md): a creature's change of group tells perception
            // who now differs in hostility (perception.rs); any other object's is a plain write.
            let o = m.pop_object()?;
            let group = m.pop_int()?;
            let Some(x) = self.world.get(o) else { return Ok(()) };
            let (creature, old) = (
                x.kind == ObjectType::Creature,
                crate::combat::perception::group(self.world, o),
            );
            if creature && old == group {
                return Ok(());
            }
            if let Some(x) = self.world.get_mut(o) {
                x.state.insert("group", group);
            }
            if creature {
                crate::combat::perception::group_changed(self.world, o, old);
            }
            return Ok(());
        }
        if let Some(&(_, _, key, _)) = STATES.iter().find(|s| s.1 == command) {
            let o = m.pop_object()?;
            let v = m.pop_int()?;
            // SetCanChangeEquipment, SetObjectAlwaysVisible (0x00661C00) and SetPlot (0x00659B70)
            // keep the int as a flag.
            let v = if matches!(command, 391 | 187 | 218) {
                i32::from(v != 0)
            } else {
                v
            };
            // SetCreatureGender (0x0065A470) and SetCreatureRacialType (0x0065A600) act only for a different value,
            // and then rebuild the model through SetAppearance (0x006C1400), which recomputes the weapon style.
            let appearance = matches!(command, 264 | 270)
                && self.world.get(o).is_some_and(|x| {
                    x.kind == ObjectType::Creature
                        && x.state.get(key).copied().unwrap_or(i32::from(command == 264)) != v
                });
            // SetCombatState (0x006AE0A0) returns at once for the value it holds, and stores the script's int raw.
            if command == 525
                && self
                    .world
                    .get(o)
                    .is_some_and(|x| x.kind == ObjectType::Creature && x.state.get(key).copied().unwrap_or(0) == v)
            {
                return Ok(());
            }
            // SetStealthEnabled (0x006A2400) and SetGhost (0x006BBFC0) act on a change of the stored int alone, and their
            // hand items' effects follow (effects/hand_items.rs).
            let changed = matches!(command, 758 | 643)
                && self.world.get(o).is_some_and(|x| {
                    x.kind == ObjectType::Creature && fits(x) && x.state.get(key).copied().unwrap_or(0) != v
                });
            if let Some(x) = self.world.get_mut(o).filter(|o| fits(o)) {
                // SetTeamId (0x0065BC30) writes the current team (+0x3C4) and not the original (+0x3C8), which a pooled
                // creature's reset (0x006AB900) puts back: the team the creature had before its first change is kept.
                if key == "team" {
                    let before = x.state.get(key).copied().unwrap_or(-1);
                    x.state.entry("team_original").or_insert(before);
                }
                x.state.insert(key, v);
                // Only 1 enters combat; any other value runs the leave, which puts the attack target back to none
                // (0x006ABBF0, DAOLib dev/ANIMATION.md).
                if command == 525 && v != 1 && x.kind == ObjectType::Creature {
                    x.creature.attack_target = None;
                }
                // SetPlot on a creature (0x006AD1A0) also sets its Health's "don't regenerate"
                // flag (+0x74), so a creature made plot by script stops regenerating health
                // (properties.rs); a template's Plot does not (objects.md).
                if command == 218 && x.kind == ObjectType::Creature {
                    x.state.insert(HEALTH_NO_REGEN, v);
                }
            }
            if changed {
                match command {
                    758 => self.stealth_changed(o, v != 0),
                    _ => self.ghost_changed(o, v != 0),
                }
            }
            // SetCombatState (0x006AE0A0) runs UpdateAILevel.
            if command == 525 {
                crate::party::update_ai_level(self.world, o);
            }
            if appearance {
                self.appearance_changed(o);
                // A new gender is a changed appearance to SetAppearance (0x006C1400 compares the row and the gender),
                // so the stats' modal check follows (0x006C1591, modal.rs); a new race keeps both and is not one.
                if command == 264 {
                    self.check_modal_abilities(o, false, 0, true);
                }
            }
            return Ok(());
        }
        match command {
            714 => {
                // #34: IsControlled (0x006316D0): in the party's selection, the controlled
                // creature or any other the player has selected with it (party.rs).
                let o = m.pop_object()?;
                m.push(Value::Int(crate::party::selection(self.world).contains(&o).into()));
            }
            37 => {
                let a = m.pop_object()?;
                let b = m.pop_object()?;
                let d = match (self.world.get(a), self.world.get(b)) {
                    // No area test: two objects in different areas give the plain difference of their
                    // coordinates (DAOLib dev/script_commands/math.md, GetDistanceBetween 0x00655A50).
                    (Some(a), Some(b)) => {
                        let (p, q) = (a.position, b.position);
                        ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt()
                    }
                    _ => -1.0,
                };
                m.push(Value::Float(d));
            }
            466 => {
                // GetGroupHostility (0x0064B9A0, reaction.md): the matrix alone, overrides not
                // read; a group is never hostile to itself.
                let a = m.pop_int()?;
                let b = m.pop_int()?;
                m.push(Value::Int(self.world.hostile(a, b).into()));
            }
            467 => {
                // SetGroupHostility (0x0064C060, reaction.md): nothing for a group with itself or where the value
                // is the hostility held (0 or 1, compared as the raw int); else 1 makes them hostile and any
                // other value (2 included, which no hostility equals) not, and perception is refreshed, in the
                // controlled creature's area alone (perception.rs).
                let a = m.pop_int()?;
                let b = m.pop_int()?;
                let value = m.pop_int()?;
                if a != b && i32::from(self.world.hostile(a, b)) != value {
                    self.world.set_hostile(a, b, value == 1);
                    crate::combat::perception::group_hostility_changed(self.world, a, b);
                }
            }
            252 => {
                // The abilities a creature has as scripts gave them (its template's and its
                // package's are not given it yet).
                let o = m.pop_object()?;
                let ability = m.pop_int()?;
                let has = self.world.get(o).is_some_and(|o| o.abilities.contains(&ability));
                m.push(Value::Int(has.into()));
            }
            725 => {
                // Engine_SetModalAbilityGUI: the modal ability switched on or off, as the upkeep
                // effect's apply and removal (effect_upkeep_h) say (0x0071DA90, modal.rs).
                let o = m.pop_object()?;
                let ability = m.pop_int()?;
                let on = m.pop_int()? != 0;
                self.set_modal_ability(o, ability, on);
            }
            726 => {
                // IsModalAbilityActive: as Engine_SetModalAbilityGUI set it. Without it the AI
                // switches a modal ability on again each time it may (the Rage demon's
                // MONSTER_AURA_FIRE, 90151, every frame).
                let o = m.pop_object()?;
                let ability = m.pop_int()?;
                let on = self.world.get(o).is_some_and(|o| o.creature.modal.contains(&ability));
                m.push(Value::Int(on.into()));
            }
            253 => {
                let o = m.pop_object()?;
                let ability = m.pop_int()?;
                m.pop_int()?;
                let added = self.world.get_mut(o).is_some_and(|c| c.abilities.insert(ability));
                // Its passive on the creature's properties (properties.rs).
                self.sync_passives(o);
                // The command native 0x00669AB0 calls AddAbility (0x0071EAC0, at 0x00669BCB), which works the party's
                // tracking out again (0x0071EB7F); it returns early for an ability already held (type 4 excepted) [I],
                // so only an ability newly given refreshes.
                if added {
                    self.refresh_survival();
                }
            }
            254 => {
                // RemoveAbility (0x00669AB0, case 254; DAOLib dev/script_commands/stats.md): on a
                // creature, an ability above 0 with an abi_base row whose AbilityType is not 4: an
                // item ability is silently kept, as AddAbility refuses one. No event. With no
                // tables at hand the row is not asked for. Its passive, cooldown, blend tree and
                // interface entries go with it in the exe; here its passive goes off (properties.rs), the rest
                // having none to drop.
                let o = m.pop_object()?;
                let ability = m.pop_int()?;
                let kind = self.data.map(|d| d.m2da_int(1, "AbilityType", ability, ""));
                let removable = ability > 0 && !matches!(kind, Some(None) | Some(Some(4)));
                if let Some(c) = self.world.get_mut(o).filter(|c| c.kind == ObjectType::Creature)
                    && removable
                {
                    c.abilities.remove(&ability);
                    self.sync_passives(o);
                    // 0x00669AB0 calls RemoveAbility (0x0071EF00, at 0x00669BA2), which works it out again (0x0071F002).
                    self.refresh_survival();
                }
            }
            401 => {
                // GetItemInEquipSlot (items.rs): the set -1, the active one.
                let slot = m.pop_int()?;
                let creature = m.pop_object()?;
                let set = m.pop_int()?;
                m.push(Value::Object(self.item_in_equip_slot(creature, slot, set)));
            }
            433 | 435 | 436 | 127 => {
                let from = m.pop_object()?;
                let mut what = Nearest::any();
                match command {
                    435 => what.tag = m.pop_string()?.to_string(),
                    436 => what.group = m.pop_int()?,
                    127 => what.hostile = m.pop_int()? != 0,
                    _ => {}
                }
                let kind = m.pop_int()?;
                let count = m.pop_int()?;
                let living = m.pop_int()? != 0;
                let perceived = m.pop_int()? != 0;
                let include_self = m.pop_int()? != 0;
                let (area, at) = self.world.get(from).map_or((0, [0.0; 3]), |o| (o.area, o.position));
                let found = self.nearest(area, at, from, kind, count, living, perceived, include_self, &what);
                m.push(Value::Array(0x43, found));
            }
            434 => {
                // GetNearestObjectToLocation (0x00684DD0, DAOLib dev/script_commands/get_nearest.md): the area's X-sorted list walked
                // outward from the location, only the id and type-bit tests (inactive objects count), by 3-D squared distance.
                let l = self.pop_location(m)?;
                let kind = m.pop_int()?;
                let count = m.pop_int()?;
                let mut sorted: Vec<(f32, u32)> = self
                    .world
                    .ids()
                    .into_iter()
                    .filter_map(|id| self.world.get(id))
                    .filter(|o| o.area == l.area)
                    .map(|o| (o.position[0], o.id))
                    .collect();
                sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
                let sorted: Vec<u32> = sorted.into_iter().map(|(_, id)| id).collect();
                let world = &*self.world;
                let found = crate::area_index::nearest_objects(
                    &sorted,
                    l.position,
                    kind as u32,
                    count.max(0) as usize,
                    |id| {
                        world.get(id).map(|o| crate::area_index::Spatial {
                            kind: o.kind.bit().trailing_zeros() as u8 + 1,
                            pos: o.position,
                        })
                    },
                    |id| world.get(id).map(|o| o.position[0]),
                );
                m.push(Value::Array(0x43, found.into_iter().map(Value::Object).collect()));
            }
            669 => {
                // ResetReaction (0x0065BBE0, reaction.md): SetReactionOverride's (471, any object,
                // the raw int) undone on any object, its groups' hostility again. Neither tells
                // perception.
                let o = m.pop_object()?;
                if let Some(o) = self.world.get_mut(o) {
                    o.state.remove("reaction_override");
                }
            }
            325 => {
                // SetClassRank (0x0065F490, DAOLib dev/script_commands/placeables.md): a creature's
                // class list (combat.rs's CreatureData), by class: a rank of 0 takes the class off
                // (and does nothing for one not there), any other is set or added, unchecked.
                // Nothing is recomputed and no event sent. Anything not a creature: nothing.
                let o = m.pop_object()?;
                let class = m.pop_int()?;
                let rank = m.pop_int()?;
                if let Some(o) = self.world.get_mut(o).filter(|o| o.kind == ObjectType::Creature) {
                    if rank == 0 {
                        o.creature.class_ranks.remove(&class);
                    } else {
                        o.creature.class_ranks.insert(class, rank);
                    }
                }
            }
            623 => {
                // GetClassRank (0x0065F510): the class's rank in a creature's list, else 0; as set
                // (the template's class list, SavegameCreatureClassRankList's, is not given it).
                let o = m.pop_object()?;
                let class = m.pop_int()?;
                let rank = self
                    .world
                    .get(o)
                    .and_then(|o| o.creature.class_ranks.get(&class))
                    .copied()
                    .unwrap_or(0);
                m.push(Value::Int(rank));
            }
            767 => {
                let n = self.random_unit();
                m.push(Value::Float(n));
            }
            825 => {
                let o = m.pop_object()?;
                let r = m.pop_float()?;
                if let Some(o) = self.world.get_mut(o) {
                    o.roam_radius = r;
                }
            }
            824 => {
                let o = m.pop_object()?;
                let l = self.pop_location(m)?;
                if let Some(o) = self.world.get_mut(o) {
                    o.roam = Some(l);
                }
            }
            826 => {
                let o = m.pop_object()?;
                let l = self.world.get(o).and_then(|o| o.roam).unwrap_or_default();
                let v = self.keep_location(l);
                m.push(v);
            }
            _ => unreachable!("arity() lists only these"),
        }
        Ok(())
    }
}

/// The arguments the object-state functions take (script.ldf).
pub(crate) fn arity(command: u16) -> Option<u8> {
    // 0 is STATES' "none" (and PrintInteger, which is not here).
    if command == 0 {
        return None;
    }
    if STATES.iter().any(|s| s.0 == command) {
        return Some(1);
    }
    if STATES.iter().any(|s| s.1 == command) {
        return Some(2);
    }
    Some(match command {
        714 | 826 => 1,       // IsControlled, GetRoamLocation
        37 | 466 => 2,        // GetDistanceBetween, GetGroupHostility
        252 => 2,             // HasAbility
        253 => 3,             // AddAbility
        725 => 3,             // Engine_SetModalAbilityGUI
        726 => 2,             // IsModalAbilityActive
        433 => 6,             // GetNearestObject
        434 => 3,             // GetNearestObjectToLocation
        435 | 436 | 127 => 7, // GetNearestObjectByTag, ByGroup, ByHostility
        254 => 2,
        825 | 824 => 2, // SetRoamRadius, SetRoamLocation
        467 => 3,       // SetGroupHostility
        401 => 3,       // GetItemInEquipSlot
        767 => 0,       // RandomFloat
        669 => 1,       // ResetReaction
        623 => 2,       // GetClassRank
        325 => 3,       // SetClassRank
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use crate::combat::tests::call;
    use crate::vm::value::Value;
    use crate::vm::value::Value::{Int as I, Object as O};
    use crate::world::{ObjectType, World};

    #[test]
    fn a_modal_ability_switched_on_and_off() {
        // Engine_SetModalAbilityGUI(creature, ability, on), as the upkeep effect's apply and
        // removal call it; IsModalAbilityActive reads it (the Rage demon's MONSTER_AURA_FIRE).
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), [0.0; 3]);
        assert_eq!(call(&mut w, c, 726, &[O(c), I(90151)]), [I(0)]);
        call(&mut w, c, 725, &[O(c), I(90151), I(1)]);
        assert_eq!(call(&mut w, c, 726, &[O(c), I(90151)]), [I(1)]);
        assert_eq!(call(&mut w, c, 726, &[O(c), I(90152)]), [I(0)]);
        call(&mut w, c, 725, &[O(c), I(90151), I(0)]);
        assert_eq!(call(&mut w, c, 726, &[O(c), I(90151)]), [I(0)]);
    }

    /// IsImmortal, Engine_SetImmortal, IsPlot, SetPlot and SetObjectAlwaysVisible (DAOLib
    /// dev/script_commands/objects.md): a placeable's immortal int as stored, a creature's 0 or 1
    /// and 1 in a deathblow; the flags kept as 0 or 1; nothing for an area.
    #[test]
    fn immortal_plot_and_always_visible_flags() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), [0.0; 3]);
        let c = w.add(ObjectType::Creature, "c", "c", area, [0.0; 3]);
        let p = w.add(ObjectType::Placeable, "p", "p", area, [0.0; 3]);
        call(&mut w, c, 220, &[O(p), I(5)]);
        assert_eq!(call(&mut w, c, 219, &[O(p)]), [I(5)]);
        call(&mut w, c, 220, &[O(c), I(5)]);
        assert_eq!(call(&mut w, c, 219, &[O(c)]), [I(1)]);
        call(&mut w, c, 220, &[O(c), I(0)]);
        assert_eq!(call(&mut w, c, 219, &[O(c)]), [I(0)]);
        w.get_mut(c).unwrap().current = Some(crate::commands::CommandData {
            kind: crate::commands::DEATHBLOW,
            ..Default::default()
        });
        assert_eq!(call(&mut w, c, 219, &[O(c)]), [I(1)]);
        for o in [area, w.module()] {
            call(&mut w, c, 220, &[O(o), I(1)]);
            call(&mut w, c, 218, &[O(o), I(1)]);
            call(&mut w, c, 187, &[O(o), I(1)]);
            assert_eq!(call(&mut w, c, 219, &[O(o)]), [I(0)]);
            assert_eq!(call(&mut w, c, 217, &[O(o)]), [I(0)]);
            assert!(w.get(o).unwrap().state.is_empty());
        }
        call(&mut w, c, 218, &[O(p), I(9)]);
        assert_eq!(call(&mut w, c, 217, &[O(p)]), [I(1)]);
        call(&mut w, c, 187, &[O(p), I(9)]);
        assert_eq!(w.get(p).unwrap().state["always_visible"], 1);
    }

    /// A save's immortal flag is put back without Health's minimum (seen in the original): a health set to 0 stays 0,
    /// where after `Engine_SetImmortal(1)` it stops at 1.
    #[test]
    fn a_restored_immortal_keeps_no_health_minimum() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), [0.0; 3]);
        let c = w.add(ObjectType::Creature, "c", "c", area, [0.0; 3]);
        super::restore_immortal(&mut w, c, 1);
        assert_eq!(call(&mut w, c, 219, &[O(c)]), [I(1)]);
        call(
            &mut w,
            c,
            740,
            &[O(c), I(crate::combat::HEALTH), Value::Float(0.0), I(3)],
        );
        assert_eq!(crate::world::properties::health_of(&w, c), 0);
        call(&mut w, c, 220, &[O(c), I(1)]);
        call(
            &mut w,
            c,
            740,
            &[O(c), I(crate::combat::HEALTH), Value::Float(0.0), I(3)],
        );
        assert_eq!(crate::world::properties::health_of(&w, c), 1);
    }

    #[test]
    fn an_inactive_object_found_by_its_tag_only() {
        // GetNearestObjectByTag (435) finds an inactive object with the tag (the exe's filter:
        // bhm000pt_tranquility shows the inactive bookcase_2 it finds); GetNearestObject (433)
        // finds active ones only.
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), [0.0; 3]);
        let me = w.add(ObjectType::Creature, "me", "me", area, [0.0; 3]);
        let case = w.add(ObjectType::Placeable, "bookcase_2", "b", area, [3.0, 0.0, 0.0]);
        w.get_mut(case).unwrap().active = false;
        let by_tag = |w: &mut World| {
            let args = [O(me), Value::String("bookcase_2".into()), I(-1), I(1), I(0), I(0), I(0)];
            call(w, me, 435, &args)
        };
        assert_eq!(by_tag(&mut w), [Value::Array(0x43, vec![O(case)])]);
        let any = call(&mut w, me, 433, &[O(me), I(-1), I(5), I(0), I(0), I(0)]);
        assert_eq!(any, [Value::Array(0x43, vec![])]);
    }

    #[test]
    fn class_ranks_reaction_and_tracking() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), [0.0; 3]);
        let hero = w.hero();
        // Ranks by class.
        call(&mut w, c, 325, &[O(c), I(2), I(5)]);
        assert_eq!(call(&mut w, c, 623, &[O(c), I(2)]), [I(5)]);
        assert_eq!(call(&mut w, c, 623, &[O(c), I(1)]), [I(0)]);
        // A rank of 0 takes the class off; a placeable keeps no classes.
        call(&mut w, c, 325, &[O(c), I(2), I(0)]);
        assert!(w.get(c).unwrap().creature.class_ranks.is_empty());
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), [0.0; 3]);
        call(&mut w, c, 325, &[O(p), I(2), I(5)]);
        assert_eq!(call(&mut w, c, 623, &[O(p), I(2)]), [I(0)]);
        // Of another group (2, friendly: not hostile to the player's), overridden hostile, then
        // reset to its group's. Within the hero's own group an override counts for nothing.
        call(&mut w, c, 470, &[O(c), I(2)]);
        call(&mut w, c, 471, &[O(c), I(1)]);
        assert!(crate::combat::hostile_to(&w, hero, c));
        call(&mut w, c, 669, &[O(c)]);
        assert!(!crate::combat::hostile_to(&w, hero, c));
        call(&mut w, c, 470, &[O(c), I(0)]);
        call(&mut w, c, 471, &[O(c), I(1)]);
        assert!(!crate::combat::hostile_to(&w, hero, c));
        // Trackable until a script says not.
        assert_eq!(call(&mut w, c, 765, &[O(c)]), [I(1)]);
        call(&mut w, c, 764, &[O(c), I(0)]);
        assert_eq!(call(&mut w, c, 765, &[O(c)]), [I(0)]);
    }

    #[test]
    fn stealth_tracking_and_rank_are_a_creatures_alone() {
        // The shared getter answers 0 and the setter does nothing for a placeable (Party.md,
        // spells_combat.md); a creature's are kept as given, raw.
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), [0.0; 3]);
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), [0.0; 3]);
        assert_eq!(call(&mut w, c, 765, &[O(p)]), [I(0)]);
        for (set, get) in [(758, 759), (764, 765)] {
            call(&mut w, c, set, &[O(p), I(3)]);
            assert_eq!(call(&mut w, c, get, &[O(p)]), [I(0)]);
            call(&mut w, c, set, &[O(c), I(3)]);
            assert_eq!(call(&mut w, c, get, &[O(c)]), [I(3)]);
        }
        call(&mut w, c, 766, &[O(p), I(4)]);
        assert!(!w.get(p).unwrap().state.contains_key("rank"));
        call(&mut w, c, 766, &[O(c), I(4)]);
        assert_eq!(call(&mut w, c, 183, &[O(c)]), [I(4)]);
        // SetGroupId writes any object's group.
        call(&mut w, c, 470, &[O(p), I(5)]);
        assert_eq!(call(&mut w, c, 469, &[O(p)]), [I(5)]);
    }

    /// The GetNearestObject* filters as the exe's 0x0067FEC0 applies them (lib-agent-2-nearest.md):
    /// perceived is the source's perceived set alone; hostility is an on/off switch (off finds
    /// everything, not the non-hostile); living is health above 0, so never an item; a count of 0
    /// is 1; the group -1 is any; tags compare exactly.
    #[test]
    fn the_nearest_searches_filters() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), [0.0; 3]);
        let me = w.add(ObjectType::Creature, "me", "", area, [0.0; 3]);
        let foe = w.add(ObjectType::Creature, "wolf", "", area, [5.0, 0.0, 0.0]);
        let far_foe = w.add(ObjectType::Creature, "wolf", "", area, [9.0, 0.0, 0.0]);
        let friend = w.add(ObjectType::Creature, "Wolf", "", area, [1.0, 0.0, 0.0]);
        let item = w.add(ObjectType::Item, "wolf", "", area, [0.5, 0.0, 0.0]);
        for (o, g) in [(me, 0), (foe, 4), (far_foe, 4), (friend, 0)] {
            w.get_mut(o).unwrap().state.insert("group", g);
        }
        w.set_hostile(0, 4, true);
        const ALL: i32 = -1;
        const CREATURE: i32 = 32;
        let ids = |v: Vec<Value>| match v.into_iter().next() {
            Some(Value::Array(_, items)) => items,
            other => panic!("{other:?}"),
        };
        // ByHostility(TRUE), perceived: only what `me` perceives; none yet.
        let by_hostility = |w: &mut World, hostile: i32, count: i32, perceived: i32| {
            ids(call(
                w,
                me,
                127,
                &[O(me), I(hostile), I(CREATURE), I(count), I(0), I(perceived), I(0)],
            ))
        };
        assert!(by_hostility(&mut w, 1, 5, 1).is_empty());
        w.get_mut(me).unwrap().creature.perceived = vec![far_foe];
        assert_eq!(by_hostility(&mut w, 1, 5, 1), [O(far_foe)]);
        // Not asking for perceived: both foes, nearest first.
        assert_eq!(by_hostility(&mut w, 1, 5, 0), [O(foe), O(far_foe)]);
        // Off: everything, the friend first (not "non-hostile only"); a count of 0 is 1.
        assert_eq!(by_hostility(&mut w, 0, 5, 0), [O(friend), O(foe), O(far_foe)]);
        assert_eq!(by_hostility(&mut w, 1, 0, 0), [O(foe)]);
        // GetNearestObject, living: the item (health -1) is never living.
        let nearest = |w: &mut World, living: i32| ids(call(w, me, 433, &[O(me), I(ALL), I(1), I(living), I(0), I(0)]));
        assert_eq!(nearest(&mut w, 0), [O(item)]);
        assert_eq!(nearest(&mut w, 1), [O(friend)]);
        // ByTag compares exactly: "Wolf" is not "wolf".
        let by_tag = ids(call(
            &mut w,
            me,
            435,
            &[O(me), Value::String("wolf".into()), I(CREATURE), I(5), I(0), I(0), I(0)],
        ));
        assert_eq!(by_tag, [O(foe), O(far_foe)]);
        // ByGroup -1 is any group.
        let by_group = ids(call(
            &mut w,
            me,
            436,
            &[O(me), I(-1), I(CREATURE), I(5), I(0), I(0), I(0)],
        ));
        assert_eq!(by_group.len(), 3);
    }
}
