//! `CSSubActionHandler::Swing`: the pending, the run's tests, the results, the key, the lunge, the timing, the impact.

use crate::ai::ai_slice;
use crate::game::Game;
use crate::game::combat::attack::ATTACK_IMPACT;
use crate::game::combat::attack::COMMAND_PENDING;
use crate::game::combat::attack::FAILED;
use crate::game::combat::attack::RESULT_DEATHBLOW;
use crate::game::combat::attack::TARGET_DESTROYED;
use crate::game::combat::attack::attack_record::Hand;
use crate::game::combat::attack::attack_record::Swing;
use crate::game::combat::attack::line_of_sight;
use crate::game::combat::attack::reach;
use crate::game::combat::melee_ring;
use crate::game::effects::queries;
use crate::game::items::item_props;
use crate::game::performing;
use crate::math::Vec3;
use crate::scripting::delivery;
use crate::scripting::delivery::through_functions;
use crate::scripting::events::EventData;
use crate::scripting::events::Queued;
use crate::world::World;
use crate::world::creature::effect_queries;
use crate::world::game::Data;

/// The text `CCCreature::SwingIsMainHand` looks for in an impact event's string (the wide string at 0x00B0F2EC).
pub const LEFT_SWING: &str = "|Left";

/// `CCCreature::SwingIsMainHand` (0x0069E690): whether an animation event's string (its +0x1C) lacks [`LEFT_SWING`]
/// (`ECString::Find` 0x004C0FB0 from 0 answering -1, 0x0069E6E8), case and all. False makes the off hand's item the
/// blow's weapon for its on-hit events (`RaiseAttackImpact` 0x006A6080 at 0x006A61A1, slot 1 for false) and its sounds'.
pub fn swing_is_main_hand(event_text: &str) -> bool {
    !event_text.contains(LEFT_SWING)
}

/// Which hand an AttackImpact event (animation event 1) is for: the off hand's when its string names "Left" (the dual
/// wielders' left swings, `0x006A6230` picking the off-hand record by the string at `0x00B0F840`; DAOLib
/// dev/ANIMATION.md, "Dual wield"), else the main hand's. A creature that holds nothing in its off hand has no record
/// there, so its clips' "|Left" impacts raise nothing: the rage demon's attack_v1, v4 and v6 never strike (seen in
/// Eluvian, 13 of 25 swings with an impact).
pub fn impact_hand(event_text: &str) -> usize {
    usize::from(event_text.contains("Left"))
}

/// The reader of a clip's AttackImpact event (`CCCreature::OnAnimEventAttackImpact` 0x006A6230, then
/// `CCCreature::RaiseAttackImpact` 0x006A6080): the blow of the hand the event is for ([`impact_hand`]) is struck with
/// that hand's record as it stands now. A record with no result raises nothing (0x006A60AC): no swing is under way,
/// the swing's result was forced, or the command has ended and reset it. Else ATTACK_IMPACT goes to the attacker's
/// script with the record's result, target and damage effect ([`attack_impact`]), and a blow that is not a miss raises
/// the on-hit events of the attacker's weapon, the off hand's where the event's text has "|Left"
/// ([`swing_is_main_hand`]), and of the struck creature's chest (`item_props::landed_blow`). The record's target and
/// result where a blow was raised.
pub fn on_anim_event_attack_impact(game: &mut Game<'_>, attacker: u32, event_text: &str) -> Option<(u32, i32)> {
    let hand = impact_hand(event_text);
    let record = game.world.get(attacker).map(|o| o.creature.attack.hands[hand])?;
    if record.result == 0 {
        return None;
    }
    let mut blow = Swing {
        hands: [Hand::default(); 2],
        left: !swing_is_main_hand(event_text),
    };
    blow.hands[hand] = record;
    attack_impact(game.world, attacker, record.target, &blow);
    through_functions(game, |f| {
        item_props::landed_blow(f, attacker, record.target, &blow, false)
    });
    Some((record.target, record.result))
}

