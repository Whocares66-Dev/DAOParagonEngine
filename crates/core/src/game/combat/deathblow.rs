//! What a deathblow holds while it lasts and gives back at its end: the game's time scale, the explore camera's follow, the
//! attacker's movement controller and its place. The row and the kill are the start's other half (`deathblow_choice`,
//! `Functions::deathblow_death`); the command's start that calls them and plays the cast is the command step's
//! (`carry_out/step/deathblow.rs`).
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

use crate::ai::movement;
use crate::animation::sync_align;
use crate::game::Game;
use crate::game::combat::attack::reach;
use crate::game::commands::{CommandData, DEATHBLOW};
use crate::game::effects::death;
use crate::game::effects::sync_pair;
use crate::game::sync;
use crate::scripting::delivery::through_functions;
use crate::world::World;
use crate::world::game::Data;

/// The command's flag that says the blow put its attacker on the camera's follow list (flag 1, 0x0074644D, read at 0x007473A8).
pub const FLAG_FOLLOWED: usize = 1;

/// The reach of the end's safe place (the float at 0x00AE7308).
pub const END_SAFE_REACH: f32 = 5.0;

/// `CCCreature::AdjustControllerInteractionCount` (0x006A0E30): the count (absent is 1, 0x006BA3A4) up or down by one, written
/// whole (0x006A0E4D); the flag applied with whether the new count is above 0 (`SETG` at 0x006A0E53), and only where that
/// differs from the old count's (the JZ at 0x006A0E5D). Nothing for an object that is no creature: its callers reach it
/// through the object's creature cast (slot 0x10, `CSSubActionHandler::PlayAnimation` 0x007A4390 before each call).
pub fn adjust_controller_interaction_count(world: &mut World, object: u32, up: bool) {
    let Some(c) = world.creature_mut(object) else { return };
    let count = c.controller.interaction_count;
    let new = count + if up { 1 } else { -1 };
    c.controller.interaction_count = new;
    if (count > 0) != (new > 0) {
        movement::apply_controller_interaction(world, object, u8::from(new > 0));
    }
}

impl World {
    /// DeathblowStart's tail, its cast added (0x00746406-0x0074644D): the time scale held and, with a placement, the
    /// camera following the attacker. The controller's count is the cast's play's (its flag 5,
    /// `carry_out/step/play_animation.rs`).
    pub fn deathblow_begun(&mut self, attacker: u32, placement: i32) {
        self.interface_mut().time_scale.acquire(attacker);
        if placement == 0 {
            return;
        }
        self.interface_mut().camera_followed.push(attacker);
        if let Some(c) = self
            .orders_mut(attacker)
            .and_then(|o| o.current.as_mut())
            .filter(|c| c.kind == DEATHBLOW)
        {
            if c.flags.len() <= FLAG_FOLLOWED {
                c.flags.resize(FLAG_FOLLOWED + 1, false);
            }
            c.flags[FLAG_FOLLOWED] = true;
        }
    }

    /// `Commands::DeathblowEnd` (0x00747360) for whatever ended the command: the follow and the time scale let go, the controller
    /// counted in again, and the safe place asked of the host's search ([`deathblow_safe_places`](crate::game::combat::deathblow::deathblow_safe_places)). Nothing of it for
    /// an object that is no creature (its slot 0x10, `CALL EDX` at 0x00747398, null: the JZ at 0x0074739E straight to EndShared).
    pub(crate) fn deathblow_end(&mut self, attacker: u32, done: &CommandData) {
        if !self
            .get(attacker)
            .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature)
        {
            return;
        }
        if done.flags.get(FLAG_FOLLOWED).copied().unwrap_or(false) {
            self.interface_mut().camera_followed.retain(|&c| c != attacker);
        }
        self.interface_mut().time_scale.release(attacker);
        movement::set_controller_interaction_count(self, attacker, 1); // SetControllerInteractionCount 0x0069EBB0
        // The creature's vtable call after it in 0x00747360.
        self.end_manual_placement(attacker);
        // Then `SyncAlign::ReverseIfPositive` (0x007C1A30) on +0x744: a rate still running is turned to a reverse.
        sync_align::reverse_if_positive(self, attacker);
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
    world.model_state(id).map(|o| o.appearance).filter(|a| *a != 0).or(look)
}

