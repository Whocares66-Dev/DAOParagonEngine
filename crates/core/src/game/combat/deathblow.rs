//! What a deathblow holds while it lasts and gives back at its end: the game's time scale, the explore camera's follow, the
//! attacker's movement controller and its place. The row, the kill and the clips are the start's other half
//! (`deathblow_choice`, `Functions::deathblow_death`, paragon's `deathblow`).
//!
//! Read in the GOG exe (2026-11-06, ghidra-dao, the disassembly checked against the decompilation):
//! - **The start** (`Commands::DeathblowStart` 0x00745E10, its tail): once its cast is added (sub-action 37,
//!   `CCObject::AddPlayAnimationSubAction` 0x007A5FC0 answering 1 at 0x00746406) the attacker takes hold of the time scale
//!   (`CClientExoApp::AcquireTimeScale` 0x00745DF0 at 0x0074641C) and, where the blow has a placement (a large creature's spot,
//!   1 to 5), is put on the explore camera's follow list (`CameraControllerBase::SetObjectFollowed(id, 1)` at 0x00746440) and
//!   the command's flag 1 is set (`CDataArrays::SetFlag(1, 1)` at 0x0074644D) to say so. No cast added: none of it.
//! - **The placement** (0x0074606F, 0x00746180): a script's type of 19 to 23 is placement type - 18 (whatever the target); an
//!   automatic choice's is `max(FindDeathblowSyncPlacement, 1)` for a target whose ValidDeathBlows is 2, else 0
//!   ([`crate::game::combat::attack::deathblow_start::deathblow_choice`]).
//! - **The controller**: the cast is added with its flag 5 set (`push 1` at 0x007463E7, AddPlayAnimationSubAction's fifth
//!   argument), so `PlayAnimation` (0x007A4390) takes the creature's controller interaction count down by one at its first run
//!   (`AdjustControllerInteractionCount(0)` 0x006A0E30, at 0x007A462F) and up by one once the clip has run out (its int 6, unset,
//!   is 0: 0x007A467E): while it plays no other creature's sweep meets the attacker.
//! - **The end** (`Commands::DeathblowEnd` 0x00747360, the end handler of every ending, a clear's too): with the command's flag 1,
//!   off the follow list (`SetObjectFollowed(id, 0)` at 0x007473CA, every entry of the id: `std::list::remove`); the time
//!   scale let go (`ReleaseTimeScale` 0x005D8240 at 0x007473DE); the interaction count set to 1
//!   (`SetControllerInteractionCount` 0x0069EBB0 at 0x007473E7); the manual placement ended (vtable +0x178,
//!   `CCCreature::EndManualPlacement` 0x006BA870: a ground snap where +0x420 was set); the sync-align's rate reversed
//!   (`SyncAlign::ReverseIfPositive` 0x007C1A30 on +0x744); then `CCArea::GetSafeLocation` (0x0073E370) about the creature's
//!   place within 5.0 m (0x00AE7308), the creature's movement path, reachable 0, snap 0, creature check 0, min radius 0.0
//!   (pushes 0x00747403-0x0074743A), and where it finds one `CCObject::SetPosition(found, 0)` (0x00695540; a place equal to
//!   the creature's own changes nothing, 0x0069555E). Last `Commands::EndShared` (0x00746900).
//!
//! The start up to its cast is [`deathblow_start`]; its pair half is [`deathblow_bind`] (the attacker bound to its victim, its
//! dwarf offset, its manual placement set and the cast's placement); the end's is here too: the manual placement given back (a ground snap, before the safe place) and the
//! sync-align's rate reversed. `animation::sync_align` has the pair's rate and the root's walk.
//! `SetPosition`'s own handler (vtable +0x7C, `CCCreature::OnPositionChanged` 0x006B5EF0) leaves the found place as it is (it writes
//! the physics controller's place, the room, the obstacle and the light subset from it, and with the flag 0 refreshes the
//! creature's triggers, 0x006B610A): the end runs `set_position`, the snap and that refresh.

use crate::ai::movement::{INTERACTION_COUNT, MANUAL_PLACEMENT};
use crate::game::commands::{CommandData, DEATHBLOW};
use crate::scripting::commands::Functions;
use crate::world::World;

/// The command's flag that says the blow put its attacker on the camera's follow list (flag 1, 0x0074644D, read at 0x007473A8).
pub const FLAG_FOLLOWED: usize = 1;

/// The reach of the end's safe place (the float at 0x00AE7308).
pub const END_SAFE_REACH: f32 = 5.0;

/// `CCCreature::AdjustControllerInteractionCount` (0x006A0E30): the count (absent is 1, 0x006BA3A4) up or down by one, written
/// whole (0x006A0E4D); the flag applied with whether the new count is above 0 (`SETG` at 0x006A0E53), and only where that
/// differs from the old count's (the JZ at 0x006A0E5D).
pub fn adjust_controller_interaction_count(world: &mut World, object: u32, up: bool) {
    let Some(o) = world.get_mut(object) else { return };
    let count = crate::ai::movement::interaction_count(o);
    let new = count + if up { 1 } else { -1 };
    o.state.insert(INTERACTION_COUNT, new);
    if (count > 0) != (new > 0) {
        crate::ai::movement::apply_controller_interaction(world, object, u8::from(new > 0));
    }
}

impl World {
    /// DeathblowStart's tail, its cast added (0x00746406-0x0074644D) and run (PlayAnimation's flag 5, 0x007A462F): the
    /// controller's count down, the time scale held and, with a placement, the camera following the attacker.
    pub fn deathblow_begun(&mut self, attacker: u32, placement: i32) {
        adjust_controller_interaction_count(self, attacker, false);
        self.interface.time_scale.acquire(attacker);
        if placement == 0 {
            return;
        }
        self.interface.camera_followed.push(attacker);
        if let Some(c) = self
            .get_mut(attacker)
            .and_then(|o| o.current.as_mut())
            .filter(|c| c.kind == DEATHBLOW)
        {
            if c.flags.len() <= FLAG_FOLLOWED {
                c.flags.resize(FLAG_FOLLOWED + 1, false);
            }
            c.flags[FLAG_FOLLOWED] = true;
        }
    }

    /// The cast's clip has run out (PlayAnimation 0x007A467E): the count given back.
    pub fn deathblow_cast_ended(&mut self, attacker: u32) {
        adjust_controller_interaction_count(self, attacker, true);
    }

    /// `Commands::DeathblowEnd` (0x00747360) for whatever ended the command: the follow and the time scale let go, the controller
    /// counted in again, and the safe place asked of the host's search ([`Functions::deathblow_safe_places`]). Nothing of it for
    /// an object that is no creature (its slot 0x10, `CALL EDX` at 0x00747398, null: the JZ at 0x0074739E straight to EndShared).
    pub(crate) fn deathblow_end(&mut self, attacker: u32, done: &CommandData) {
        if !self
            .get(attacker)
            .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature)
        {
            return;
        }
        if done.flags.get(FLAG_FOLLOWED).copied().unwrap_or(false) {
            self.interface.camera_followed.retain(|&c| c != attacker);
        }
        self.interface.time_scale.release(attacker);
        crate::ai::movement::set_controller_interaction_count(self, attacker, 1); // SetControllerInteractionCount 0x0069EBB0
        // The creature's vtable call after it in 0x00747360.
        self.end_manual_placement(attacker);
        // Then `SyncAlign::ReverseIfPositive` (0x007C1A30) on +0x744: a rate still running is turned to a reverse.
        crate::animation::sync_align::reverse_if_positive(self, attacker);
        if !self.deathblow_ends.contains(&attacker) {
            self.deathblow_ends.push(attacker);
        }
    }
}

/// The column `SyncAlign::SetDwarfOffsetFromTable` (0x007C1600) reads, hash 0xE639A8C5: "DwarfOffset" of the sync tables.
pub const COLUMN_DWARF_OFFSET: &str = "DwarfOffset";
/// The appearance row id (`+0x58` of the creature's appearance record, `+0x7B0`) whose creature takes a dwarf offset
/// (`CMP word ptr [ESI + 0x58], 0x3` at 0x007C1639).
pub const DWARF_APPEARANCE: i32 = 3;