/// The reader of a clip's AttackImpactReaction event (`CCCreature::OnAttackImpactReactionEvent` 0x006AB040): the
/// record of the hand the event is for, as it stands now, is handed to the target's evade
/// (`CCCreature::PlayMissEvadeReaction` 0x006AAE20, `game/performing.rs`), which is for a miss alone. The target that
/// may evade.
pub fn on_attack_impact_reaction_event(world: &World, attacker: u32, event_text: &str) -> Option<u32> {
    let record = world.get(attacker)?.creature.attack.hands[impact_hand(event_text)];
    (record.result == crate::game::combat::attack::RESULT_MISS).then_some(record.target)
}

/// `Commands::AttackEnd` (0x00746B30): the pause is played (row 1 through the creature's slot 44) only where the command's status
/// (the handler's +0x50, the status `SendCommandComplete` 0x00743DD0 sends as the event's int 1) is not 1, successful, and
/// the creature has a ranged weapon (`HasRangedWeapon` 0x006A2AD0, `ranged`); a melee attacker's, or a ranged one's after a
/// success, is played nothing.
pub fn attack_end(status: i32, ranged: bool) -> bool {
    status != crate::game::commands::SUCCESSFUL && ranged
}

/// The bit of `GetEffectsFlags` (`0x00A64740`) that the swing's first run tests on the attacker (`& 4`, 0x007A8832):
/// script.ldf's `EFFECT_FLAG_DISABLE_COMBAT` (4).
pub const FLAG_SWING_DISABLED: i32 = 4;

/// The most elevation, in degrees, between attacker and target a swing strikes across (the double 60.0 at `0x00B03BF8`,
/// the angle `Vector::Elevation` `0x004EE5A0`, 0x007A88FE).
const MOST_ELEVATION: f32 = 60.0;