/// `Commands::DeathblowStart` (0x00745E10) of `attacker`'s blow at `target` (the command's object 0), the script's type `kind`
/// (its int 0), up to the cast the command step adds (`AddPlayAnimationSubAction` 0x007A5FC0) and what follows it
/// ([`World::deathblow_begun`]):
/// - an attacker that is no creature (its slot 0x10 null, `JZ` at 0x00745EA7) or no combat humanoid (0x00745EB6) starts
///   nothing;
/// - its temporary trees are taken off (`RemoveTemporaryAnimationTrees` 0x006B5D00 at 0x00745EF9), then the row, the placement
///   and the victim chosen ([`crate::game::combat::attack::deathblow_start::deathblow_choice`]); a refused one ends there;
/// - the record's dwarf offset back to 1.0 where it has one (0x0074618F), victim or not;
/// - with a victim: its death (`Functions::deathblow_death`, 0x007461A6-0x00746234), and where its apr_base row names a sync
///   tree (`GetSyncTreeName` 0x006A51C0 at 0x0074625D) the attacker is lent it: sub-action 5 at the front (0x007462C7) applying it
///   first and temporary (int 1 = 1, flag 1, `ApplyAnimationTree(1, name, 1)`), the command's string 0 the name (0x007462DA);
///   then the pair bound and the cast placed ([`deathblow_bind`], 0x0074631D-0x007463D9).
pub fn deathblow_start(
    game: &mut Game<'_>,
    attacker: u32,
    target: u32,
    kind: i32,
    host: DeathblowHost<'_>,
) -> DeathblowStarted {
    let creature = game
        .world
        .get(attacker)
        .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature);
    let attacker_apr = appearance_of(game.world, attacker, host.attacker_look);
    if !creature
        || !crate::game::combat::attack::deathblow_start::combat_humanoid_look(game.tables(), attacker_apr.unwrap_or(0))
    {
        return DeathblowStarted::NotHumanoid;
    }
    game.world.remove_temporary_animation_trees(attacker);
    let choice = crate::game::combat::attack::deathblow_start::deathblow_choice(
        game,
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
    if let Some(r) = game
        .world
        .part_mut::<crate::animation::sync_align::SyncAlign>(attacker)
        .and_then(|s| s.record_mut_if_made())
    {
        r.dwarf_offset = 1.0;
    }
    let target_apr = choice
        .victim
        .and_then(|v| appearance_of(game.world, v, host.target_look));
    if let Some(victim) = choice.victim {
        death::deathblow_death(game, attacker, victim, choice.row, choice.placement);
        let tree = target_apr.and_then(|row| sync_pair::sync_tree_name(game.tables(), row));
        if let Some(tree) = tree {
            game.world
                .apply_animation_tree(attacker, crate::animation::trees::APPLY_FIRST, &tree, true);
            if let Some(c) = game
                .world
                .orders_mut(attacker)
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
        death::get_death_animation(Some(game.tables()), choice.row, false, true)
    } else {
        crate::game::performing::DEATHBLOW_DEFAULT_CAST
    };
    let placed = choice.victim.and_then(|v| {
        deathblow_bind(
            game.world,
            game.tables(),
            attacker,
            v,
            choice.placement,
            attacker_apr,
            target_apr,
        )
    });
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
    world: &mut World,
    tables: &dyn Data,
    attacker: u32,
    target: u32,
    placement: i32,
    attacker_appearance: Option<i32>,
    target_appearance: Option<i32>,
) -> Option<crate::game::sync::Placement> {
    world.sync_bind(attacker, target);
    let spaces = reach::ranged_spaces(world, tables, attacker, target);
    let request = sync::deathblow_request(target, placement, target_appearance, spaces);
    let placed = sync::compute_clip_placement(world, tables, attacker, &request);
    let table = if request.table == 0 {
        crate::game::sync::TABLE_DEATHBLOW_DEFAULT
    } else {
        request.table
    };
    let value = target_appearance
        .and_then(|row| tables.m2da_float(table, COLUMN_DWARF_OFFSET, row, ""))
        .unwrap_or(0.0);
    if let Some(s) = world.sync_align_mut(attacker) {
        s.set_dwarf_offset_from_table(attacker_appearance == Some(DWARF_APPEARANCE), value);
    }
    if let Some(o) = world.place_mut(attacker) {
        o.placement.manual = true;
    }
    placed
}

/// The ended deathblows' safe places (0x00747403-0x00747459): GetSafeLocation within 5 m of each attacker, reachable 0, no
/// creature check; a place found other than its own is where it is put. With no walk grid (the outer None) or nothing found
/// it stays.
pub fn deathblow_safe_places(game: &mut Game<'_>) {
    // `EndManualPlacement`'s `SnapToGround(0)` (0x006BA870) comes before the safe place is looked for.
    let tables = game.tables();
    crate::ai::movement::snap_ended_placements(game.world, tables);
    for attacker in std::mem::take(&mut game.world.deathblow_ends) {
        let Some(at) = game.world.place(attacker).map(|o| o.position) else {
            continue;
        };
        let probe = through_functions(game, |f| {
            crate::world::placement::safe_probe(f.game.world, f.game.tables(), attacker, false)
        });
        let Some(Some(found)) = game.tables().snap_location(at, END_SAFE_REACH, None, &probe) else {
            continue;
        };
        // SetPosition(found, 0): a place equal to its own changes nothing (0x0069555E).
        through_functions(game, |f| {
            crate::world::placement::set_position(f.game.world, f.game.tables(), attacker, found, false)
        });
    }
}