/// What the host knows of a deathblow's two creatures that the script world may not hold, for [`deathblow_start`].
pub struct DeathblowHost<'a> {
    /// The gore option (`Stub::GetByte_0xC` of the client options +0x88, 0x00745FBF): the game's default is on.
    pub gore: bool,
    /// The (piercing, wield) of a creature whose weapons the script world does not hold.
    pub standin: Option<(i32, i32)>,
    /// The host's apr_base rows of the attacker and of the target, for a creature the world has none for.
    pub attacker_look: Option<i32>,
    pub target_look: Option<i32>,
    /// The target's playing animation (`GetPlayingAnimation` 0x006956B0).
    pub target_playing: Option<i32>,
    /// `rand()`, for the row among several.
    pub rand: &'a mut dyn FnMut() -> u32,
}

/// What [`deathblow_start`] did.
#[derive(Clone, Debug, PartialEq)]
pub enum DeathblowStarted {
    /// The attacker is no creature (its slot 0x10 null, `JZ` at 0x00745EA7) or no combat humanoid (`ForScript_IsHumanoid`
    /// 0x006A25A0, `JZ` at 0x00745EB6): nothing at all done.
    NotHumanoid,
    /// The main hand's class refused the blow (0x00745F3D), after the movement controller's state 0 (the host's) and the
    /// temporary trees taken off.
    Refused(crate::game::combat::attack::deathblow_start::DeathblowChoice),
    /// The blow is under way: its choice, the cast's animation row (107 for no row, 0x00746300, else the row's CastAnim,
    /// `GetDeathAnimation(row, 0, 1)` 0x005CA740 at 0x0074630F) and the cast's placement for a victim.
    Begun {
        choice: crate::game::combat::attack::deathblow_start::DeathblowChoice,
        cast: i32,
        placed: Option<crate::game::sync::Placement>,
    },
}

/// A creature's apr_base row: the world's, else the host's (a template with no Appearance field leaves the world's at 0).
fn appearance_of(world: &World, id: u32, look: Option<i32>) -> Option<i32> {
    world.get(id).map(|o| o.appearance).filter(|a| *a != 0).or(look)
}

/// `Commands::DeathblowStart` (0x00745E10) of `attacker`'s blow at `target` (the command's object 0), the script's type `kind`
/// (its int 0), up to the cast the host plays (`AddPlayAnimationSubAction` 0x007A5FC0) and what follows it
/// ([`World::deathblow_begun`]):
/// - an attacker that is no creature (its slot 0x10 null, `JZ` at 0x00745EA7) or no combat humanoid (0x00745EB6) starts
///   nothing;
/// - its temporary trees are taken off (`RemoveTemporaryAnimationTrees` 0x006B5D00 at 0x00745EF9), then the row, the placement
///   and the victim chosen ([`crate::game::combat::attack::deathblow_start::deathblow_choice`]); a refused one ends there;
/// - the record's dwarf offset back to 1.0 where it has one (0x0074618F), victim or not;
/// - with a victim: its death ([`Functions::deathblow_death`], 0x007461A6-0x00746234), and where its apr_base row names a sync
///   tree (`GetSyncTreeName` 0x006A51C0 at 0x0074625D) the attacker is lent it: sub-action 5 at the front (0x007462C7) applying it
///   first and temporary (int 1 = 1, flag 1, `ApplyAnimationTree(1, name, 1)`), the command's string 0 the name (0x007462DA);
///   then the pair bound and the cast placed ([`deathblow_bind`], 0x0074631D-0x007463D9).
pub fn deathblow_start(
    f: &mut Functions<'_>,
    attacker: u32,
    target: u32,
    kind: i32,
    host: DeathblowHost<'_>,
) -> DeathblowStarted {
    let creature = f
        .world
        .get(attacker)
        .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature);
    let attacker_apr = appearance_of(f.world, attacker, host.attacker_look);
    if !creature || !crate::game::combat::attack::deathblow_start::combat_humanoid_look(f, attacker_apr.unwrap_or(0)) {
        return DeathblowStarted::NotHumanoid;
    }
    f.world.remove_temporary_animation_trees(attacker);
    let choice = crate::game::combat::attack::deathblow_start::deathblow_choice(
        f,
        attacker,
        target,
        kind,
        host.gore,
        host.standin,
        host.target_look,
        host.target_playing,
        host.rand,
    );
    if choice.row == crate::game::combat::attack::deathblow_start::DEATHBLOW_REFUSED {
        return DeathblowStarted::Refused(choice);
    }
    // The record's dwarf offset: 1.0 (0x0074618F, the store of the float 1.0 at the record's +0x14).
    if let Some(r) = f
        .world
        .sync_aligns
        .get_mut(&attacker)
        .and_then(|s| s.record_mut_if_made())
    {
        r.dwarf_offset = 1.0;
    }
    let target_apr = choice.victim.and_then(|v| appearance_of(f.world, v, host.target_look));
    if let Some(victim) = choice.victim {
        f.deathblow_death(attacker, victim, choice.row, choice.placement);
        let tree = target_apr.and_then(|row| crate::game::effects::animation::get_sync_tree_name(f.data?, row));
        if let Some(tree) = tree {
            f.world
                .apply_animation_tree(attacker, crate::animation::trees::APPLY_FIRST, &tree, true);
            if let Some(c) = f
                .world
                .get_mut(attacker)
                .and_then(|o| o.current.as_mut())
                .filter(|c| c.kind == DEATHBLOW)
            {
                if c.strings.is_empty() {
                    c.strings.push(String::new());
                }
                c.strings[0] = tree;
            }
        }
    }
    let cast = if choice.row != 0 {
        crate::game::effects::death::get_death_animation(f.data, choice.row, false, true)
    } else {
        crate::game::performing::DEATHBLOW_DEFAULT_CAST
    };
    let placed = choice
        .victim
        .and_then(|v| deathblow_bind(f, attacker, v, choice.placement, attacker_apr, target_apr));
    DeathblowStarted::Begun { choice, cast, placed }
}

/// What `Commands::DeathblowStart` (0x00745E10) does for a blow with a victim after its row is chosen (0x0074631D-0x007463D9), the
/// attacker's half of the pair (the dwarf offset's reset before it is [`deathblow_start`]'s): the attacker bound to the
/// target (its +0x744, 0x0074635F); the cast's placement request (`DeathblowParams`, [`crate::game::sync::deathblow_request`]) and its
/// placement as `AddPlayAnimationSubAction` (0x007A5FC0) computes it for the cast (`ComputeClipPlacement` 0x007A5A30, at the
/// positions now); the dwarf offset from the table (`SetDwarfOffsetFromTable` 0x007C1600 with the request's table, else 0x76, the
/// target's appearance row and the attacker's id: set where the attacker's own appearance row is [`DWARF_APPEARANCE`] and the
/// row has a `DwarfOffset` above 1e-6); and the attacker's manual placement set (+0x420, 0x007463D9). `attacker_appearance` and
/// `target_appearance` are the two creatures' appearance row ids (`+0x7B0`, +0x58). Answers the cast's placement.
pub fn deathblow_bind(
    f: &mut Functions<'_>,
    attacker: u32,
    target: u32,
    placement: i32,
    attacker_appearance: Option<i32>,
    target_appearance: Option<i32>,
) -> Option<crate::game::sync::Placement> {
    f.world.sync_bind(attacker, target);
    let spaces = crate::game::combat::attack::reach::ranged_spaces(f, attacker, target);
    let request = crate::game::sync::deathblow_request(target, placement, target_appearance, spaces);
    let placed = f
        .data
        .and_then(|d| crate::game::sync::compute_clip_placement(f.world, d, attacker, &request));
    let table = if request.table == 0 {
        crate::game::sync::TABLE_DEATHBLOW_DEFAULT
    } else {
        request.table
    };
    let value = target_appearance
        .and_then(|row| f.data.and_then(|d| d.m2da_float(table, COLUMN_DWARF_OFFSET, row, "")))
        .unwrap_or(0.0);
    f.world
        .sync_align_mut(attacker)
        .set_dwarf_offset_from_table(attacker_appearance == Some(DWARF_APPEARANCE), value);
    if let Some(o) = f.world.get_mut(attacker) {
        o.state.insert(MANUAL_PLACEMENT, 1);
    }
    placed
}