/// The swing's resolution, as `CSSubActionHandler::Swing` (`0x007A87C0`) asks for it (DAOLib dev/COMBAT.md, "The swing"):
/// the first run's failures, none of which waits, in the exe's order: −1 for an attacker that is dead (slot 0x1D0,
/// 0x007A8820), −8 for the attacker's flags (`0x00A64740` & 4, 0x007A8832), −7 for the target gone or dead (0x007A8BF8), −1
/// out of striking reach (`InStrikingReach`, 0x007A88A9, to 0x007A8965 `or eax, -1`), more than 60 degrees of elevation
/// (0x007A88FE) or out of line of sight (`Combat::LineOfSight` 0x0067C750, 0x007A8913); else `COMMAND_PENDING` run at once on the attacker's script and the
/// results it left read back (`GetSwingResults` 0x006A40D0): with both hands' results 0, or either a deathblow (4), it fails
/// (−1; a deathblow's −2 is the clear `CommandDeathBlow` put in front makes inside COMMAND_PENDING, not the swing's answer).
///
/// `CommandAttack`'s forced result (its int 2, `nForcedResult`, kept here as the command's int 0; [`forced_result`]) not 0
/// skips COMMAND_PENDING (0x007A8980): the swing plays that result over every hand ([`swing_key`]) and the records are left as
/// they are, so its impacts raise nothing.
///
/// A ranged attacker's shot is not the swing: its step (`CSSubActionHandler::ShotPending`, sub-action 2, `0x007A6490`, read
/// 2026-11-06) answers −3 for an attacker gone or dead, −8 for its flags' bit 4, −7 for a target gone or dead; then with a forced
/// result writes it as the main hand's result, else runs COMMAND_PENDING and asks only that the command's result (+0x3D4,
/// `SetCommandResult`) is 1, else −1: the hands' results are not tested.
pub fn attack_pending(game: &mut Game<'_>, attacker: u32, target: u32, ranged: bool) -> Result<Swing, i32> {
    // ShotPending: 0x007A64ED and 0x007A6502 `JZ 0x007a6677` (`MOV EAX, 0xfffffffd`, -3) for an attacker gone or dead, its
    // 0x007A6510 `TEST AL, 0x4` as the swing's.
    if let Some(failure) = swing_run_failure(game.world, game.tables(), attacker) {
        return Err(if ranged && failure == FAILED {
            NO_SHOOTER
        } else {
            failure
        });
    }
    // Swing 0x007A888A / 0x007A8899 `JZ|JNZ 0x007a8bf8` (-7); ShotPending 0x007A6530 / 0x007A6540 `JZ 0x007a665d` (-7). Both
    // ask `ForScript_IsDead` (0x00695300, 0x007A8892 and 0x007A6538) of whatever object the target is: health at or below 0,
    // so a placeable with none left is gone as a dead creature is.
    if game.world.get(target).is_none() || game.world.is_dead(target) {
        return Err(TARGET_DESTROYED);
    }
    if !ranged && !swing_may_strike(game, attacker, target) {
        return Err(FAILED);
    }
    // Swing 0x007A8935 `PUSH 0x2; CALL GetInteger` and 0x007A893E `JNZ 0x007a8980` (forced: 0x007A8984 the mask 3); ShotPending
    // 0x007A6554 `JNZ 0x007a663a` (0x007A6641 `MOV [main record], EDI`).
    let forced = forced_result(game.world, attacker);
    let swing_now = |world: &World| {
        world.get(attacker).map(|o| Swing {
            hands: o.creature.attack.hands,
            left: false,
        })
    };
    if forced != 0 {
        // The records untouched (0x007A8980); a shot writes the main hand's (0x007A6585).
        if ranged && let Some(o) = game.world.get_mut(attacker) {
            o.creature.attack.hands[0].result = forced;
        }
        return swing_now(game.world).ok_or(FAILED);
    }
    // The records are not reset here: every command's end did (`EndShared`, [`AttackRecord::end_command`]), and the scripts
    // write each hand they attack with.
    // `CCCreature::SignalAttackPending` (0x006A4000, from `Swing` 0x007A8949; the same event inline in `ShotPending`): the event,
    // its ints 1 and 1 and its objects the attacker and the target.
    let mut e = EventData::new(COMMAND_PENDING);
    e.creator = attacker;
    e.target = attacker;
    e.data.set_ints(vec![crate::game::commands::ATTACK, 1]);
    e.data.set_objects(vec![attacker, target]);
    if let Err(error) = delivery::run_on_object(game, attacker, e) {
        game.print(format!("COMMAND_PENDING of {attacker}: {error}"));
    }
    let swing = swing_now(game.world).ok_or(FAILED)?;
    if ranged {
        // ShotPending 0x007A65F0 `CMP dword ptr [ESI + 0x3d4], 0x1`, 0x007A65FC `JZ 0x007a6645` (`OR EAX, 0xffffffff`).
        if game.world.get(attacker).map(|o| o.command_result) != Some(1) {
            return Err(FAILED);
        }
        return Ok(swing);
    }
    // Swing 0x007A8961 `TEST AL, AL; JNZ 0x007a898c`, else 0x007A8965 `OR EAX, 0xffffffff`.
    if swing_results(
        swing.hands[0].result,
        swing.hands[1].result,
        crate::game::combat::combat_data::WeaponStyle::None,
    )
    .is_none()
    {
        return Err(FAILED);
    }
    Ok(swing)
}

/// The tests `CSSubActionHandler::Swing` (0x007A87C0) makes on every run, its first and each of its waits alike, before its
/// flag 0 (0x007A8867) sends a later run to the wait: −1 for an attacker that is no creature (0x007A880B) or is dead (slot
/// 0x1D0, 0x007A8820), −8 where its effects' flags have bit 4 (`GetEffectsFlags` 0x00A64740, 0x007A8830). So a swing whose
/// attacker dies or is disabled mid-clip ends at once, its blows not yet struck never landing.
pub fn swing_run_failure(world: &World, tables: &dyn Data, attacker: u32) -> Option<i32> {
    // 0x007A8809 `TEST EDI, EDI` / 0x007A8820 `CMP EAX, 0x1 (IsDead); JZ 0x007a8965` (`OR EAX, 0xffffffff`).
    if world
        .get(attacker)
        .is_none_or(|o| o.kind != crate::world::state::object::ObjectType::Creature)
        || world.creature_dead(attacker)
    {
        return Some(FAILED);
    }
    // 0x007A882E `TEST AL, 0x4` on `GetEffectsFlags`, 0x007A8830 `JZ`, else `MOV EAX, 0xfffffff8`.
    (queries::effects_flags(world, Some(tables), attacker) & FLAG_SWING_DISABLED != 0)
        .then_some(crate::game::combat::ability::DISABLED)
}