impl Functions<'_> {
    /// The ended deathblows' safe places (0x00747403-0x00747459): GetSafeLocation within 5 m of each attacker, reachable 0, no
    /// creature check; a place found other than its own is where it is put. With no walk grid (the outer None) or nothing found
    /// it stays.
    pub fn deathblow_safe_places(&mut self) {
        // `EndManualPlacement`'s `SnapToGround(0)` (0x006BA870) comes before the safe place is looked for.
        self.snap_ended_placements();
        for attacker in std::mem::take(&mut self.world.deathblow_ends) {
            let Some(at) = self.world.get(attacker).map(|o| o.position) else {
                continue;
            };
            let probe = self.safe_probe(attacker, false);
            let Some(Some(found)) = self
                .data
                .and_then(|d| d.snap_location(at, END_SAFE_REACH, None, &probe))
            else {
                continue;
            };
            // SetPosition(found, 0): a place equal to its own changes nothing (0x0069555E).
            self.set_position(attacker, found, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::combat::attack::deathblow_start::script_placement;
    use crate::game::commands::{CLEARED, SUCCESSFUL};
    use crate::math::Vec2;
    use crate::math::Vec3;
    use crate::world::state::object::ObjectType;

    fn attacker(w: &mut World) -> u32 {
        let a = w.add(ObjectType::Creature, "attacker", "attacker", 0, Vec3::ZERO);
        w.get_mut(a).unwrap().current = Some(CommandData {
            kind: DEATHBLOW,
            ..CommandData::default()
        });
        a
    }

    /// The blow holds the world's time scale while it lasts, and lets it go however its command ends, a clear too
    /// (0x0074641C, 0x007473DE): a game speed event of the cast then slows the world, and the end gives full speed back.
    #[test]
    fn a_deathblow_holds_the_time_scale_until_its_command_ends_however_it_ends() {
        for status in [SUCCESSFUL, CLEARED] {
            let mut w = World::default();
            let a = attacker(&mut w);
            w.deathblow_begun(a, 0);
            w.interface.time_scale.animation_event("0.25", a);
            w.interface.time_scale.advance(1.0);
            assert!(w.interface.time_scale.current() < 1.0);
            let done = w.get_mut(a).unwrap().current.take().unwrap();
            w.command_ended(a, &done, status, false);
            assert_eq!(w.interface.time_scale.current(), 1.0, "status {status}");
            // Let go: a later game speed event of the attacker's is dropped.
            w.interface.time_scale.animation_event("0.25", a);
            assert_eq!(w.interface.time_scale.current(), 1.0);
        }
    }

    /// A blow at a large creature's spot has the camera follow its attacker until the command ends; one without a placement
    /// never does (0x00746440, 0x007473CA).
    #[test]
    fn the_camera_follows_a_placed_blow_until_its_end() {
        let mut w = World::default();
        let a = attacker(&mut w);
        let b = attacker(&mut w);
        w.deathblow_begun(a, 2);
        w.deathblow_begun(b, 0);
        assert_eq!(w.interface.camera_followed, [a]);
        for c in [a, b] {
            let done = w.get_mut(c).unwrap().current.take().unwrap();
            w.command_ended(c, &done, CLEARED, false);
        }
        assert!(w.interface.camera_followed.is_empty());
        assert_eq!(script_placement(19), 1);
        assert_eq!(script_placement(23), 5);
        assert_eq!(script_placement(5), 0);
    }

    /// While the cast plays no other creature's sweep meets the attacker, and after the command it is met again even where
    /// the clip was cut short (0x007A462F, 0x007473E7).
    #[test]
    fn the_attacker_is_out_of_the_others_way_only_while_the_blow_lasts() {
        let mut w = World::default();
        let a = attacker(&mut w);
        w.deathblow_begun(a, 0);
        assert!(w.get(a).unwrap().state[INTERACTION_COUNT] <= 0);
        let done = w.get_mut(a).unwrap().current.take().unwrap();
        w.command_ended(a, &done, CLEARED, false);
        assert_eq!(w.get(a).unwrap().state[INTERACTION_COUNT], 1);
    }

    /// The end's search (0x00747447): within 5 m of the attacker, as a standing creature's (no direction).
    struct Unsafe;

    impl crate::world::game::Data for Unsafe {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn snap_location(
            &self,
            at: Vec3,
            reach: f32,
            toward: Option<Vec2>,
            _: &crate::world::placement::SafeProbe,
        ) -> Option<Option<Vec3>> {
            assert_eq!((reach, toward), (END_SAFE_REACH, None));
            // Inside x < 1 is unsafe; elsewhere the place itself is.
            Some(Some(if at.x < 1.0 { Vec3::new(1.0, at.y, 0.0) } else { at }))
        }
    }

    /// However a blow ends, its attacker is left on a safe place: one standing where it is unsafe is put at the nearest safe
    /// place, one standing safely is not moved (0x00747447, 0x00747459).
    #[test]
    fn a_deathblow_leaves_its_attacker_on_a_safe_place() {
        let mut w = World::default();
        let a = attacker(&mut w);
        let b = attacker(&mut w);
        w.get_mut(b).unwrap().position = Vec3::new(3.0, 0.0, 0.0);
        for c in [a, b] {
            w.deathblow_begun(c, 0);
            let done = w.get_mut(c).unwrap().current.take().unwrap();
            w.command_ended(c, &done, CLEARED, false);
        }
        w.placed.clear();
        let mut f = Functions::new(&mut w);
        f.data = Some(&Unsafe);
        f.deathblow_safe_places();
        assert_eq!(w.get(a).unwrap().position, Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(w.get(b).unwrap().position, Vec3::new(3.0, 0.0, 0.0));
        assert_eq!(w.placed, [a]);
        assert!(w.deathblow_ends.is_empty());
    }

    /// Table 102 with one humanoid row (a blade, one weapon), apr_base's humanoid row 1, and anim_base row 99 of state 1.
    struct Rows;

    impl crate::world::game::Data for Rows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column, row) {
                (0, "State", 99) => return Some(1),
                (0, "State", 98) => return Some(2),
                _ => {}
            }
            let one = i32::from(matches!(column, "PiercingType" | "WeaponWield"));
            (table == crate::game::combat::attack::deathblow_start::TABLE_SYNC_DEATH && row == 1).then_some(one)
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            (table == crate::TABLE_APPEARANCE && column == "CombatModelTree" && row == 1)
                .then(|| "combat_humanoid".into())
        }
        fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
            (table == crate::game::combat::attack::deathblow_start::TABLE_SYNC_DEATH).then_some(2)
        }
    }

    /// `kind`'s choice against `target` busy with `busy` (a command and whether it is static), playing `playing`.
    fn choose(
        target_busy: Option<(i32, bool)>,
        kind: i32,
        playing: Option<i32>,
        no_target: bool,
    ) -> crate::game::combat::attack::deathblow_start::DeathblowChoice {
        let mut w = World::default();
        let a = attacker(&mut w);
        let t = w.add(ObjectType::Creature, "target", "target", 0, Vec3::new(1.0, 0.0, 0.0));
        w.get_mut(t).unwrap().appearance = 1;
        w.get_mut(t).unwrap().current = target_busy.map(|(kind, is_static)| CommandData {
            kind,
            is_static,
            ..CommandData::default()
        });
        let target = if no_target {
            crate::scripting::value::OBJECT_INVALID
        } else {
            t
        };
        let mut f = Functions::new(&mut w);
        f.data = Some(&Rows);
        crate::game::combat::attack::deathblow_start::deathblow_choice(
            &f,
            a,
            target,
            kind,
            true,
            Some((1, 1)),
            None,
            playing,
            &mut || 0,
        )
    }

    /// The automatic choice's guard (0x00745F54-0x00745F68, the disassembly): a target busy with a static command other than
    /// ExecuteEffect dies the plain death; one in ExecuteEffect (queued static) or a command that isn't static, or idle, gets the
    /// looked-up row. A script's row skips the guard (0x00745F00).
    #[test]
    fn only_a_static_command_other_than_execute_effect_gives_the_plain_death() {
        use crate::game::commands::{ATTACK, EXECUTE_EFFECT};
        let plain = choose(Some((ATTACK, true)), 0, None, false);
        assert_eq!((plain.row, plain.victim.is_some()), (0, true));
        for busy in [None, Some((EXECUTE_EFFECT, true)), Some((ATTACK, false))] {
            let c = choose(busy, 0, None, false);
            assert_eq!((c.row, c.victim.is_some()), (1, true), "{busy:?}");
        }
        assert_eq!(choose(Some((ATTACK, true)), 5, None, false).row, 5);
        // A playing animation of anim_base state 1 is the plain death too (0x00745F92).
        assert_eq!(choose(None, 0, Some(99), false).row, 0);
    }

    /// The guard's command is `GetCurrentCommand`'s (0x0073C5F0, called at 0x00745F5B): the one `CSCommandHandler::Start` filed
    /// in the record at +0x2DC (0x00742DCD), still there when its sub-actions are done and the step has not ended it. A static
    /// command that only waits in the queue (+0x2CC) is not it: the target gets the looked-up row.
    #[test]
    fn get_current_command_0x0073c5f0_is_the_begun_command_finished_or_not_and_never_a_queued_one() {
        use crate::game::commands::ATTACK;
        let with = |begun: bool, finished: bool| {
            let mut w = World::default();
            let a = attacker(&mut w);
            let t = w.add(ObjectType::Creature, "target", "target", 0, Vec3::new(1.0, 0.0, 0.0));
            let step = w.step;
            let o = w.get_mut(t).unwrap();
            o.appearance = 1;
            let command = CommandData {
                id: 7,
                kind: ATTACK,
                is_static: true,
                ..CommandData::default()
            };
            if begun {
                o.current = Some(command);
                if finished {
                    o.finished = Some((7, step));
                }
            } else {
                o.commands.push_back(command);
            }
            let mut f = Functions::new(&mut w);
            f.data = Some(&Rows);
            let c = crate::game::combat::attack::deathblow_start::deathblow_choice(
                &f,
                a,
                t,
                0,
                true,
                Some((1, 1)),
                None,
                None,
                &mut || 0,
            );
            (c.row, c.victim.is_some())
        };
        assert_eq!(with(true, false), (0, true));
        assert_eq!(with(true, true), (0, true));
        assert_eq!(with(false, false), (1, true));
    }

    /// The class test (0x00745F11-0x00745F3D) takes the main-hand item's `GetPiercingType` (0x007532A0), 0 for a base item
    /// with no PiercingType cell: the blow is refused (0x00746456) whatever weapon the host reports (`standin`), which is
    /// read for an empty hand alone; an empty hand takes the host's piercing.
    #[test]
    fn a_main_hand_of_piercing_type_zero_refuses_the_blow() {
        let held = |item: bool| {
            let mut w = World::default();
            let a = attacker(&mut w);
            if item {
                let sword = w.add(ObjectType::Item, "sword", "sword", 0, Vec3::ZERO);
                w.get_mut(sword).unwrap().item =
                    Some(crate::game::items::ItemData::of(&crate::game::items::ItemTemplate {
                        base_item: 3,
                        ..crate::game::items::ItemTemplate::default()
                    }));
                w.get_mut(a)
                    .unwrap()
                    .equipped
                    .insert(crate::game::items::SLOT_MAIN, sword);
            }
            let t = w.add(ObjectType::Creature, "target", "target", 0, Vec3::new(1.0, 0.0, 0.0));
            w.get_mut(t).unwrap().appearance = 1;
            let mut f = Functions::new(&mut w);
            f.data = Some(&Rows);
            crate::game::combat::attack::deathblow_start::deathblow_choice(
                &f,
                a,
                t,
                0,
                true,
                Some((1, 1)),
                None,
                None,
                &mut || 0,
            )
        };
        let refused = held(true);
        assert_eq!(
            (refused.row, refused.victim),
            (crate::game::combat::attack::deathblow_start::DEATHBLOW_REFUSED, None)
        );
        assert_eq!(held(false).row, 1);
    }

    /// Only a playing animation whose anim_base State (GetAnimState 0x005CA710) is 1 sends the automatic choice to the plain
    /// death (0x00745F8F): a State of 2, a row with no State (-1), or no animation playing gets the looked-up row.
    #[test]
    fn only_a_playing_animation_of_state_one_gives_the_plain_death() {
        let lying = choose(None, 0, Some(99), false);
        assert_eq!((lying.row, lying.victim.is_some()), (0, true));
        for playing in [Some(98), Some(97), None] {
            assert_eq!(choose(None, 0, playing, false).row, 1, "{playing:?}");
        }
        // A script's row skips the test (0x00745F00).
        assert_eq!(choose(None, 5, Some(99), false).row, 5);
    }

    /// With no target creature (none by that id, or the attacker itself: 0x00745EDB, 0x00745F4E) the row is looked up with
    /// everything of the target's 0 and played, and nobody is killed.
    #[test]
    fn a_blow_with_no_target_still_has_its_row_and_kills_nobody() {
        let c = choose(None, 0, None, true);
        assert_eq!((c.row, c.placement, c.victim), (1, 0, None));
    }

    /// `DeathblowStart` (0x00745E10, 0x0074631D-0x007463D9): the attacker is bound to its victim and its manual placement set (+0x420);
    /// a dwarf (appearance row 3) takes the `DwarfOffset` of table 0x76 at the target's row (`SetDwarfOffsetFromTable` 0x007C1600),
    /// another attacker's offset is left as it was (the reset to 1.0 is the start's, at 0x0074618F, before the binding).
    #[test]
    fn a_deathblow_binds_its_attacker_and_gives_a_dwarf_its_offset() {
        /// The target's appearance row, and the offset its row in the default table gives.
        const TARGET_ROW: i32 = DWARF_APPEARANCE + 1;
        /// Fixture: the offset the target's row gives.
        const OFFSET: f32 = 1.5;
        /// Fixture: how far along +x the target stands.
        const TARGET_X: f32 = 3.0;
        /// Fixture: the offset the record held before the blow.
        const HELD: f32 = 2.0;
        struct Dwarf;
        impl crate::world::game::Data for Dwarf {
            fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
                None
            }
            fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
                (table == crate::game::sync::TABLE_DEATHBLOW_DEFAULT
                    && column == COLUMN_DWARF_OFFSET
                    && row == TARGET_ROW)
                    .then_some(OFFSET)
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
        }
        for (attacker_row, offset) in [(DWARF_APPEARANCE, OFFSET), (TARGET_ROW, HELD)] {
            let mut w = World::default();
            let a = attacker(&mut w);
            let t = w.add(
                ObjectType::Creature,
                "target",
                "target",
                0,
                Vec3::new(TARGET_X, 0.0, 0.0),
            );
            w.sync_align_mut(a).set_dwarf_offset(HELD);
            let mut f = Functions::new(&mut w);
            f.data = Some(&Dwarf);
            deathblow_bind(&mut f, a, t, 0, Some(attacker_row), Some(TARGET_ROW));
            assert_eq!(w.sync_align(a).unwrap().bound, Some(t));
            assert_eq!(w.get(a).unwrap().state[MANUAL_PLACEMENT], 1);
            assert_eq!(
                w.sync_align(a).unwrap().record().unwrap().dwarf_offset,
                offset,
                "attacker row {attacker_row}"
            );
        }
    }

    /// The end gives the manual placement back: it is cleared and the attacker snapped to the ground before its safe place is looked for
    /// (`EndManualPlacement` 0x006BA870).
    #[test]
    fn the_end_clears_the_manual_placement_and_asks_for_the_snap() {
        let mut w = World::default();
        let a = attacker(&mut w);
        w.get_mut(a).unwrap().state.insert(MANUAL_PLACEMENT, 1);
        let done = w.get_mut(a).unwrap().current.take().unwrap();
        w.command_ended(a, &done, CLEARED, false);
        assert!(!w.get(a).unwrap().state.contains_key(MANUAL_PLACEMENT));
        assert_eq!(w.placement_snaps, [a]);
    }

    /// The cast's placement for a blow with a victim and no large creature's spot (0x007A6061): ComputeClipPlacement of the
    /// request, its share the request's slide share, the attacker turned to its victim and stood off from it on the line between.
    #[test]
    fn a_blow_with_a_victim_has_its_cast_placed_by_the_request() {
        let mut w = World::default();
        let a = attacker(&mut w);
        let t = w.add(ObjectType::Creature, "target", "target", 0, Vec3::new(10.0, 0.0, 0.0));
        let mut f = Functions::new(&mut w);
        f.data = Some(&Unsafe);
        let placed = deathblow_bind(&mut f, a, t, 0, None, None).expect("a placement");
        assert_eq!(placed.percentage, crate::game::sync::DEATHBLOW_SLIDE_SHARE);
        assert_eq!(placed.facing, Some(Vec3::new(10.0, 0.0, 0.0).to_angle()));
        let at = placed.position.expect("moved");
        assert_eq!(at.y, 0.0);
        assert!(at.x < 10.0);
    }

    /// The placement's object 0 is the request's target (SetObject(0, *param_7) at 0x007A60BD): the cast is placed against
    /// whichever victim the attacker is bound to, wherever it stands.
    #[test]
    fn the_casts_placement_is_against_the_bound_victim() {
        let mut w = World::default();
        let a = attacker(&mut w);
        let near = w.add(ObjectType::Creature, "near", "near", 0, Vec3::new(10.0, 0.0, 0.0));
        let t = w.add(ObjectType::Creature, "target", "target", 0, Vec3::new(0.0, 10.0, 0.0));
        let mut f = Functions::new(&mut w);
        f.data = Some(&Unsafe);
        let placed = deathblow_bind(&mut f, a, t, 0, None, None).expect("a placement");
        assert_eq!(w.sync_align(a).unwrap().bound, Some(t));
        assert_ne!(w.sync_align(a).unwrap().bound, Some(near));
        assert_eq!(placed.facing, Some(Vec3::new(0.0, 10.0, 0.0).to_angle()));
        let at = placed.position.expect("moved");
        assert_eq!(at.x, 0.0);
        assert!(at.y < 10.0);
    }

    /// The cast's flag 5 (0x007463E7) with int 6 unset: the count is down by one while it plays and back up by one once the clip
    /// has run out, before and whether or not the command has ended.
    #[test]
    fn the_cast_takes_the_count_down_while_it_plays_and_gives_it_back() {
        let mut w = World::default();
        let a = attacker(&mut w);
        w.get_mut(a).unwrap().state.insert(INTERACTION_COUNT, 2);
        w.deathblow_begun(a, 0);
        assert_eq!(w.get(a).unwrap().state[INTERACTION_COUNT], 1);
        w.deathblow_cast_ended(a);
        assert_eq!(w.get(a).unwrap().state[INTERACTION_COUNT], 2);
        assert!(w.get(a).unwrap().current.is_some());
    }

    /// Without the manual placement set the end clears nothing and asks for no snap (EndManualPlacement's test of +0x420).
    #[test]
    fn the_end_asks_no_snap_where_no_manual_placement_was_set() {
        let mut w = World::default();
        let a = attacker(&mut w);
        let done = w.get_mut(a).unwrap().current.take().unwrap();
        w.command_ended(a, &done, SUCCESSFUL, false);
        assert!(w.placement_snaps.is_empty());
        assert!(w.deathblow_ends.contains(&a));
    }

    /// The count is set to 1, not counted up by one: a count of 3 before the end is 1 after it (0x007473E7).
    #[test]
    fn the_end_sets_the_interaction_count_to_exactly_one() {
        let mut w = World::default();
        let a = attacker(&mut w);
        w.get_mut(a).unwrap().state.insert(INTERACTION_COUNT, 3);
        let done = w.get_mut(a).unwrap().current.take().unwrap();
        w.command_ended(a, &done, CLEARED, false);
        assert_eq!(w.get(a).unwrap().state[INTERACTION_COUNT], 1);
    }

    /// Without flag 1 the end leaves the follow list as it is (JZ 0x007473CF), even where the attacker is on it.
    #[test]
    fn without_flag_one_the_follow_list_is_left_as_it_is() {
        let mut w = World::default();
        let a = attacker(&mut w);
        w.interface.camera_followed.push(a);
        let done = w.get_mut(a).unwrap().current.take().unwrap();
        assert!(!done.flags.get(FLAG_FOLLOWED).copied().unwrap_or(false));
        w.command_ended(a, &done, CLEARED, false);
        assert_eq!(w.interface.camera_followed, [a]);
    }

    /// With flag 1 every entry of the attacker is taken off the follow list, another creature's kept (SetObjectFollowed(id, 0)).
    #[test]
    fn with_flag_one_every_entry_of_the_attacker_leaves_the_follow_list() {
        let mut w = World::default();
        let a = attacker(&mut w);
        let other = attacker(&mut w);
        w.deathblow_begun(a, 1);
        w.interface.camera_followed.extend([other, a]);
        let done = w.get_mut(a).unwrap().current.take().unwrap();
        w.command_ended(a, &done, SUCCESSFUL, false);
        assert_eq!(w.interface.camera_followed, [other]);
    }

    /// A sync rate still running is turned to the reverse (ReverseIfPositive at 0x007473FE); one already reversing is kept.
    #[test]
    fn the_end_turns_a_running_sync_rate_to_a_reverse() {
        use crate::animation::sync_align::REVERSE_RATE;
        for (before, after) in [(1.0, REVERSE_RATE), (-2.0, -2.0)] {
            let mut w = World::default();
            let a = attacker(&mut w);
            let t = w.add(ObjectType::Creature, "target", "target", 0, Vec3::new(1.0, 0.0, 0.0));
            let r = w.sync_align_mut(a).record_mut();
            r.creature = Some(t);
            r.a = Some(1);
            r.b = Some(2);
            r.rate = before;
            let done = w.get_mut(a).unwrap().current.take().unwrap();
            w.command_ended(a, &done, CLEARED, false);
            assert_eq!(w.sync_align(a).unwrap().record().unwrap().rate, after, "rate {before}");
        }
    }

    /// An object that is no creature (slot 0x10 null, 0x0074739E) gets nothing of the end: its hold of the time scale, its
    /// follow, its count and its manual placement stay, and no safe place is asked; EndShared still keeps the command.
    #[test]
    fn a_non_creature_gets_only_the_shared_end() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "chest", "chest", 0, Vec3::ZERO);
        let mut done = CommandData {
            kind: DEATHBLOW,
            ..CommandData::default()
        };
        done.flags.resize(FLAG_FOLLOWED + 1, false);
        done.flags[FLAG_FOLLOWED] = true;
        w.interface.time_scale.acquire(p);
        w.interface.time_scale.animation_event("0.25", p);
        w.interface.time_scale.advance(1.0);
        let slowed = w.interface.time_scale.current();
        assert!(slowed < 1.0);
        w.interface.camera_followed.push(p);
        let o = w.get_mut(p).unwrap();
        o.state.insert(INTERACTION_COUNT, 3);
        o.state.insert(MANUAL_PLACEMENT, 1);
        w.command_ended(p, &done, CLEARED, false);
        assert_eq!(w.interface.time_scale.current(), slowed);
        assert_eq!(w.interface.camera_followed, [p]);
        let o = w.get(p).unwrap();
        assert_eq!(o.state[INTERACTION_COUNT], 3);
        assert_eq!(o.state[MANUAL_PLACEMENT], 1);
        assert!(w.deathblow_ends.is_empty());
        assert!(w.placement_snaps.is_empty());
        assert_eq!(o.previous.as_ref().map(|c| c.kind), Some(DEATHBLOW));
        assert!(w.commands_ended.contains(&p));
    }

    /// EndShared (0x00746900) follows the deathblow's own end for a creature: the command kept as the previous one and the end
    /// recorded.
    #[test]
    fn a_creatures_deathblow_end_chains_to_the_shared_end() {
        let mut w = World::default();
        let a = attacker(&mut w);
        let done = w.get_mut(a).unwrap().current.take().unwrap();
        w.command_ended(a, &done, SUCCESSFUL, false);
        assert_eq!(w.get(a).unwrap().previous.as_ref().map(|c| c.kind), Some(DEATHBLOW));
        assert!(w.commands_ended.contains(&a));
    }

    /// Fixture: a combat-humanoid apr_base row.
    const HUMAN: i32 = 1;
    /// Fixture: an apr_base row that is no combat humanoid.
    const BEAST: i32 = 2;
    /// Fixture: a target's apr_base row whose `OverrideTree` names a sync tree.
    const OGRE: i32 = 5;
    /// Fixture: a target's apr_base row whose `OverrideTree` is empty.
    const PLAIN: i32 = 6;
    /// Fixture: the sync tree `OGRE` names.
    const OGRE_TREE: &str = "ogre_sync";
    /// Fixture: a script's deathblow type with no spot.
    const SCRIPT_ROW: i32 = 5;
    /// Fixture: a script's type at a large creature's spot (the first positional row, spot 1).
    const SPOT_ROW: i32 = 19;
    /// Fixture: `SPOT_ROW`'s CastAnim in table 102.
    const SPOT_CAST: i32 = 400;
    /// Fixture: a main hand of a blade, one weapon (PiercingType 1, WeaponWield 1).
    const BLADE: (i32, i32) = (1, 1);
    /// Fixture: a main hand of a PiercingType neither 1 nor 2.
    const NO_CLASS: (i32, i32) = (3, 1);

    /// Fixture: the `DwarfOffset` of `OGRE`'s row in the default table (0x76).
    const DEFAULT_OFFSET: f32 = 1.5;
    /// Fixture: a script's type at a large creature's second spot.
    const SECOND_SPOT_ROW: i32 = 20;
    /// The second spot's table (2 + 0x75, 0x00746375).
    const SECOND_SPOT_TABLE: i32 = 2 + crate::game::sync::TABLE_LARGE_CREATURES_BASE;
    /// Fixture: the `DwarfOffset` of `OGRE`'s row in the second spot's table.
    const SPOT_OFFSET: f32 = 1.75;

    /// The `DwarfOffset` of `OGRE`'s row in tables 0x76 and 0x77; apr_base rows `HUMAN` and `DWARF_APPEARANCE` combat humanoids,
    /// `BEAST` not; `OverrideTree` of `OGRE` and `PLAIN`; table 102's CastAnim of `SPOT_ROW`.
    struct Kit;

    impl crate::world::game::Data for Kit {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            (table == crate::game::combat::attack::deathblow_start::TABLE_SYNC_DEATH
                && column == "CastAnim"
                && row == SPOT_ROW)
                .then_some(SPOT_CAST)
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            if column != COLUMN_DWARF_OFFSET || row != OGRE {
                return None;
            }
            match table {
                crate::game::sync::TABLE_DEATHBLOW_DEFAULT => Some(DEFAULT_OFFSET),
                SECOND_SPOT_TABLE => Some(SPOT_OFFSET),
                _ => None,
            }
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            if table != crate::TABLE_APPEARANCE {
                return None;
            }
            match (column, row) {
                ("CombatModelTree", HUMAN | DWARF_APPEARANCE) => Some("combat_humanoid".into()),
                ("CombatModelTree", BEAST) => Some("combat_beast".into()),
                ("OverrideTree", OGRE) => Some(OGRE_TREE.into()),
                ("OverrideTree", PLAIN) => Some(String::new()),
                _ => None,
            }
        }
    }

    /// An attacker of apr_base row `row` under a deathblow command, and a creature target of row `target_row`.
    fn pair(w: &mut World, row: i32, target_row: i32) -> (u32, u32) {
        let a = attacker(w);
        w.get_mut(a).unwrap().appearance = row;
        let t = w.add(ObjectType::Creature, "target", "target", 0, Vec3::new(3.0, 0.0, 0.0));
        w.get_mut(t).unwrap().appearance = target_row;
        (a, t)
    }

    /// `deathblow_start` over [`Kit`] with a main hand of `hand`.
    fn start(w: &mut World, a: u32, t: u32, kind: i32, hand: (i32, i32)) -> DeathblowStarted {
        let mut f = Functions::new(w);
        f.data = Some(&Kit);
        let mut rand = || 0;
        let host = DeathblowHost {
            gore: true,
            standin: Some(hand),
            attacker_look: None,
            target_look: None,
            target_playing: None,
            rand: &mut rand,
        };
        deathblow_start(&mut f, a, t, kind, host)
    }

    /// The death effects `t` holds.
    fn deaths(w: &World, t: u32) -> Vec<crate::game::effects::EffectData> {
        w.get(t)
            .unwrap()
            .effects
            .iter()
            .filter(|e| e.duration_type == crate::game::effects::DURATION_DEATH)
            .cloned()
            .collect()
    }

    /// The choice, the cast and the placement of a begun blow.
    fn begun(
        s: DeathblowStarted,
    ) -> (
        crate::game::combat::attack::deathblow_start::DeathblowChoice,
        i32,
        Option<crate::game::sync::Placement>,
    ) {
        match s {
            DeathblowStarted::Begun { choice, cast, placed } => (choice, cast, placed),
            other => panic!("not begun: {other:?}"),
        }
    }

    /// `Commands::DeathblowStart` (0x00745E10): an attacker that is no combat humanoid (`ForScript_IsHumanoid` 0x006A25A0, `JZ` at
    /// 0x00745EB6) starts nothing, a script's row too: its temporary trees stay, no tree is asked, nobody dies or is bound.
    #[test]
    fn deathblow_start_0x00745e10_starts_nothing_for_an_attacker_that_is_no_humanoid() {
        let mut w = World::default();
        let (a, t) = pair(&mut w, BEAST, OGRE);
        w.get_mut(a).unwrap().creature.temporary_trees = vec!["old".into()];
        assert_eq!(start(&mut w, a, t, SCRIPT_ROW, BLADE), DeathblowStarted::NotHumanoid);
        let o = w.get(a).unwrap();
        assert_eq!(o.creature.temporary_trees, ["old"]);
        assert!(o.creature.tree_orders.is_empty());
        assert!(deaths(&w, t).is_empty());
        assert!(w.sync_align(a).is_none_or(|s| s.bound.is_none()));
    }

    /// `Commands::DeathblowStart` (0x00745E10): a humanoid attacker's temporary trees are taken off before the weapon's test
    /// (`RemoveTemporaryAnimationTrees` 0x006B5D00 at 0x00745EF9: each `ApplyAnimationTree(2, name, 0)` in the list's order, the
    /// list then empty), a blow the test refuses too.
    #[test]
    fn deathblow_start_0x00745e10_takes_off_the_temporary_trees_first() {
        let mut w = World::default();
        let (a, t) = pair(&mut w, HUMAN, PLAIN);
        w.get_mut(a).unwrap().creature.temporary_trees = vec!["first".into(), "second".into()];
        assert!(matches!(start(&mut w, a, t, 0, NO_CLASS), DeathblowStarted::Refused(_)));
        let o = w.get(a).unwrap();
        let remove = |name: &str| crate::world::properties::TreeOrder::Apply {
            kind: crate::animation::trees::REMOVE,
            name: name.into(),
        };
        assert_eq!(o.creature.tree_orders, [remove("first"), remove("second")]);
        assert!(o.creature.temporary_trees.is_empty());
    }

    /// `CCCreature::ApplyAnimationTree` (0x006B5B30): with its flag a kind 0 or 1 name is kept in the temporary list
    /// (`FUN_0054b380`); a kind 2, a call without the flag, or an empty name (0x006B5B3E: nothing at all) keeps none.
    #[test]
    fn apply_animation_tree_0x006b5b30_keeps_only_flagged_adds_as_temporary() {
        use crate::animation::trees::{APPLY, APPLY_FIRST, REMOVE};
        let mut w = World::default();
        let a = attacker(&mut w);
        w.apply_animation_tree(a, APPLY, "zero", true);
        w.apply_animation_tree(a, APPLY_FIRST, "one", true);
        w.apply_animation_tree(a, REMOVE, "two", true);
        w.apply_animation_tree(a, APPLY_FIRST, "plain", false);
        w.apply_animation_tree(a, APPLY_FIRST, "", true);
        let o = w.get(a).unwrap();
        assert_eq!(o.creature.temporary_trees, ["zero", "one"]);
        assert_eq!(o.creature.tree_orders.len(), 4);
    }

    /// `Commands::DeathblowStart` (0x00745E10): an attacker that is no creature (its slot 0x10 null, `JZ` at 0x00745EA7) starts
    /// nothing, whatever its appearance row: no tree removed or asked, nobody dies or is bound.
    #[test]
    fn deathblow_start_0x00745e10_starts_nothing_for_an_attacker_that_is_no_creature() {
        let mut w = World::default();
        let a = w.add(ObjectType::Placeable, "chest", "chest", 0, Vec3::ZERO);
        let o = w.get_mut(a).unwrap();
        o.appearance = HUMAN;
        o.current = Some(CommandData {
            kind: DEATHBLOW,
            ..CommandData::default()
        });
        o.creature.temporary_trees = vec!["old".into()];
        let t = w.add(ObjectType::Creature, "target", "target", 0, Vec3::new(3.0, 0.0, 0.0));
        w.get_mut(t).unwrap().appearance = OGRE;
        assert_eq!(start(&mut w, a, t, SCRIPT_ROW, BLADE), DeathblowStarted::NotHumanoid);
        let o = w.get(a).unwrap();
        assert_eq!(o.creature.temporary_trees, ["old"]);
        assert!(o.creature.tree_orders.is_empty());
        assert!(deaths(&w, t).is_empty());
        assert!(w.sync_align(a).is_none_or(|s| s.bound.is_none()));
    }

    /// `Commands::DeathblowStart` (0x00745E10): a script's type is the row itself, with no weapon test (`JNZ` at 0x00745F00
    /// past 0x00745F3D); types 19 to 23 give placement type - 18 (0x00746180-0x0074618B), any other 0.
    #[test]
    fn deathblow_start_0x00745e10_takes_a_scripts_type_as_the_row_without_the_weapon_test() {
        for (kind, placement) in [(SCRIPT_ROW, 0), (18, 0), (19, 1), (23, 5), (24, 0)] {
            let mut w = World::default();
            let (a, t) = pair(&mut w, HUMAN, PLAIN);
            let (choice, ..) = begun(start(&mut w, a, t, kind, NO_CLASS));
            assert_eq!(
                (choice.row, choice.placement, choice.victim),
                (kind, placement, Some(t)),
                "kind {kind}"
            );
        }
    }

    /// `Commands::DeathblowStart` (0x00745E10): a target that is the attacker itself is no victim (`CMP ESI, EAX` at
    /// 0x00745EDB): nobody dies, nothing is bound, and the cast is still played.
    #[test]
    fn deathblow_start_0x00745e10_has_no_victim_when_the_target_is_the_attacker() {
        let mut w = World::default();
        let (a, _) = pair(&mut w, HUMAN, PLAIN);
        let (choice, cast, placed) = begun(start(&mut w, a, a, SPOT_ROW, BLADE));
        assert_eq!((choice.victim, cast, placed), (None, SPOT_CAST, None));
        assert!(deaths(&w, a).is_empty());
        assert!(w.sync_align(a).is_none_or(|s| s.bound.is_none()));
    }

    /// `Commands::DeathblowStart` (0x00745E10): an automatic blow whose main hand's PiercingType is neither 1 nor 2 (0x00745F3D)
    /// is refused: no death, no tree lent, no binding.
    #[test]
    fn deathblow_start_0x00745e10_refuses_a_main_hand_of_no_class() {
        let mut w = World::default();
        let (a, t) = pair(&mut w, HUMAN, OGRE);
        let refused = start(&mut w, a, t, 0, NO_CLASS);
        assert!(
            matches!(refused, DeathblowStarted::Refused(c) if c.row == crate::game::combat::attack::deathblow_start::DEATHBLOW_REFUSED)
        );
        assert!(deaths(&w, t).is_empty());
        assert!(w.get(a).unwrap().creature.tree_orders.is_empty());
        assert!(w.sync_align(a).is_none_or(|s| s.bound.is_none()));
    }

    /// `Commands::DeathblowStart` (0x00745E10): the sync record's dwarf offset is put back to 1.0 (0x0074618F) for every blow
    /// that is not refused, one with no victim too; a refused blow leaves it.
    #[test]
    fn deathblow_start_0x00745e10_puts_the_dwarf_offset_back_victim_or_not() {
        /// Fixture: the offset the record held before the blow.
        const HELD: f32 = 2.0;
        let offset = |w: &World, a: u32| w.sync_align(a).unwrap().record().unwrap().dwarf_offset;
        let mut w = World::default();
        let (a, t) = pair(&mut w, HUMAN, PLAIN);
        w.sync_align_mut(a).set_dwarf_offset(HELD);
        start(&mut w, a, t, 0, NO_CLASS);
        assert_eq!(offset(&w, a), HELD);
        begun(start(
            &mut w,
            a,
            crate::scripting::value::OBJECT_INVALID,
            SCRIPT_ROW,
            BLADE,
        ));
        assert_eq!(offset(&w, a), 1.0);
    }

    /// `Commands::DeathblowStart` (0x00745E10, 0x007461A6-0x00746234): the victim's death effect is of duration type 6, the
    /// attacker its creator, its ints the row and 1, or 1 and 0 with no row.
    #[test]
    fn deathblow_start_0x00745e10_kills_with_the_row_or_the_plain_death() {
        for (kind, ints) in [(SCRIPT_ROW, vec![SCRIPT_ROW, 1]), (0, vec![1, 0])] {
            let mut w = World::default();
            let (a, t) = pair(&mut w, HUMAN, PLAIN);
            let (choice, ..) = begun(start(&mut w, a, t, kind, BLADE));
            assert_eq!(choice.victim, Some(t));
            let d = deaths(&w, t);
            assert_eq!(d.len(), 1, "kind {kind}");
            assert_eq!((d[0].creator, d[0].ints.clone()), (a, ints), "kind {kind}");
        }
    }

    /// `Commands::DeathblowStart` (0x00745E10): a blow at a large creature's spot (placement not 0, 0x0074621D) sets the death
    /// effect's engine int 3 to 1 (0x0074622B) before it is added; a sync row with no spot leaves it unset.
    #[test]
    fn deathblow_start_0x00745e10_marks_a_placed_kill_unsync() {
        for (kind, set) in [(SPOT_ROW, true), (SCRIPT_ROW, false)] {
            let mut w = World::default();
            let (a, t) = pair(&mut w, HUMAN, PLAIN);
            let (choice, ..) = begun(start(&mut w, a, t, kind, BLADE));
            assert_eq!(choice.placement != 0, set);
            let d = deaths(&w, t);
            assert_eq!(d[0].engine.ints.get(3) == Some(&1), set, "kind {kind}");
            assert_eq!(
                crate::game::effects::death::death_shown(&w, t).map(|s| s.1),
                Some(!set),
                "kind {kind}"
            );
        }
    }

    /// `Commands::DeathblowStart` (0x00745E10): a victim whose apr_base `OverrideTree` names a tree (`GetSyncTreeName` 0x006A51C0 at
    /// 0x0074625D) lends it to the attacker, applied first and temporary (sub-action 5, `ApplyAnimationTree(1, name, 1)`), and
    /// the command's string 0 is the name (0x007462DA); an empty `OverrideTree` lends nothing.
    #[test]
    fn deathblow_start_0x00745e10_lends_the_victims_sync_tree() {
        let mut w = World::default();
        let (a, t) = pair(&mut w, HUMAN, OGRE);
        begun(start(&mut w, a, t, SCRIPT_ROW, BLADE));
        let o = w.get(a).unwrap();
        let lent = crate::world::properties::TreeOrder::Apply {
            kind: crate::animation::trees::APPLY_FIRST,
            name: OGRE_TREE.into(),
        };
        assert_eq!(o.creature.tree_orders, [lent]);
        assert_eq!(o.creature.temporary_trees, [OGRE_TREE]);
        assert_eq!(o.current.as_ref().unwrap().strings, [OGRE_TREE]);
        let mut w = World::default();
        let (a, t) = pair(&mut w, HUMAN, PLAIN);
        begun(start(&mut w, a, t, SCRIPT_ROW, BLADE));
        let o = w.get(a).unwrap();
        assert!(o.creature.tree_orders.is_empty() && o.creature.temporary_trees.is_empty());
        assert!(o.current.as_ref().unwrap().strings.is_empty());
    }

    /// The lent tree is taken off by the next blow's start: `RemoveTemporaryAnimationTrees` (0x006B5D00) removes what
    /// `ApplyAnimationTree`'s flag kept, before the next victim's tree is lent.
    #[test]
    fn a_lent_sync_tree_is_taken_off_by_the_next_blow() {
        let mut w = World::default();
        let (a, t) = pair(&mut w, HUMAN, OGRE);
        begun(start(&mut w, a, t, SCRIPT_ROW, BLADE));
        w.get_mut(a).unwrap().creature.tree_orders.clear();
        let other = w.add(ObjectType::Creature, "other", "other", 0, Vec3::new(0.0, 3.0, 0.0));
        w.get_mut(other).unwrap().appearance = PLAIN;
        begun(start(&mut w, a, other, SCRIPT_ROW, BLADE));
        let o = w.get(a).unwrap();
        let removed = crate::world::properties::TreeOrder::Apply {
            kind: crate::animation::trees::REMOVE,
            name: OGRE_TREE.into(),
        };
        assert_eq!(o.creature.tree_orders, [removed]);
        assert!(o.creature.temporary_trees.is_empty());
    }

    /// `Commands::DeathblowStart` (0x00745E10): with no victim (no target creature, or a target already under a death effect)
    /// nobody dies, no tree is lent and nothing is bound or placed; the cast is played all the same.
    #[test]
    fn deathblow_start_0x00745e10_with_no_victim_kills_lends_and_binds_nothing() {
        let mut w = World::default();
        let (a, t) = pair(&mut w, HUMAN, OGRE);
        let (choice, cast, placed) = begun(start(
            &mut w,
            a,
            crate::scripting::value::OBJECT_INVALID,
            SPOT_ROW,
            BLADE,
        ));
        assert_eq!((choice.victim, cast, placed), (None, SPOT_CAST, None));
        assert!(w.get(a).unwrap().creature.tree_orders.is_empty());
        assert!(w.sync_align(a).is_none_or(|s| s.bound.is_none()));
        // A target already dying: the automatic choice finds it under its death effect and kills it no more.
        let mut f = Functions::new(&mut w);
        f.data = Some(&Kit);
        f.deathblow_death(a, t, 0, 0);
        let (choice, ..) = begun(start(&mut w, a, t, 0, BLADE));
        assert_eq!(choice.victim, None);
        assert_eq!(deaths(&w, t).len(), 1);
        assert!(w.get(a).unwrap().creature.tree_orders.is_empty());
    }

    /// `Commands::DeathblowStart` (0x00745E10): the cast is animation 107 for row 0 (0x00746300), else the row's CastAnim
    /// (`GetDeathAnimation(row, 0, 1)` 0x005CA740 at 0x0074630F).
    #[test]
    fn deathblow_start_0x00745e10_casts_107_or_the_rows_cast_anim() {
        let mut w = World::default();
        let (a, t) = pair(&mut w, HUMAN, PLAIN);
        let (_, cast, _) = begun(start(&mut w, a, t, 0, BLADE));
        assert_eq!(cast, crate::game::performing::DEATHBLOW_DEFAULT_CAST);
        let mut w = World::default();
        let (a, t) = pair(&mut w, HUMAN, PLAIN);
        let (_, cast, _) = begun(start(&mut w, a, t, SPOT_ROW, BLADE));
        assert_eq!(cast, SPOT_CAST);
    }

    /// `Commands::DeathblowStart` (0x00745E10): with a victim the attacker is bound to it (+0x744, 0x0074635F) and its manual
    /// placement set (+0x420, 0x007463D9).
    #[test]
    fn deathblow_start_0x00745e10_binds_the_attacker_to_its_victim() {
        let mut w = World::default();
        let (a, t) = pair(&mut w, HUMAN, PLAIN);
        begun(start(&mut w, a, t, SCRIPT_ROW, BLADE));
        assert_eq!(w.sync_align(a).unwrap().bound, Some(t));
        assert_eq!(w.get(a).unwrap().state[MANUAL_PLACEMENT], 1);
    }

    /// `Commands::DeathblowStart` (0x00745E10): with a victim, a dwarf attacker (appearance row 3) takes the `DwarfOffset` of the
    /// victim's row (`SetDwarfOffsetFromTable` 0x007C1600 at 0x007463D4) from the request's table (the spot's, placement + 0x75),
    /// or table 0x76 where the request names none (0x007463AB); a row with no offset, or an attacker that is no dwarf, keeps the
    /// 1.0 the start set (0x0074618F).
    #[test]
    fn deathblow_start_0x00745e10_gives_a_dwarf_the_offset_of_the_victims_row() {
        /// Fixture: the offset the record held before the blow.
        const HELD: f32 = 2.0;
        for (attacker_row, target_row, kind, offset) in [
            (DWARF_APPEARANCE, OGRE, SCRIPT_ROW, DEFAULT_OFFSET),
            (DWARF_APPEARANCE, OGRE, SECOND_SPOT_ROW, SPOT_OFFSET),
            (DWARF_APPEARANCE, PLAIN, SCRIPT_ROW, 1.0),
            (HUMAN, OGRE, SCRIPT_ROW, 1.0),
        ] {
            let mut w = World::default();
            let (a, t) = pair(&mut w, attacker_row, target_row);
            w.sync_align_mut(a).set_dwarf_offset(HELD);
            begun(start(&mut w, a, t, kind, BLADE));
            assert_eq!(
                w.sync_align(a).unwrap().record().unwrap().dwarf_offset,
                offset,
                "attacker {attacker_row}, target {target_row}, kind {kind}"
            );
        }
    }

    /// `DeathblowParams` as `DeathblowStart` fills them (0x00746325-0x0074639D): with no spot, float 2 the negated sum of both
    /// spaces and 1.2 and the share 0.15; at a spot with a target appearance, the table spot + 0x75 at the target's row; at a spot
    /// with none, neither.
    #[test]
    fn deathblow_request_0x00745e10_stands_off_or_names_the_spots_table() {
        use crate::game::sync::{
            DEATHBLOW_SLIDE_SHARE, DEATHBLOW_STAND_OFF, TABLE_LARGE_CREATURES_BASE, deathblow_request,
        };
        let off = deathblow_request(7, 0, Some(PLAIN), 0.8);
        assert_eq!((off.partner, off.initiator, off.table), (7, true, 0));
        assert_eq!(
            (off.float2, off.percentage),
            (-(0.8 + DEATHBLOW_STAND_OFF), DEATHBLOW_SLIDE_SHARE)
        );
        let spot = deathblow_request(7, 2, Some(PLAIN), 0.8);
        assert_eq!(
            (spot.table, spot.row, spot.float2),
            (2 + TABLE_LARGE_CREATURES_BASE, PLAIN, 0.0)
        );
        let none = deathblow_request(7, 2, None, 0.8);
        assert_eq!((none.table, none.float2), (0, 0.0));
    }

    /// The tail after the cast is added (0x00746421-0x0074644D): only a blow with a placement puts the attacker on the camera's
    /// follow list and sets the command's flag 1, which the end reads.
    #[test]
    fn deathblow_begun_0x00745e10_sets_flag_1_only_with_a_placement() {
        let mut w = World::default();
        let a = attacker(&mut w);
        let b = attacker(&mut w);
        w.deathblow_begun(a, 2);
        w.deathblow_begun(b, 0);
        let flag = |w: &World, c: u32| {
            w.get(c)
                .unwrap()
                .current
                .as_ref()
                .unwrap()
                .flags
                .get(FLAG_FOLLOWED)
                .copied()
                .unwrap_or(false)
        };
        assert!(flag(&w, a));
        assert!(!flag(&w, b));
    }
}