/// `PlayAnimation`'s answer for a row with no animation name (−3): `CSSubActionHandler::PlayAnimation` 0x007A4390,
/// `return 0xfffffffd` after `GdaTables::HasAnimName`.
pub const PLAY_REFUSED: i32 = -3;

/// `ShotPending`'s answer for an attacker gone or dead (−3): `CSSubActionHandler::ShotPending` 0x007A6490, at 0x007A6677
/// `MOV EAX, 0xfffffffd`.
pub const NO_SHOOTER: i32 = -3;

/// `CommandAttack`'s `nForcedResult` (0x0066E710, its int 2; Paragon keeps it as the command's int 0) of the attack command the
/// creature has under way, 0 for none.
pub fn forced_result(world: &World, attacker: u32) -> i32 {
    world
        .get(attacker)
        .and_then(|o| o.current.as_ref())
        .filter(|c| c.kind == crate::game::commands::ATTACK)
        .and_then(|c| c.ints.first().copied())
        .unwrap_or(0)
}

/// `Combat::MergeAttackResults` (0x0069F530, read 2026-11-06): the one result a swing's two hands are animated by. A 2 (a
/// critical) counts as 1; a hand with 0 gives the other's (so a lone backstab, 9, stays 9); a hit with a hit or a miss is a hit,
/// two misses a miss; a deathblow (4) with any other hand a hit; anything else 0, which plays nothing.
/// The branches (disassembly): 0x0069F536/0x0069F542 the folds of 2; 0x0069F555 `TEST EDX, EDX; JNZ` (b 0: 0x0069F559 `MOV EAX,
/// ECX`, a); 0x0069F54C (a 0: b); 0x0069F55E a 1: 0x0069F563/0x0069F567 b 1 or 3 to 0x0069F587 (1), else 0x0069F56C (EAX 0);
/// 0x0069F56F a 3: 0x0069F574 b 1 to 1, 0x0069F579 b 3 to 0x0069F57D (3), else 0; 0x0069F582 a 4 to 1; anything else 0.
pub fn merge_attack_results(a: i32, b: i32) -> i32 {
    // `Combat::MergeAttackResults` 0x0069F530: 0x0069F536 `CMP ECX, 0x2`, 0x0069F53B the 1.
    let fold = |r: i32| if r == 2 { 1 } else { r };
    let (a, b) = (fold(a), fold(b));
    match (a, b) {
        (a, 0) => a,
        (0, b) => b,
        // 0x0069F530: 0x0069F567 `CMP EDX, 0x3`, 0x0069F56F `CMP ECX, 0x3`, 0x0069F582 `CMP ECX, 0x4`, 0x0069F587 the 1.
        (1, 1 | 3) | (3, 1) | (4, _) => 1,
        // 0x0069F530: 0x0069F579 `CMP EDX, ECX` with ECX 3, 0x0069F57D `MOV EAX, ECX`.
        (3, 3) => 3,
        _ => 0,
    }
}

/// `CCCreature::GetSwingResults` (0x006A40D0, its disassembly read 2026-11-06): none (the swing fails) where both hands' results
/// are 0 or either is a deathblow (4); else the merged result ([`merge_attack_results`]) and the hands the animation must fit:
/// 3 (either), or for a creature of weapon style 2 (dual weapons, `GetWeaponStyle` 0x006A3C30 now) bit 0 for a main hand of 1, 3
/// or 9 and bit 1 for an off hand so (a 2 counted as 1).
/// The branches: 0x006A40F1-0x006A40F7 both 0 to 0x006A418A (`XOR AL, AL`); 0x006A40FD/0x006A4106 `CMP ESI|EDI, 0x4; JZ
/// 0x006a418a`; 0x006A410B/0x006A4115 the folds of 2; 0x006A4125 the mask 3, and 0x006A4130 `CMP EAX, 0x2` (the weapon style)
/// for the per-hand bits of 9, 3, 1 (0x006A4135-0x006A4171); 0x006A4177 `CALL MergeAttackResults`.
pub fn swing_results(
    main: i32,
    off: i32,
    weapon_style: crate::game::combat::combat_data::WeaponStyle,
) -> Option<(i32, u8)> {
    if (main == 0 && off == 0) || main == RESULT_DEATHBLOW || off == RESULT_DEATHBLOW {
        return None;
    }
    // `CCCreature::GetSwingResults` 0x006A40D0: the folds of 2 (0x006A410B) and the hand bits of 9, 3 and 1 (0x006A4137-0x006A416C).
    let landed = |r: i32| matches!(r, 1 | 2 | 3 | 9);
    let mask = performing::swing_hand_mask(weapon_style, [landed(main), landed(off)]);
    Some((merge_attack_results(main, off), mask))
}

/// The key the swing's animation is picked by (`CSSubActionHandler::Swing` 0x007A87C0, 0x007A8980-0x007A89EA): the forced result
/// over every hand (mask 3) where the command forces one, else [`swing_results`] of its hands. A result of 0 plays no clip and
/// the swing is over at once, with no impact.
pub fn swing_key(swing: &Swing, forced: i32, weapon_style: crate::game::combat::combat_data::WeaponStyle) -> (i32, u8) {
    if forced != 0 {
        // `CSSubActionHandler::Swing` 0x007A87C0: 0x007A8984 `MOV dword ptr [ESP + 0x2c], 0x3`.
        return (forced, 3);
    }
    // `CCCreature::GetSwingResults` 0x006A40D0: its failure plays nothing; the mask's 3 at 0x006A4125 `MOV dword ptr [EDX], 0x3`.
    swing_results(swing.hands[0].result, swing.hands[1].result, weapon_style).unwrap_or((0, 3))
}

/// How near the attacker must be to its ring place for the swing to start no lunge (the float 0.25 at 0x00AFF3E8).
pub const LUNGE_LEAST: f32 = 0.25;
/// The widest angle, in degrees, between the attacker's facing and the way from its place to the strike point (0x00AF7068).
pub const LUNGE_CONE: f32 = 30.0;
/// The lunge's time, ms (`StartRootMotionLunge` 0x006A3C50: the root motion's +0x64 = 0x1F4).
pub const LUNGE_MS: i32 = 500;

/// The swing's lunge (`CSSubActionHandler::Swing` 0x007A87C0 after its clip is played, 0x007A8A8E-0x007A8BA7, read 2026-11-06):
/// only at a creature target, and not where that target is itself lunging at this attacker (its attack target the attacker and
/// its root motion's +0x6A set, `IsRootMotionLunging` 0x006A3CB0). The attacker's place on the target's ring is asked and claimed
/// (`MeleeRingSpot`, slot 0x98, with the space 0.0: `fits` is the host's half of the place's test at that space, as
/// [`crate::game::combat::melee_ring::melee_ring_spot`] takes it); none fails the swing −5, its clip
/// already playing. Farther than 0.25 m from it, and with the way from it to the target's strike point (slot 0x74 from the
/// attacker's place) within 30 degrees of the attacker's facing, the lunge starts toward the place
/// (`CCCreature::StartRootMotionLunge` 0x006A3C50, ECX the attacker): unless the attacker's effects' flags have bit 1
/// (DISABLE_MOVEMENT), its root motion's target is the place, its ease-position byte +0x68 and run-without-a-clip byte +0x6A set
/// and its end 500 ms ([`LUNGE_MS`]); the flags are the creature's root motion record's, which `EndShared` clears. The place stands at
/// on the ground under it (`melee_ring_place`: `PointFits` sets its z to the cell's height). The distance to it is three-dimensional (`Vector3::Magnitude` at
/// 0x007A8B1F). Answers the place lunged to.
pub fn swing_lunge(
    world: &mut World,
    tables: &dyn Data,
    attacker: u32,
    target: u32,
    fits: crate::game::combat::melee_ring::RingFit<'_>,
) -> Result<Option<Vec3>, i32> {
    let (Some(a), Some(t)) = (world.get(attacker), world.get(target)) else {
        return Ok(None);
    };
    // 0x007A8AA5 `TEST EBX, EBX; JZ 0x007a8bac` (no creature target: no lunge); 0x007A8AAD-0x007A8AD2: the target's combat data
    // (+0xC60) with +4 the attacker (`CMP EAX, [ECX + 0x4]; JNZ`) and `IsRootMotionLunging` true (`JNZ 0x007a8bac`) skips it.
    if t.kind != crate::world::state::object::ObjectType::Creature
        || (t.creature.combat.attack_target() == Some(attacker) && t.creature.root_motion.is_lunging())
    {
        return Ok(None);
    }
    let (here, orientation) = (a.position, a.orientation);
    // 0x007A8AF8-0x007A8B08 slot 0x98 (`MeleeRingSpot`) with `PUSH 0x0; PUSH 0x1; PUSH 0.0`; 0x007A8B0C `JZ 0x007a8bdb`
    // (`MOV EAX, 0xfffffffb`, -5).
    let Some(spot) = melee_ring::melee_ring_place(world, tables, attacker, target, true, fits) else {
        return Err(crate::game::swing::NO_SPACE);
    };
    let off = here - spot;
    // 0x007A8B31 `Vector3::Magnitude`, 0x007A8B36 `FCOMP float [0x00aff3e8]`, 0x007A8B41 `TEST AH, 0x41; JNZ 0x007a8bac`: no
    // lunge at 0.25 m or nearer.
    if off.length() <= LUNGE_LEAST {
        return Ok(None);
    }
    let strike = melee_ring::striking_point(world, target, here);
    let way = strike - spot;
    // 0x007A8B75 `Vector3::Normalized` of the way (its (1, 0, 0) where there is none), 0x007A8B89 `Vector3::AngleBetween` of
    // the orientation (+0x130) and it: the angle on the ground, in degrees. 0x007A8B8E `FCOMP double [0x00af7068]`,
    // 0x007A8B99 `TEST AH, 0x5; JP 0x007a8bac`: the lunge only below 30 degrees.
    if orientation.angle_between(way.normalized()) >= LUNGE_CONE {
        return Ok(None);
    }
    // StartRootMotionLunge 0x006A3C5F `CALL GetEffectsFlags`, 0x006A3C64 `TEST AL, 0x1; JNZ 0x006a3ca8` (nothing set); else
    // 0x006A3C86 `MOV byte [EAX + 0xea], 0x1`, 0x006A3C90 the target at +0xD0, 0x006A3C97 +0xE8 = 1, 0x006A3C9E +0xE4 = 0x1f4.
    if queries::effects_flags(world, Some(tables), attacker) & FLAG_MOVEMENT_DISABLED != 0 {
        return Ok(None);
    }
    if let Some(o) = world.get_mut(attacker) {
        o.creature.root_motion.start_lunge(spot, LUNGE_MS);
    }
    Ok(Some(spot))
}

/// The bit of `GetEffectsFlags` that stops a creature's own movement (`EFFECT_FLAG_DISABLE_MOVEMENT`, 1): an approach's later
/// runs fail −8 with it (`ApproachMelee` 0x007AA560 at 0x007AA7D0), and the swing's lunge does not start (0x006A3C64).
pub const FLAG_MOVEMENT_DISABLED: i32 = 1;

/// Whether the creature's effects forbid its own movement ([`FLAG_MOVEMENT_DISABLED`]).
pub fn movement_disabled(world: &World, tables: &dyn Data, object: u32) -> bool {
    queries::effects_flags(world, Some(tables), object) & FLAG_MOVEMENT_DISABLED != 0
}

/// `CSSubActionHandler::AttackPrepare`'s turn-attack branch (0x007A6150 at 0x007A62C4, read 2026-11-06): a melee attacker whose
/// apr_base `HasTurnAttacks` is set (`GetAppearanceHasTurnAttacks` 0x006A8AA0) and whose target's strike point (slot 0x74 from
/// its place) lies between 45 and 135 degrees off its facing, both ends taken (|angle - 90| <= 45: the x87 compare's `<` and
/// `==` read together, DAOLib 2920c1d), attacks with the side turn ([`attack_pending_turn`](crate::game::combat::attack::turn_toward::attack_pending_turn), sub-action 13) in place of the turn
/// to face and the swing (39 and 1).
pub fn turn_attack_wanted(world: &World, tables: &dyn Data, attacker: u32, target: u32) -> bool {
    let (Some(a), data) = (world.get(attacker), tables) else {
        return false;
    };
    // 0x007A62C4 `CALL GetAppearanceHasTurnAttacks`, 0x007A62CB `JZ 0x007a6348` (the turn and the swing).
    if world.get(target).is_none() || !effect_queries::appearance_has_turn_attacks(data, a.appearance) {
        return false;
    }
    let (here, orientation) = (a.position, a.orientation);
    let aim = melee_ring::striking_point(world, target, here);
    // 0x007A62FE `Vector3::Normalized` of the way to the striking point (its (1, 0, 0) where there is none), 0x007A630F
    // `AngleBetweenUnitDegrees(+0x130, ..)`, 0x007A631F `FSUB double [0x00b02cc0]` (90), `FABS`, 0x007A6337 `FCOMP float
    // [0x00b1d57c]` (45), 0x007A633F `TEST AH, 0x41; JNP 0x007a640c` (the side attack when below or equal).
    let angle = orientation.angle_between_unit_degrees((aim - here).normalized());
    (angle - 90.0).abs() <= 45.0
}

/// `Vector::Elevation` (0x004EE5A0) of `to - from`, in degrees, signed ([`crate::math::angle::elevation`](crate::game::combat::attack::swing::elevation)).
fn elevation(from: Vec3, to: Vec3) -> f32 {
    (to - from).elevation()
}

/// The swing's first-run tests after the target is found: striking reach, then the elevation, then `Combat::LineOfSight`
/// (0x0067C750, [`attack_sight_ray`](crate::game::combat::attack::line_of_sight::attack_sight_ray) through `Data::attack_line_of_sight`; seen where the host has no collision). The elevation
/// (0x007A88AF-0x007A88FE) is of the target's position less the attacker's (both +0x120, not the striking point),
/// normalized (0x00451A30): `Vector::Elevation` (0x004EE5A0) is atan2(z, h) × 57.29582595825195 (the double at
/// 0x00AF0E50), its FABS compared with 60; more fails.
fn swing_may_strike(game: &mut Game<'_>, attacker: u32, target: u32) -> bool {
    if !reach::in_striking_reach(game.world, game.tables(), attacker, target) {
        return false;
    }
    let (Some(a), Some(t)) = (game.world.get(attacker), game.world.get(target)) else {
        return false;
    };
    if elevation(a.position, t.position).abs() > MOST_ELEVATION {
        return false;
    }
    // 0x007A8913 `JZ`: the swing's sight, `LineOfSight(attacker, target, targetId, 0)`.
    let Some(ray) = line_of_sight::attack_sight_ray(game, attacker, target) else {
        return false;
    };
    game.tables()
        .attack_line_of_sight(ray.from, ray.to, target, ray.end, ray.mask)
        .unwrap_or(true)
}

// How a melee swing is timed, as the swing's play call `0x006A41A0` (called by `CSSubActionHandler::Swing`, `0x007A87C0`,
/// which then waits the returned time out: `0x007A1AE0`, the sub-action's +0x14 less the time elapsed) works it out from
/// the clip's length `L` and the time the scripts asked for with `SetAttackDuration`, `D` (the combat record's +0x64, only
/// a humanoid with a weapon has one):
/// - with a `D` above 0: the fade in is a fifth of `D` (`0x00694FE0` of the blend -2.0), the clip's speed is
///   `(L - 0.2 D) / D` and the swing lasts `D`;
/// - without: the clip plays at speed 1 with a fade of a fifth of `L`, and the swing lasts `L - 0.2 L`.
///
/// So a swing starts the next one `D` after its own start plus the engine's two updates (the wait's end, then the command
/// ending at the next step, `0x0073D320`), which is vanilla's 1.92 s for Alistair's `D` of 1.9; DAOParagonEngine #213.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SwingTiming {
    /// The swing's time, seconds: what the command waits.
    pub seconds: f32,
    /// The clip's speed.
    pub speed: f32,
    /// The clip's fade in, seconds; none where the creature has no clip to play.
    pub fade: Option<f32>,
}

/// `Animation::BlendLength` (0x00694FE0) of a time in milliseconds with the blend code -2.0, the one the swing's play passes
/// (0x006A41A0): a fifth, in integer arithmetic as the exe divides (0x00694FE4 `MOV ECX, 0x14`, 0x00695015 `IMUL ECX`,
/// 0x0069501A `MOV EAX, 0x51eb851f` / `IMUL ECX` / `SAR EDX, 0x5` / `SHR EAX, 0x1f` / `ADD EAX, EDX`: ms x 20 / 100, truncated
/// toward 0).
pub fn blend_length_ms(ms: i32) -> i32 {
    performing::blend_length(ms, crate::game::performing::BLEND_CODE_FIFTH)
}

/// [`SwingTiming`] for a clip of `length` seconds (none: the creature has none to play) and the scripts' attack time in
/// whole milliseconds (not above 0: not set; `SetAttackDuration` stores `trunc(seconds x 1000.0)`, 0x00659D30, kept by
/// [`crate::game::combat::combat_data::CombatData`]). The clip's length is its node's in milliseconds (`AnimationLength`,
/// `ftol`, [`crate::ai::ai_slice::ms_of`]). `PlayAttackAnimationRow` (0x006A41A0, read
/// 2026-11-06) gates the scripts' time by its value alone (`[+0xC60]+0x64 > 0`), whatever the creature: with it the fade is
/// `BlendLength(D)`, the speed `(L - BlendLength(D)) / D` and the swing lasts `D`; without it the fade is `BlendLength(L)`,
/// the speed 1 and the swing lasts `L - BlendLength(L)` ([`blend_length_ms`]).
pub fn swing_timing(attack_duration_ms: i32, length: Option<f32>, fallback: f32) -> SwingTiming {
    let whole = |seconds: f32| ai_slice::ms_of(seconds) as i32;
    let secs = crate::ai::movement::ms_seconds;
    let asked = Some(attack_duration_ms).filter(|d| *d > 0);
    match (asked, length.map(whole)) {
        (Some(d), Some(l)) => {
            let blend = blend_length_ms(d);
            SwingTiming {
                seconds: secs(d),
                speed: (l - blend) as f32 / d as f32,
                fade: Some(secs(blend)),
            }
        }
        (None, Some(l)) => {
            let blend = blend_length_ms(l);
            SwingTiming {
                seconds: secs(l - blend),
                speed: 1.0,
                fade: Some(secs(blend)),
            }
        }
        (Some(d), None) => SwingTiming {
            seconds: secs(d),
            speed: 1.0,
            fade: None,
        },
        (None, None) => SwingTiming {
            seconds: fallback,
            speed: 1.0,
            fade: None,
        },
    }
}

/// The swing's impact (the exe's `0x006A6080`): `EVENT_TYPE_ATTACK_IMPACT` queued, due now, for
/// each hand that attacks, to the attacker's script: creator the attacker, object 0 the attacker
/// and 1 the target, int 0 the hand's result and 1 its damage effect's id; its target field the
/// target, as the engine's, and delivered to the attacker: `AIMaster::AddEventDeltaTime(0, 0, attacker, attacker, 10,
/// event)`, the call at 0x006A615F, a queued event (`World::queue_delayed_to`). The weapons'
/// on-hit events are `item_props::landed_blow`'s.
pub fn attack_impact(world: &mut World, attacker: u32, target: u32, swing: &Swing) {
    for hand in swing.hands.iter().filter(|h| h.result != 0) {
        let mut e = EventData::new(ATTACK_IMPACT);
        e.creator = attacker;
        e.target = target;
        e.data.set_objects(vec![attacker, target]);
        e.data.set_ints(vec![hand.result, hand.effect]);
        let at = world.now;
        world.queue_delayed_to(
            attacker,
            Queued {
                at,
                event: e,
                script: None,
            },
        );
    }
}
