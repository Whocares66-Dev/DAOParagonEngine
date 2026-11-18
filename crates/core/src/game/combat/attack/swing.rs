//! `CSSubActionHandler::Swing`: the pending, the run's tests, the results, the key, the lunge, the timing, the impact.

use crate::game::combat::attack::ATTACK_IMPACT;
use crate::game::combat::attack::COMMAND_PENDING;
use crate::game::combat::attack::FAILED;
use crate::game::combat::attack::RESULT_DEATHBLOW;
use crate::game::combat::attack::TARGET_DESTROYED;
use crate::game::combat::attack::attack_record::Hand;
use crate::game::combat::attack::attack_record::Swing;
use crate::game::combat::attack::line_of_sight::attack_sight_ray;
use crate::game::combat::attack::reach::in_striking_reach;
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::events::EventData;
use crate::scripting::events::Queued;
use crate::world::World;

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
pub fn on_anim_event_attack_impact(f: &mut Functions<'_>, attacker: u32, event_text: &str) -> Option<(u32, i32)> {
    let hand = impact_hand(event_text);
    let record = f.world.get(attacker).map(|o| o.creature.attack.hands[hand])?;
    if record.result == 0 {
        return None;
    }
    let mut blow = Swing {
        hands: [Hand::default(); 2],
        left: !swing_is_main_hand(event_text),
    };
    blow.hands[hand] = record;
    attack_impact(f.world, attacker, record.target, &blow);
    crate::game::items::item_props::landed_blow(f, attacker, record.target, &blow, false);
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
pub fn attack_pending(f: &mut Functions<'_>, attacker: u32, target: u32, ranged: bool) -> Result<Swing, i32> {
    // ShotPending: 0x007A64ED and 0x007A6502 `JZ 0x007a6677` (`MOV EAX, 0xfffffffd`, -3) for an attacker gone or dead, its
    // 0x007A6510 `TEST AL, 0x4` as the swing's.
    if let Some(failure) = swing_run_failure(f, attacker) {
        return Err(if ranged && failure == FAILED {
            NO_SHOOTER
        } else {
            failure
        });
    }
    // Swing 0x007A888A / 0x007A8899 `JZ|JNZ 0x007a8bf8` (-7); ShotPending 0x007A6530 / 0x007A6540 `JZ 0x007a665d` (-7). Both
    // ask `ForScript_IsDead` (0x00695300, 0x007A8892 and 0x007A6538) of whatever object the target is: health at or below 0,
    // so a placeable with none left is gone as a dead creature is.
    if f.world.get(target).is_none() || f.world.is_dead(target) {
        return Err(TARGET_DESTROYED);
    }
    if !ranged && !swing_may_strike(f, attacker, target) {
        return Err(FAILED);
    }
    // Swing 0x007A8935 `PUSH 0x2; CALL GetInteger` and 0x007A893E `JNZ 0x007a8980` (forced: 0x007A8984 the mask 3); ShotPending
    // 0x007A6554 `JNZ 0x007a663a` (0x007A6641 `MOV [main record], EDI`).
    let forced = forced_result(f.world, attacker);
    let swing_now = |world: &World| {
        world.get(attacker).map(|o| Swing {
            hands: o.creature.attack.hands,
            left: false,
        })
    };
    if forced != 0 {
        // The records untouched (0x007A8980); a shot writes the main hand's (0x007A6585).
        if ranged && let Some(o) = f.world.get_mut(attacker) {
            o.creature.attack.hands[0].result = forced;
        }
        return swing_now(f.world).ok_or(FAILED);
    }
    // The records are not reset here: every command's end did (`EndShared`, [`AttackRecord::end_command`]), and the scripts
    // write each hand they attack with.
    // `CCCreature::SignalAttackPending` (0x006A4000, from `Swing` 0x007A8949; the same event inline in `ShotPending`): the event,
    // its ints 1 and 1 and its objects the attacker and the target.
    let mut e = EventData::new(COMMAND_PENDING);
    e.creator = attacker;
    e.target = attacker;
    e.ints = vec![crate::game::commands::ATTACK, 1];
    e.objects = vec![attacker, target];
    if let Err(error) = f.run_on_object(attacker, e) {
        f.log.push(format!("COMMAND_PENDING of {attacker}: {error}"));
    }
    let swing = swing_now(f.world).ok_or(FAILED)?;
    if ranged {
        // ShotPending 0x007A65F0 `CMP dword ptr [ESI + 0x3d4], 0x1`, 0x007A65FC `JZ 0x007a6645` (`OR EAX, 0xffffffff`).
        if f.world.get(attacker).map(|o| o.command_result) != Some(1) {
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
pub fn swing_run_failure(f: &Functions<'_>, attacker: u32) -> Option<i32> {
    // 0x007A8809 `TEST EDI, EDI` / 0x007A8820 `CMP EAX, 0x1 (IsDead); JZ 0x007a8965` (`OR EAX, 0xffffffff`).
    if f.world
        .get(attacker)
        .is_none_or(|o| o.kind != crate::world::state::object::ObjectType::Creature)
        || f.world.creature_dead(attacker)
    {
        return Some(FAILED);
    }
    // 0x007A882E `TEST AL, 0x4` on `GetEffectsFlags`, 0x007A8830 `JZ`, else `MOV EAX, 0xfffffff8`.
    (crate::game::effects::queries::effects_flags(f.world, f.data, attacker) & FLAG_SWING_DISABLED != 0)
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
    let mask = crate::game::performing::swing_hand_mask(weapon_style, [landed(main), landed(off)]);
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
    f: &mut Functions<'_>,
    attacker: u32,
    target: u32,
    fits: crate::game::combat::melee_ring::RingFit<'_>,
) -> Result<Option<Vec3>, i32> {
    let (Some(a), Some(t)) = (f.world.get(attacker), f.world.get(target)) else {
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
    let Some(spot) = crate::game::combat::melee_ring::melee_ring_place(f, attacker, target, true, fits) else {
        return Err(crate::game::swing::NO_SPACE);
    };
    let off = here - spot;
    // 0x007A8B31 `Vector3::Magnitude`, 0x007A8B36 `FCOMP float [0x00aff3e8]`, 0x007A8B41 `TEST AH, 0x41; JNZ 0x007a8bac`: no
    // lunge at 0.25 m or nearer.
    if off.length() <= LUNGE_LEAST {
        return Ok(None);
    }
    let strike = crate::game::combat::melee_ring::striking_point(f, target, here);
    let way = strike - spot;
    // 0x007A8B75 `Vector3::Normalized` of the way (its (1, 0, 0) where there is none), 0x007A8B89 `Vector3::AngleBetween` of
    // the orientation (+0x130) and it: the angle on the ground, in degrees. 0x007A8B8E `FCOMP double [0x00af7068]`,
    // 0x007A8B99 `TEST AH, 0x5; JP 0x007a8bac`: the lunge only below 30 degrees.
    if orientation.angle_between(way.normalized()) >= LUNGE_CONE {
        return Ok(None);
    }
    // StartRootMotionLunge 0x006A3C5F `CALL GetEffectsFlags`, 0x006A3C64 `TEST AL, 0x1; JNZ 0x006a3ca8` (nothing set); else
    // 0x006A3C86 `MOV byte [EAX + 0xea], 0x1`, 0x006A3C90 the target at +0xD0, 0x006A3C97 +0xE8 = 1, 0x006A3C9E +0xE4 = 0x1f4.
    if crate::game::effects::queries::effects_flags(f.world, f.data, attacker) & FLAG_MOVEMENT_DISABLED != 0 {
        return Ok(None);
    }
    if let Some(o) = f.world.get_mut(attacker) {
        o.creature.root_motion.start_lunge(spot, LUNGE_MS);
    }
    Ok(Some(spot))
}

/// The bit of `GetEffectsFlags` that stops a creature's own movement (`EFFECT_FLAG_DISABLE_MOVEMENT`, 1): an approach's later
/// runs fail −8 with it (`ApproachMelee` 0x007AA560 at 0x007AA7D0), and the swing's lunge does not start (0x006A3C64).
pub const FLAG_MOVEMENT_DISABLED: i32 = 1;

/// Whether the creature's effects forbid its own movement ([`FLAG_MOVEMENT_DISABLED`]).
pub fn movement_disabled(f: &Functions<'_>, object: u32) -> bool {
    crate::game::effects::queries::effects_flags(f.world, f.data, object) & FLAG_MOVEMENT_DISABLED != 0
}

/// `CSSubActionHandler::AttackPrepare`'s turn-attack branch (0x007A6150 at 0x007A62C4, read 2026-11-06): a melee attacker whose
/// apr_base `HasTurnAttacks` is set (`GetAppearanceHasTurnAttacks` 0x006A8AA0) and whose target's strike point (slot 0x74 from
/// its place) lies between 45 and 135 degrees off its facing, both ends taken (|angle - 90| <= 45: the x87 compare's `<` and
/// `==` read together, DAOLib 2920c1d), attacks with the side turn ([`attack_pending_turn`], sub-action 13) in place of the turn
/// to face and the swing (39 and 1).
pub fn turn_attack_wanted(f: &Functions<'_>, attacker: u32, target: u32) -> bool {
    let (Some(a), Some(data)) = (f.world.get(attacker), f.data) else {
        return false;
    };
    // 0x007A62C4 `CALL GetAppearanceHasTurnAttacks`, 0x007A62CB `JZ 0x007a6348` (the turn and the swing).
    if f.world.get(target).is_none()
        || !crate::world::creature::effect_queries::appearance_has_turn_attacks(data, a.appearance)
    {
        return false;
    }
    let (here, orientation) = (a.position, a.orientation);
    let aim = crate::game::combat::melee_ring::striking_point(f, target, here);
    // 0x007A62FE `Vector3::Normalized` of the way to the striking point (its (1, 0, 0) where there is none), 0x007A630F
    // `AngleBetweenUnitDegrees(+0x130, ..)`, 0x007A631F `FSUB double [0x00b02cc0]` (90), `FABS`, 0x007A6337 `FCOMP float
    // [0x00b1d57c]` (45), 0x007A633F `TEST AH, 0x41; JNP 0x007a640c` (the side attack when below or equal).
    let angle = orientation.angle_between_unit_degrees((aim - here).normalized());
    (angle - 90.0).abs() <= 45.0
}

/// `Vector::Elevation` (0x004EE5A0) of `to - from`, in degrees, signed ([`crate::math::angle::elevation`]).
fn elevation(from: Vec3, to: Vec3) -> f32 {
    (to - from).elevation()
}

/// The swing's first-run tests after the target is found: striking reach, then the elevation, then `Combat::LineOfSight`
/// (0x0067C750, [`attack_sight_ray`] through `Data::attack_line_of_sight`; seen where the host has no collision). The elevation
/// (0x007A88AF-0x007A88FE) is of the target's position less the attacker's (both +0x120, not the striking point),
/// normalized (0x00451A30): `Vector::Elevation` (0x004EE5A0) is atan2(z, h) × 57.29582595825195 (the double at
/// 0x00AF0E50), its FABS compared with 60; more fails.
fn swing_may_strike(f: &Functions<'_>, attacker: u32, target: u32) -> bool {
    if !in_striking_reach(f, attacker, target) {
        return false;
    }
    let (Some(a), Some(t)) = (f.world.get(attacker), f.world.get(target)) else {
        return false;
    };
    if elevation(a.position, t.position).abs() > MOST_ELEVATION {
        return false;
    }
    // 0x007A8913 `JZ`: the swing's sight, `LineOfSight(attacker, target, targetId, 0)`.
    let Some(ray) = attack_sight_ray(f, attacker, target) else {
        return false;
    };
    f.data
        .and_then(|d| d.attack_line_of_sight(ray.from, ray.to, target, ray.end, ray.mask))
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
    crate::game::performing::blend_length(ms, crate::game::performing::BLEND_CODE_FIFTH)
}

/// [`SwingTiming`] for a clip of `length` seconds (none: the creature has none to play) and the scripts' attack time in
/// whole milliseconds (not above 0: not set; `SetAttackDuration` stores `trunc(seconds x 1000.0)`, 0x00659D30, kept by
/// [`crate::game::combat::combat_data::CombatData`]). The clip's length is its node's in milliseconds (`AnimationLength`,
/// `ftol`, [`crate::ai::ai_slice::ms_of`]). `PlayAttackAnimationRow` (0x006A41A0, read
/// 2026-11-06) gates the scripts' time by its value alone (`[+0xC60]+0x64 > 0`), whatever the creature: with it the fade is
/// `BlendLength(D)`, the speed `(L - BlendLength(D)) / D` and the swing lasts `D`; without it the fade is `BlendLength(L)`,
/// the speed 1 and the swing lasts `L - BlendLength(L)` ([`blend_length_ms`]).
pub fn swing_timing(attack_duration_ms: i32, length: Option<f32>, fallback: f32) -> SwingTiming {
    let whole = |seconds: f32| crate::ai::ai_slice::ms_of(seconds) as i32;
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
        e.objects = vec![attacker, target];
        e.ints = vec![hand.result, hand.effect];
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TABLE_APPEARANCE;
    use crate::game::combat::attack::RESULT_MISS;
    use crate::game::combat::attack::attack_record::Hand;
    use crate::game::combat::attack::tests_support::Table;
    use crate::game::combat::attack::tests_support::command_result;
    use crate::game::combat::attack::tests_support::fight;
    use crate::game::combat::attack::tests_support::impact_effect;
    use crate::game::combat::attack::tests_support::kept_effect;
    use crate::game::combat::attack::tests_support::pending;
    use crate::game::combat::attack::tests_support::pending_ran;
    use crate::game::combat::attack::tests_support::shot;
    use crate::game::combat::attack::tests_support::swing_of;
    use crate::game::combat::attack::tests_support::turn_scene;
    use crate::game::combat::projectile::RESULT_BLOCKED;
    use crate::game::effects::EFFECT;
    use crate::game::effects::EffectData;
    use crate::game::swing::SWING_SECONDS;
    use crate::math::Quat;
    use crate::math::Vec2;
    use crate::scripting::commands::names::GET_ATTACK_IMPACT_DAMAGE_EFFECT;
    use crate::scripting::machine::Op;
    use crate::scripting::value::Engine;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value;
    use crate::world::state::engine_structures::EngineData;
    use crate::world::state::object::ObjectType;

    #[test]
    fn pending_reads_back_the_results() {
        let (mut world, mut scripts, attacker, target) = fight(1, RESULT_MISS);
        let swing = pending(&mut world, &mut scripts, attacker, target).unwrap();
        // The hit keeps its effect under the effect's own id (0x0065DE40: +0x20); the miss writes none and keeps the -1 its
        // record was made with (0x00697220); both aimed at the command's target.
        let kept_id = swing.hands[0].effect;
        assert!(kept_id > 0);
        assert_eq!((swing.hands[0].result, swing.hands[0].target), (1, target));
        assert_eq!(
            swing.hands[1],
            Hand {
                result: RESULT_MISS,
                target,
                effect: -1
            }
        );
        assert_eq!(world.get(attacker).unwrap().creature.combat.attack_duration_ms(), 1250);
        assert!(!swing.missed());
        // GetAttackImpactDamageEffect(attacker, kept_id) is the main hand's impact, 5 damage.
        let stack = crate::game::combat::tests::call(
            &mut world,
            attacker,
            GET_ATTACK_IMPACT_DAMAGE_EFFECT,
            &[Value::Object(attacker), Value::Int(kept_id)],
        );
        let Value::Engine(Engine { kind: EFFECT, id }) = stack[0] else {
            panic!("{stack:?}")
        };
        let Some(EngineData::Effect(e)) = world.engine(id) else {
            panic!("no effect")
        };
        assert_eq!(e.script.floats, [5.0]);
        // Fetched, it is gone: a second impact for the same effect finds an empty one.
        let again = crate::game::combat::tests::call(
            &mut world,
            attacker,
            GET_ATTACK_IMPACT_DAMAGE_EFFECT,
            &[Value::Object(attacker), Value::Int(kept_id)],
        );
        let Value::Engine(Engine { id, .. }) = again[0] else {
            panic!()
        };
        assert!(matches!(world.engine(id), Some(EngineData::Effect(e)) if *e == EffectData::default()));
        // An id not kept is an empty effect.
        let stack = crate::game::combat::tests::call(
            &mut world,
            attacker,
            GET_ATTACK_IMPACT_DAMAGE_EFFECT,
            &[Value::Object(attacker), Value::Int(kept_id + 100)],
        );
        let Value::Engine(Engine { id, .. }) = stack[0] else {
            panic!()
        };
        assert!(matches!(world.engine(id), Some(EngineData::Effect(e)) if *e == EffectData::default()));
    }

    /// `ForScript_GetAttackImpactDamageEffect` (0x007C3770): the effect found is taken out of the kept list
    /// (`VectorRemoveValue` 0x004E9640, called at 0x007C3790), so a second ask for its id finds none.
    #[test]
    fn get_attack_impact_damage_effect_0x007c3770_takes_the_effect_out() {
        let (mut world, _, attacker, _) = fight(1, 0);
        let e = kept_effect(7, 5.0);
        world
            .get_mut(attacker)
            .unwrap()
            .creature
            .combat
            .store_impact_effect(e.clone());
        assert_eq!(impact_effect(&mut world, attacker, 7), e);
        assert!(
            world
                .get(attacker)
                .unwrap()
                .creature
                .combat
                .impact_effects()
                .all(|k| k.id != 7)
        );
        assert_eq!(impact_effect(&mut world, attacker, 7), EffectData::default());
    }

    #[test]
    fn pending_fails_without_a_result_or_a_living_target() {
        let (mut world, mut scripts, attacker, target) = fight(0, 0);
        assert_eq!(pending(&mut world, &mut scripts, attacker, target), Err(FAILED));
        // A deathblow fails the swing (GetSwingResults false, 0x006A4100): the -2 a player sees is the clear the scripts'
        // CommandDeathBlow in front makes.
        let (mut world, mut scripts, attacker, target) = fight(RESULT_DEATHBLOW, 0);
        assert_eq!(pending(&mut world, &mut scripts, attacker, target), Err(FAILED));
        let (mut world, mut scripts, attacker, target) = fight(1, 0);
        world.set_dead_for_test(target, true);
        assert_eq!(
            pending(&mut world, &mut scripts, attacker, target),
            Err(TARGET_DESTROYED)
        );
        world.destroy(target);
        assert_eq!(
            pending(&mut world, &mut scripts, attacker, target),
            Err(TARGET_DESTROYED)
        );
    }

    #[test]
    fn impacts_queued_per_hand() {
        let (mut world, mut scripts, attacker, target) = fight(2, 1);
        let swing = pending(&mut world, &mut scripts, attacker, target).unwrap();
        world.now = 3.0;
        attack_impact(&mut world, attacker, target, &swing);
        let mut events = Vec::new();
        while let Some((to, q)) = world.next_due_to() {
            assert_eq!(to, attacker);
            events.push(q.event);
        }
        let ints: Vec<_> = events.iter().map(|e| (e.kind, e.ints.clone())).collect();
        let ids = swing.hands.map(|h| h.effect);
        assert_eq!(
            ints,
            [(ATTACK_IMPACT, vec![2, ids[0]]), (ATTACK_IMPACT, vec![1, ids[1]])]
        );
        assert!(
            events
                .iter()
                .all(|e| e.creator == attacker && e.target == target && e.objects == [attacker, target])
        );
    }

    /// The swing's first-run failures (0x007A87C0) answer -1 at once, before the scripts run: a dead attacker, a target
    /// out of striking reach (0x007A88A9), more than 60 degrees of elevation (0x007A88FE), no line of sight (0x007A8913); a dead
    /// target is -7 first (0x007A8899; one gone, 0x007A888A, the same). After the scripts, hands that both read 0 fail
    /// `GetSwingResults` (0x007A8963 not taken): -1.
    #[test]
    fn the_swings_first_run_fails_at_once() {
        let run = |world: &mut World, scripts: &mut Table, sight: bool, attacker, target| {
            let mut f = Functions::new(world);
            f.scripts = Some(scripts);
            // The swing's first run asks the attack's own sight test at a creature (0x0067C750).
            let data = crate::test_support::Collision {
                line_of_sight: Some(sight),
                attack_line_of_sight: Some(sight),
                ..crate::test_support::Collision::default()
            };
            f.data = Some(&data);
            attack_pending(&mut f, attacker, target, false)
        };
        let (mut world, mut scripts, attacker, target) = fight(1, 0);
        assert!(run(&mut world, &mut scripts, true, attacker, target).is_ok());
        assert_eq!(run(&mut world, &mut scripts, false, attacker, target), Err(FAILED));
        world.get_mut(target).unwrap().position = Vec3::new(2.0, 0.0, 10.0);
        assert_eq!(run(&mut world, &mut scripts, true, attacker, target), Err(FAILED));
        world.get_mut(target).unwrap().position = Vec3::new(2.0, 0.0, 1.0);
        assert!(run(&mut world, &mut scripts, true, attacker, target).is_ok());
        world.get_mut(target).unwrap().position = Vec3::new(30.0, 0.0, 0.0);
        assert_eq!(run(&mut world, &mut scripts, true, attacker, target), Err(FAILED));
        world.set_dead_for_test(target, true);
        assert_eq!(
            run(&mut world, &mut scripts, true, attacker, target),
            Err(TARGET_DESTROYED)
        );
        world.set_dead_for_test(target, false);
        world.set_dead_for_test(attacker, true);
        assert_eq!(run(&mut world, &mut scripts, true, attacker, target), Err(FAILED));
        let (mut world, mut scripts, attacker, target) = fight(0, 0);
        assert_eq!(run(&mut world, &mut scripts, true, attacker, target), Err(FAILED));
    }

    /// The swing's lunge is only at a creature (0x007A8AA7) that is not itself lunging at this attacker: a target with no
    /// combat block (0x007A8AB4) or another attack target (0x007A8AC7) is lunged at, one lunging at the attacker
    /// (0x007A8AD2) is not; within 0.25 m of the place (0x007A8B44) there is none. The swing's own tests before it are its
    /// attacker's on every run (0x007A8867's wait comes after them, `swing_run_failure`); the attacker's second cast
    /// (0x007A892C) is the first's, the clip row is the table's pick (0x007A8A2D) and a swing of no time (0x007A8A88) has no
    /// lunge: the host's play.
    #[test]
    fn the_lunge_spares_a_target_lunging_back() {
        let open = |_: Vec2, _: f32| Some(0.0);
        let (mut world, _, attacker, target) = fight(1, 0);
        world.get_mut(attacker).unwrap().position = Vec3::new(-1.9, 0.0, 0.0);
        world.get_mut(attacker).unwrap().set_facing(-90.0);
        world
            .get_mut(target)
            .unwrap()
            .creature
            .combat
            .set_attack_target(Some(attacker));
        world.get_mut(target).unwrap().creature.root_motion.run_without_clip();
        assert_eq!(
            swing_lunge(
                &mut Functions::new(&mut world),
                attacker,
                target,
                crate::game::combat::melee_ring::RingFit::By(&open)
            ),
            Ok(None)
        );
        world.get_mut(target).unwrap().creature.combat.set_attack_target(None);
        assert!(
            swing_lunge(
                &mut Functions::new(&mut world),
                attacker,
                target,
                crate::game::combat::melee_ring::RingFit::By(&open)
            )
            .unwrap()
            .is_some()
        );
        let area = world.get(attacker).unwrap().area;
        let chest = world.add(ObjectType::Placeable, "chest", "chest", area, Vec3::new(2.0, 0.0, 0.0));
        assert_eq!(
            swing_lunge(
                &mut Functions::new(&mut world),
                attacker,
                chest,
                crate::game::combat::melee_ring::RingFit::By(&open)
            ),
            Ok(None)
        );
    }

    /// The swing's elevation is of the target's position, not of its striking point (0x007A88AF): signed by the
    /// height, compared by its size.
    #[test]
    fn the_swings_elevation_is_position_to_position() {
        assert!((elevation(Vec3::ZERO, Vec3::new(1.0, 0.0, 1.0)) - 45.0).abs() < 1e-4);
        assert!((elevation(Vec3::ZERO, Vec3::new(1.0, 0.0, -1.0)) + 45.0).abs() < 1e-4);
        assert!((elevation(Vec3::new(1.0, 1.0, 0.0), Vec3::new(1.0, 1.0, 2.0)) - 90.0).abs() < 1e-4);
    }

    #[test]
    fn a_humanoids_swing_lasts_the_scripts_time_and_the_clip_is_fitted_to_it() {
        // Alistair: a clip of 2.4 s fitted to 1.9 s: the speed takes the fade's fifth off the clip.
        // The times are whole milliseconds (0x00659D30's trunc): 1.5 s and 2.5 s are exact.
        let t = swing_timing(1500, Some(2.5), 1.5);
        assert!((t.seconds - 1.5).abs() < 1e-6 && (t.fade.unwrap() - 0.3).abs() < 1e-6);
        assert!((t.speed - (2.5 - 0.3) / 1.5).abs() < 1e-6);
        // BlendLength (0x00694FE0) truncates the fifth: 1999 ms gives 399, not 399.8.
        assert_eq!(blend_length_ms(1999), 399);
    }

    /// Without the scripts' time the swing is the clip less its fade of a fifth (0x006A41A0); a time set is taken whatever the
    /// creature is (the gate is the time's value alone).
    #[test]
    fn a_swing_without_the_scripts_time_is_the_clips_less_a_fifth() {
        let t = swing_timing(0, Some(2.0), 1.5);
        assert!((t.seconds - 1.6).abs() < 1e-6 && t.speed == 1.0 && (t.fade.unwrap() - 0.4).abs() < 1e-6);
        assert_eq!(swing_timing(1000, Some(2.0), 1.5).seconds, 1.0);
        // No clip at all: the time asked for, else the fallback, and no fade.
        assert_eq!(swing_timing(1000, None, 1.5).seconds, 1.0);
        assert_eq!(swing_timing(0, None, 1.5).seconds, 1.5);
        assert_eq!(swing_timing(0, None, 1.5).seconds, 1.5);
        assert_eq!(swing_timing(0, None, 1.5).fade, None);
    }

    /// The gate is the duration's value alone (0x006A41FE `JLE`): 0 or below is no duration, the clip's own timing.
    #[test]
    fn a_duration_not_above_zero_is_no_duration() {
        let none = swing_timing(0, Some(2.0), SWING_SECONDS);
        assert_eq!(swing_timing(0, Some(2.0), SWING_SECONDS), none);
        assert_eq!(swing_timing(-1000, Some(2.0), SWING_SECONDS), none);
        // A thousandth is a whole millisecond above 0: taken.
        let d = swing_timing(1, Some(2.0), SWING_SECONDS);
        assert!((d.seconds - 0.001).abs() < 1e-6, "{d:?}");
    }

    /// The fade is handed over as the rate 1000.0 over its milliseconds (0x006A423E), so it lasts exactly the blend's
    /// milliseconds; a clip of 4 ms has a blend of 0 ms, an instant fade.
    #[test]
    fn a_swings_fade_lasts_the_blends_milliseconds() {
        let t = swing_timing(0, Some(1.0), SWING_SECONDS);
        assert!(
            (t.fade.unwrap() - blend_length_ms(1000) as f32 / 1000.0).abs() < 1e-6,
            "{t:?}"
        );
        let tiny = swing_timing(0, Some(0.004), SWING_SECONDS);
        assert_eq!(blend_length_ms(4), 0);
        assert_eq!(tiny.fade, Some(0.0));
        assert!((tiny.seconds - 0.004).abs() < 1e-6, "{tiny:?}");
    }

    /// The times are whole milliseconds and the fifth truncates toward 0 (0x00694FE0): a 1999 ms clip fades 399 ms and lasts
    /// 1600 ms, as a 2000 ms clip does (400 and 1600).
    #[test]
    fn a_swings_fifth_truncates_in_whole_milliseconds() {
        assert_eq!(blend_length_ms(1999), 399);
        assert_eq!(blend_length_ms(2000), 400);
        let odd = swing_timing(0, Some(1.9995), SWING_SECONDS);
        assert!((odd.fade.unwrap() - 0.399).abs() < 1e-6, "{odd:?}");
        assert!((odd.seconds - 1.6).abs() < 1e-6, "{odd:?}");
        let even = swing_timing(0, Some(2.0), SWING_SECONDS);
        assert!((even.seconds - 1.6).abs() < 1e-6, "{even:?}");
    }

    /// The two hands' results are animated as one (`Combat::MergeAttackResults` 0x0069F530): a critical is a hit, a lone
    /// backstab stays a backstab (its own row, 2006), a hit with a miss is a hit, and a mix the table has no row for is 0: no
    /// clip at all (`Swing` 0x007A8991 `JZ 0x007a8a7f`). Branches covered: 0x0069F555 (b 0), 0x0069F54C (a 0), 0x0069F563/
    /// 0x0069F567 (a 1), 0x0069F574/0x0069F579 (a 3), 0x0069F582 (a 4), the 0 tails; GetSwingResults 0x006A40F7, 0x006A4100/
    /// 0x006A4109 and 0x006A4133 (the dual wielder's bits).
    #[test]
    fn the_hands_results_merge_into_the_one_the_clip_is_picked_by() {
        assert_eq!(merge_attack_results(2, 0), 1);
        assert_eq!(merge_attack_results(9, 0), 9);
        assert_eq!(merge_attack_results(0, 3), 3);
        assert_eq!(merge_attack_results(1, 3), 1);
        assert_eq!(merge_attack_results(3, 2), 1);
        assert_eq!(merge_attack_results(3, 3), 3);
        assert_eq!(merge_attack_results(4, 3), 1);
        assert_eq!(merge_attack_results(1, 9), 0);
        assert_eq!(merge_attack_results(9, 1), 0);
        assert_eq!(merge_attack_results(5, 1), 0);
        // The swing fails with no result or a deathblow in either hand (GetSwingResults 0x006A40D0); a dual wielder's mask
        // names the hands that attacked, any other creature's is 3.
        assert_eq!(
            swing_results(0, 0, crate::game::combat::combat_data::WeaponStyle::None),
            None
        );
        assert_eq!(
            swing_results(
                1,
                RESULT_DEATHBLOW,
                crate::game::combat::combat_data::WeaponStyle::of_number(2)
            ),
            None
        );
        assert_eq!(
            swing_results(9, 0, crate::game::combat::combat_data::WeaponStyle::of_number(1)),
            Some((9, 3))
        );
        assert_eq!(
            swing_results(0, 2, crate::game::combat::combat_data::WeaponStyle::of_number(2)),
            Some((1, 2))
        );
        assert_eq!(
            swing_results(5, 0, crate::game::combat::combat_data::WeaponStyle::of_number(2)),
            Some((5, 0))
        );
    }

    /// 0x006A40F1-0x006A40F7: both hands 0 answer false (0x006A418A `XOR AL, AL`), whatever the weapon style.
    #[test]
    fn get_swing_results_0x006a40d0_fails_with_both_hands_empty() {
        for style in [0, 1, 2, 3] {
            assert_eq!(
                swing_results(0, 0, crate::game::combat::combat_data::WeaponStyle::of_number(style)),
                None,
                "style {style}"
            );
        }
    }

    /// 0x006A40FD and 0x006A4106 `CMP ESI|EDI, 0x4; JZ 0x006a418a`: a deathblow in either hand fails, whatever the other is.
    #[test]
    fn get_swing_results_0x006a40d0_fails_with_a_deathblow_in_either_hand() {
        for other in [0, 1, 2, RESULT_MISS, RESULT_DEATHBLOW, RESULT_BLOCKED, 9] {
            for style in [0, 2] {
                assert_eq!(
                    swing_results(
                        RESULT_DEATHBLOW,
                        other,
                        crate::game::combat::combat_data::WeaponStyle::of_number(style)
                    ),
                    None,
                    "main 4, off {other}"
                );
                assert_eq!(
                    swing_results(
                        other,
                        RESULT_DEATHBLOW,
                        crate::game::combat::combat_data::WeaponStyle::of_number(style)
                    ),
                    None,
                    "main {other}, off 4"
                );
            }
        }
    }

    /// 0x006A4177 `CALL MergeAttackResults` (0x0069F530), stored at 0x006A4182: the answer's result is the hands' merge, a lone
    /// hand's standing (a backstab 9 with no off hand stays 9).
    #[test]
    fn get_swing_results_0x006a40d0_answers_the_merged_result() {
        for (main, off) in [
            (1, 0),
            (9, 0),
            (0, 9),
            (0, RESULT_MISS),
            (1, RESULT_MISS),
            (RESULT_MISS, RESULT_MISS),
            (1, 9),
            (RESULT_BLOCKED, 0),
        ] {
            assert_eq!(
                swing_results(main, off, crate::game::combat::combat_data::WeaponStyle::None).map(|(result, _)| result),
                Some(merge_attack_results(main, off)),
                "{main} {off}"
            );
        }
        assert_eq!(
            swing_results(9, 0, crate::game::combat::combat_data::WeaponStyle::None),
            Some((9, 3))
        );
        assert_eq!(
            swing_results(
                RESULT_MISS,
                RESULT_MISS,
                crate::game::combat::combat_data::WeaponStyle::None
            ),
            Some((RESULT_MISS, 3))
        );
        assert_eq!(
            swing_results(1, 9, crate::game::combat::combat_data::WeaponStyle::None),
            Some((0, 3)),
            "a hit beside a backstab merges to 0"
        );
    }

    /// 0x006A410B and 0x006A4115: a 2 (a critical) counts as 1 before the merge and the hand bits.
    #[test]
    fn get_swing_results_0x006a40d0_counts_a_critical_as_a_hit() {
        assert_eq!(
            swing_results(2, 0, crate::game::combat::combat_data::WeaponStyle::None),
            Some((1, 3))
        );
        assert_eq!(
            swing_results(2, RESULT_MISS, crate::game::combat::combat_data::WeaponStyle::None),
            swing_results(1, RESULT_MISS, crate::game::combat::combat_data::WeaponStyle::None)
        );
        assert_eq!(
            swing_results(2, 2, crate::game::combat::combat_data::WeaponStyle::of_number(2)),
            Some((1, 3))
        );
        assert_eq!(
            swing_results(
                RESULT_BLOCKED,
                2,
                crate::game::combat::combat_data::WeaponStyle::of_number(2)
            ),
            Some((0, 2)),
            "the off hand's 2 sets bit 1"
        );
    }

    /// 0x006A4125 `MOV [EDX], 0x3` and 0x006A4133 `JNZ 0x006a4173`: a creature whose weapon style is not 2 has mask 3, every
    /// hand, whatever its hands' results.
    #[test]
    fn get_swing_results_0x006a40d0_mask_is_every_hand_but_for_dual_weapons() {
        for style in [0, 1, 3, 4] {
            for (main, off) in [(1, 0), (0, 1), (RESULT_BLOCKED, 0), (0, RESULT_BLOCKED), (9, 9)] {
                assert_eq!(
                    swing_results(
                        main,
                        off,
                        crate::game::combat::combat_data::WeaponStyle::of_number(style)
                    )
                    .map(|(_, mask)| mask),
                    Some(3),
                    "style {style}: {main} {off}"
                );
            }
        }
    }

    /// `GetWeaponStyle` (0x006A3C30, at 0x006A412B) reads the combat block's +0x5C when asked: the swing's key follows the
    /// creature's weapon style as it is now, so a creature whose set changed to two weapons gets the per-hand mask.
    #[test]
    fn get_swing_results_0x006a40d0_reads_the_weapon_style_as_it_is_now() {
        let (mut world, _, attacker, _) = fight(1, 0);
        // A main hand's hit with the off hand idle: the merge is 1 (0x0069F555), only the mask follows the style.
        let swing = swing_of(1);
        let key = |world: &World| swing_key(&swing, 0, world.get(attacker).unwrap().creature.combat.weapon_style());
        assert_eq!(key(&world), (1, 3));
        world
            .get_mut(attacker)
            .unwrap()
            .creature
            .combat
            .set_weapon_set(crate::game::combat::combat_data::WeaponSet::DualWield);
        assert_eq!(key(&world), (1, 1));
        world
            .get_mut(attacker)
            .unwrap()
            .creature
            .combat
            .set_weapon_set(crate::game::combat::combat_data::WeaponSet::TwoHanded);
        assert_eq!(key(&world), (1, 3));
    }

    /// A false answer writes neither result nor mask (0x006A418A returns before 0x006A4125): the swing's key is result 0
    /// over mask 3, which plays nothing, even for a dual wielder.
    #[test]
    fn get_swing_results_0x006a40d0_a_failure_leaves_the_key_empty() {
        let mut swing = swing_of(RESULT_DEATHBLOW);
        swing.hands[1].result = 1;
        assert_eq!(
            swing_key(&swing, 0, crate::game::combat::combat_data::WeaponStyle::of_number(2)),
            (0, 3)
        );
        let mut empty = swing_of(0);
        empty.hands[1].result = 0;
        assert_eq!(
            swing_key(&empty, 0, crate::game::combat::combat_data::WeaponStyle::of_number(2)),
            (0, 3)
        );
        assert_eq!(
            swing_key(&empty, 0, crate::game::combat::combat_data::WeaponStyle::None),
            (0, 3)
        );
    }

    /// A forced result (CommandAttack's nForcedResult) plays that result and runs no COMMAND_PENDING, so no roll is made and the
    /// records stay empty: the swing deals no damage (`Swing` 0x007A893E `JNZ 0x007a8980`, 0x007A8984 the mask 3). A shot's
    /// forced result is its main hand's (`ShotPending` 0x007A6554 `JNZ 0x007a663a`, 0x007A6641).
    #[test]
    fn a_forced_attack_rolls_nothing_and_strikes_with_no_record() {
        for ranged in [false, true] {
            let (mut world, mut scripts, attacker, target) = fight(1, 0);
            world.get_mut(attacker).unwrap().current.as_mut().unwrap().ints = vec![RESULT_MISS];
            let mut f = Functions::new(&mut world);
            f.scripts = Some(&mut scripts);
            let swing = attack_pending(&mut f, attacker, target, ranged).unwrap();
            assert_eq!(
                f.world.get(attacker).unwrap().creature.combat.attack_duration_ms(),
                0,
                "the scripts did not run"
            );
            assert_eq!(
                swing_key(
                    &swing,
                    forced_result(&world, attacker),
                    crate::game::combat::combat_data::WeaponStyle::None
                ),
                (RESULT_MISS, 3)
            );
            let main = world.get(attacker).unwrap().creature.attack.hands[0].result;
            assert_eq!(main, if ranged { RESULT_MISS } else { 0 }, "ranged {ranged}");
        }
    }

    /// A shot's step tests the shooter as the swing does, with its own codes (ShotPending 0x007A6490): −3 for a dead shooter,
    /// −8 where it may not fight; then only the command's result decides, not the hands'. Branches: 0x007A6502 (`JZ 0x007a6677`,
    /// −3), 0x007A6512 (−8), 0x007A65FC (`JZ 0x007a6645`, −1).
    #[test]
    fn a_shot_refuses_a_dead_or_disabled_shooter_and_reads_only_the_command_result() {
        let run = |world: &mut World, scripts: &mut Table, attacker, target| {
            let mut f = Functions::new(world);
            f.scripts = Some(scripts);
            attack_pending(&mut f, attacker, target, true)
        };
        let (mut world, mut scripts, attacker, target) = fight(0, 0);
        world.get_mut(attacker).unwrap().command_result = 1;
        assert!(
            run(&mut world, &mut scripts, attacker, target).is_ok(),
            "no hand set, the command result 1"
        );
        world.get_mut(attacker).unwrap().command_result = 0;
        assert_eq!(run(&mut world, &mut scripts, attacker, target), Err(FAILED));
        world.get_mut(attacker).unwrap().effects.push(EffectData {
            flags: FLAG_SWING_DISABLED,
            ..EffectData::default()
        });
        assert_eq!(
            run(&mut world, &mut scripts, attacker, target),
            Err(crate::game::combat::ability::DISABLED)
        );
        world.set_dead_for_test(attacker, true);
        assert_eq!(run(&mut world, &mut scripts, attacker, target), Err(NO_SHOOTER));
    }

    /// `ShotPending` 0x007A64ED: a shooter that is no creature (slot +0x10 null) answers -3 (0x007A6677) before anything else,
    /// so even with no target, and runs no event.
    #[test]
    fn shot_pending_0x007a6490_a_shooter_not_a_creature_is_minus_three() {
        let (mut world, mut scripts, _, target) = turn_scene(Vec3::new(2.0, 0.0, 0.0), command_result(1));
        let area = world.get(target).unwrap().area;
        let placeable = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        world.get_mut(placeable).unwrap().state.insert("health", 5);
        assert_eq!(shot(&mut world, &mut scripts, placeable, target), Err(NO_SHOOTER));
        assert_eq!(
            shot(&mut world, &mut scripts, placeable, OBJECT_INVALID),
            Err(NO_SHOOTER)
        );
        assert_eq!(shot(&mut world, &mut scripts, OBJECT_INVALID, target), Err(NO_SHOOTER));
    }

    /// 0x007A6502 before 0x007A6510 and 0x007A6530: a dead shooter answers -3 even disabled and with its target gone, and runs
    /// no event.
    #[test]
    fn shot_pending_0x007a6490_a_dead_shooter_is_minus_three_before_its_flags_and_target() {
        let (mut world, mut scripts, attacker, _) = turn_scene(Vec3::new(2.0, 0.0, 0.0), command_result(1));
        world.get_mut(attacker).unwrap().effects.push(EffectData {
            flags: FLAG_SWING_DISABLED,
            ..EffectData::default()
        });
        world.set_dead_for_test(attacker, true);
        assert_eq!(
            shot(&mut world, &mut scripts, attacker, OBJECT_INVALID),
            Err(NO_SHOOTER)
        );
        assert!(!pending_ran(&world, attacker));
    }

    /// 0x007A6510 `TEST AL, 0x4` before 0x007A6530: a living shooter with bit 4 of its effects' flags answers -8 even with
    /// its target gone, and runs no event.
    #[test]
    fn shot_pending_0x007a6490_a_disabled_shooter_is_minus_eight_before_its_target() {
        let (mut world, mut scripts, attacker, _) = turn_scene(Vec3::new(2.0, 0.0, 0.0), command_result(1));
        world.get_mut(attacker).unwrap().effects.push(EffectData {
            flags: FLAG_SWING_DISABLED,
            ..EffectData::default()
        });
        assert_eq!(
            shot(&mut world, &mut scripts, attacker, OBJECT_INVALID),
            Err(crate::game::combat::ability::DISABLED)
        );
        assert!(!pending_ran(&world, attacker));
    }

    /// 0x007A6530 `TEST EBX, EBX; JZ 0x007a665d`: a target that is no object answers -7 and runs no event.
    #[test]
    fn shot_pending_0x007a6490_a_target_gone_is_minus_seven() {
        let (mut world, mut scripts, attacker, _) = turn_scene(Vec3::new(2.0, 0.0, 0.0), command_result(1));
        assert_eq!(
            shot(&mut world, &mut scripts, attacker, OBJECT_INVALID),
            Err(TARGET_DESTROYED)
        );
        assert!(!pending_ran(&world, attacker));
    }

    /// 0x007A6538 `ForScript_IsDead` (0x00695300, health at or below 0, of whatever object the target is): a dead creature
    /// and a placeable with no health left answer -7 and run no event; a placeable with health is shot at.
    #[test]
    fn shot_pending_0x007a6490_a_dead_target_of_any_kind_is_minus_seven() {
        let (mut world, mut scripts, attacker, target) = turn_scene(Vec3::new(2.0, 0.0, 0.0), command_result(1));
        crate::test_support::set_health(&mut world, target, 0.0);
        assert_eq!(shot(&mut world, &mut scripts, attacker, target), Err(TARGET_DESTROYED));
        let area = world.get(target).unwrap().area;
        let placeable = world.add(ObjectType::Placeable, "p", "p", area, Vec3::new(2.0, 0.0, 0.0));
        world.get_mut(placeable).unwrap().state.insert("health", 0);
        assert_eq!(
            shot(&mut world, &mut scripts, attacker, placeable),
            Err(TARGET_DESTROYED)
        );
        assert!(!pending_ran(&world, attacker));
        world.get_mut(placeable).unwrap().state.insert("health", 3);
        assert!(shot(&mut world, &mut scripts, attacker, placeable).is_ok());
        assert!(pending_ran(&world, attacker));
    }

    /// The swing asks the same `ForScript_IsDead` (0x007A8892, `JNZ 0x007a8bf8`) of any object: a placeable with no health
    /// left is -7 to it, as are a dead creature and a target that is no object (0x007A888A); none of them runs the scripts.
    #[test]
    fn swing_0x007a87c0_a_placeable_with_no_health_is_minus_seven() {
        let (mut world, mut scripts, attacker, target) = turn_scene(Vec3::new(2.0, 0.0, 0.0), command_result(1));
        let area = world.get(target).unwrap().area;
        let placeable = world.add(ObjectType::Placeable, "p", "p", area, Vec3::new(1.0, 0.0, 0.0));
        world.get_mut(placeable).unwrap().state.insert("health", 0);
        assert_eq!(
            pending(&mut world, &mut scripts, attacker, placeable),
            Err(TARGET_DESTROYED)
        );
        assert_eq!(
            pending(&mut world, &mut scripts, attacker, OBJECT_INVALID),
            Err(TARGET_DESTROYED)
        );
        crate::test_support::set_health(&mut world, target, 0.0);
        assert_eq!(
            pending(&mut world, &mut scripts, attacker, target),
            Err(TARGET_DESTROYED)
        );
        assert!(!pending_ran(&world, attacker));
    }

    /// `Swing` 0x007A880B and 0x007A8820 (`JZ 0x007a8965`, -1), on every run: an attacker that is no creature, no object or a
    /// dead creature fails -1, not the shot's -3.
    #[test]
    fn swing_0x007a87c0_an_attacker_not_a_creature_or_dead_is_minus_one() {
        let (mut world, mut scripts, attacker, target) = fight(1, 0);
        let area = world.get(attacker).unwrap().area;
        let chest = world.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
        world.get_mut(chest).unwrap().state.insert("health", 5);
        assert_eq!(swing_run_failure(&Functions::new(&mut world), chest), Some(FAILED));
        assert_eq!(
            swing_run_failure(&Functions::new(&mut world), OBJECT_INVALID),
            Some(FAILED)
        );
        assert_eq!(swing_run_failure(&Functions::new(&mut world), attacker), None);
        assert_eq!(pending(&mut world, &mut scripts, chest, target), Err(FAILED));
        world.set_dead_for_test(attacker, true);
        assert_eq!(swing_run_failure(&Functions::new(&mut world), attacker), Some(FAILED));
        assert_eq!(pending(&mut world, &mut scripts, attacker, target), Err(FAILED));
    }

    /// 0x007A8830 (`TEST AL, 0x4`, -8): a living attacker with bit 4 of its effects' flags fails -8, before its target is looked
    /// at (a target gone is still -8).
    #[test]
    fn swing_0x007a87c0_a_disabled_attacker_is_minus_eight_before_its_target() {
        let (mut world, mut scripts, attacker, _) = fight(1, 0);
        world.get_mut(attacker).unwrap().effects.push(EffectData {
            flags: FLAG_SWING_DISABLED,
            ..EffectData::default()
        });
        assert_eq!(
            swing_run_failure(&Functions::new(&mut world), attacker),
            Some(crate::game::combat::ability::DISABLED)
        );
        assert_eq!(
            pending(&mut world, &mut scripts, attacker, OBJECT_INVALID),
            Err(crate::game::combat::ability::DISABLED)
        );
    }

    /// 0x007A88A9 (`InStrikingReach` false, `JZ 0x007a8965`): a target out of striking reach fails -1 before the scripts run, so
    /// its records stay as they were.
    #[test]
    fn swing_0x007a87c0_out_of_striking_reach_is_minus_one_without_the_scripts() {
        let (mut world, mut scripts, attacker, target) = fight(1, 0);
        world.get_mut(target).unwrap().position = Vec3::new(30.0, 0.0, 0.0);
        assert_eq!(pending(&mut world, &mut scripts, attacker, target), Err(FAILED));
        assert_eq!(world.get(attacker).unwrap().creature.attack.hands[0].result, 0);
    }

    /// 0x007A88E9 `FABS`, 0x007A88F3 `FCOMP` with 60, 0x007A88FE `TEST AH, 0x41; JZ`: an elevation of the target's position over
    /// 60 degrees, above or below, fails -1; under it the swing goes on.
    #[test]
    fn swing_0x007a87c0_more_than_sixty_degrees_of_elevation_is_minus_one() {
        let height = |degrees: f32| 2.0 * degrees.to_radians().tan();
        for (z, ok) in [
            (height(59.0), true),
            (height(61.0), false),
            (-height(61.0), false),
            (-height(59.0), true),
        ] {
            let (mut world, mut scripts, attacker, target) = fight(1, 0);
            world.get_mut(target).unwrap().position = Vec3::new(2.0, 0.0, z);
            let got = pending(&mut world, &mut scripts, attacker, target);
            assert_eq!(got.is_ok(), ok, "z {z}: {got:?}");
            if !ok {
                assert_eq!(got, Err(FAILED));
            }
        }
    }

    /// 0x007A8B31 `Vector3::Magnitude` of the attacker's place less its ring place, all three axes: an attacker straight under
    /// its place, a metre below it, is off it and lunges.
    #[test]
    fn swing_0x007a87c0_the_lunges_least_distance_is_in_three_dimensions() {
        let raised = |_: Vec2, _: f32| Some(1.0);
        let (mut world, _, attacker, target) = fight(1, 0);
        world.get_mut(attacker).unwrap().position = Vec3::new(-1.9, 0.0, 0.0);
        world.get_mut(attacker).unwrap().set_facing(-90.0);
        let mut f = crate::world::game::human_spaces(&mut world);
        let spot = swing_lunge(
            &mut f,
            attacker,
            target,
            crate::game::combat::melee_ring::RingFit::By(&raised),
        )
        .unwrap()
        .expect("a lunge");
        assert!((spot.z - 1.0).abs() < 1e-6, "the place stands on the cell: {spot:?}");
        let under = Vec3::new(spot.x, spot.y, 0.0);
        world.get_mut(attacker).unwrap().position = under;
        world.get_mut(attacker).unwrap().creature.root_motion.clear_flags();
        let f = crate::world::game::human_spaces(&mut world);
        let way = crate::game::combat::melee_ring::striking_point(&f, target, under) - spot;
        world.get_mut(attacker).unwrap().orientation = Vec3::new(way.x, way.y, 0.0).normalized();
        let mut f = crate::world::game::human_spaces(&mut world);
        assert!(
            swing_lunge(
                &mut f,
                attacker,
                target,
                crate::game::combat::melee_ring::RingFit::By(&raised)
            )
            .unwrap()
            .is_some()
        );
    }

    /// 0x007A8B8E `FCOMP double [0x00af7068]` (30), 0x007A8B99 `TEST AH, 0x5; JP`: the lunge starts with the facing 29 degrees
    /// off the way from the place to the strike point, and not at 31.
    #[test]
    fn swing_0x007a87c0_the_lunge_needs_the_facing_within_thirty_degrees() {
        let open = |_: Vec2, _: f32| Some(0.0);
        let (mut world, _, attacker, target) = fight(1, 0);
        let here = Vec3::new(-1.9, 0.0, 0.0);
        world.get_mut(attacker).unwrap().position = here;
        world.get_mut(attacker).unwrap().set_facing(-90.0);
        let mut f = crate::world::game::human_spaces(&mut world);
        let spot = swing_lunge(
            &mut f,
            attacker,
            target,
            crate::game::combat::melee_ring::RingFit::By(&open),
        )
        .unwrap()
        .expect("a lunge");
        let way = crate::game::combat::melee_ring::striking_point(&f, target, here) - spot;
        let bearing = way.to_angle();
        for (off, lunges) in [(29.0, true), (-29.0, true), (31.0, false), (-31.0, false)] {
            world.get_mut(attacker).unwrap().creature.root_motion.clear_flags();
            world.get_mut(attacker).unwrap().set_facing(bearing + off);
            let mut f = crate::world::game::human_spaces(&mut world);
            let got = swing_lunge(
                &mut f,
                attacker,
                target,
                crate::game::combat::melee_ring::RingFit::By(&open),
            )
            .unwrap();
            assert_eq!(got.is_some(), lunges, "{off} degrees off");
        }
        assert_eq!(LUNGE_CONE, 30.0);
    }

    /// 0x007A6554 `JNZ 0x007a663a`: a forced result runs no COMMAND_PENDING, so the command result is never asked
    /// (0x007A6643 `JMP 0x007a6602`): the shot goes on with the command result 0.
    #[test]
    fn shot_pending_0x007a6490_a_forced_shot_runs_no_event_and_ignores_the_command_result() {
        let (mut world, mut scripts, attacker, target) = fight(0, 0);
        world.get_mut(attacker).unwrap().current.as_mut().unwrap().ints = vec![RESULT_MISS];
        world.get_mut(attacker).unwrap().command_result = 0;
        let swing = shot(&mut world, &mut scripts, attacker, target).unwrap();
        assert_eq!(
            world.get(attacker).unwrap().creature.combat.attack_duration_ms(),
            0,
            "the scripts did not run"
        );
        assert_eq!(swing.hands[0].result, RESULT_MISS);
        assert_eq!(
            world.get(attacker).unwrap().creature.attack.hands[0].result,
            RESULT_MISS
        );
    }

    /// 0x007A6591..0x007A65EB: the shot's COMMAND_PENDING (0x23 at 0x007A659A) runs at once on the shooter's script, its
    /// creator the shooter (0x007A6591), ints 0 and 1 both 1 (0x007A65A7, 0x007A65B4), objects the shooter then the target
    /// (0x007A65C7, 0x007A65DF).
    #[test]
    fn shot_pending_0x007a6490_raises_command_pending_with_ones_and_shooter_then_target() {
        let (mut world, mut scripts, attacker, target) = turn_scene(Vec3::new(2.0, 0.0, 0.0), command_result(1));
        assert!(shot(&mut world, &mut scripts, attacker, target).is_ok());
        let locals = &world.get(attacker).unwrap().locals;
        assert_eq!(locals.ints.get("kind"), Some(&COMMAND_PENDING));
        assert_eq!(locals.objects.get("creator"), Some(&attacker));
        assert_eq!(locals.ints.get("i0"), Some(&1));
        assert_eq!(locals.ints.get("i1"), Some(&1));
        assert_eq!(locals.objects.get("o0"), Some(&attacker));
        assert_eq!(locals.objects.get("o1"), Some(&target));
        assert!(!pending_ran(&world, target));
    }

    /// 0x007A65F0 `CMP [ESI + 0x3d4], 0x1; SETZ`: only a command result of exactly 1, as the script set it, lets the shot go
    /// on; 0 or 2 answers -1 (0x007A6645). No hand's result is set here, so the shot that goes on has both hands at 0.
    #[test]
    fn shot_pending_0x007a6490_goes_on_only_for_a_command_result_of_one() {
        for (result, want) in [(1, true), (0, false), (2, false)] {
            let (mut world, mut scripts, attacker, target) =
                turn_scene(Vec3::new(2.0, 0.0, 0.0), command_result(result));
            let got = shot(&mut world, &mut scripts, attacker, target);
            assert!(pending_ran(&world, attacker));
            if want {
                let swing = got.unwrap();
                assert_eq!((swing.hands[0].result, swing.hands[1].result), (0, 0));
            } else {
                assert_eq!(got, Err(FAILED), "command result {result}");
            }
        }
    }

    /// The lunge's cone is `Vector3::AngleBetween`'s (0x004D4C90, the call at 0x007A8B89): the angle on the ground, neither
    /// vector's z read. A target standing well above the attacker is still straight ahead of it.
    #[test]
    fn the_lunges_cone_is_measured_on_the_ground() {
        let open = |_: Vec2, _: f32| Some(0.0);
        let (mut world, _, attacker, target) = fight(1, 0);
        world.get_mut(attacker).unwrap().position = Vec3::new(-1.9, 0.0, 0.0);
        world.get_mut(attacker).unwrap().set_facing(-90.0);
        // Fixture: high enough that the way from the ring place to the striking point is steeper than the cone is wide.
        world.get_mut(target).unwrap().position.z = 3.0;
        let mut f = crate::world::game::human_spaces(&mut world);
        let at = f.world.get(attacker).unwrap().position;
        let spot = swing_lunge(
            &mut f,
            attacker,
            target,
            crate::game::combat::melee_ring::RingFit::By(&open),
        )
        .unwrap()
        .expect("a lunge");
        let way = crate::game::combat::melee_ring::striking_point(&f, target, at) - spot;
        let steep = Vec3::X.angle_between_unit_degrees(way.normalized());
        assert!(steep > LUNGE_CONE, "the fixture's way is {steep} degrees off the level");
    }

    /// The side attack's angle is `AngleBetweenUnitDegrees` (0x004D4BF0, the call at 0x007A630F) of the orientation as the
    /// creature holds it (+0x130) and the way: an angle in space. A creature whose orientation is pitched up 60 degrees
    /// toward a target dead ahead has it 60 degrees off, within 45 of a right angle.
    #[test]
    fn the_side_attacks_angle_is_in_space_from_the_orientation_as_held() {
        const OGRE: crate::test_support::Tables = crate::test_support::Tables {
            ints: &[(TABLE_APPEARANCE, "HasTurnAttacks", crate::test_support::ANY, 1)],
            ..crate::test_support::Tables::NONE
        };
        let (mut world, _, attacker, target) = fight(1, 0);
        // The target at (2, 0) from the attacker at the origin.
        let wanted = |world: &mut World, orientation: Vec3| {
            world.get_mut(attacker).unwrap().orientation = orientation;
            let mut f = Functions::new(world);
            f.data = Some(&OGRE);
            turn_attack_wanted(&f, attacker, target)
        };
        assert!(!wanted(&mut world, Vec3::X), "dead ahead: a turn, not a side attack");
        let pitched = Quat::from_yaw_pitch_roll(-90.0, 60.0, 0.0).y_axis();
        assert!(
            (pitched.to_angle() + 90.0).abs() < 1e-3,
            "its bearing is still the target's"
        );
        assert!(wanted(&mut world, pitched), "60 degrees off in space");
    }

    /// The swing's lunge closes the gap to the attacker's ring place when it stands off it and faces the target (Swing
    /// 0x007A8A8E-0x007A8BA7): never at a place within 0.25 m, never facing away, never for a rooted attacker, and a ring with
    /// no room fails the swing −5. The lunge is the creature's until its command ends (EndShared clears +0xEA). Branches:
    /// 0x007A8B41 (0.25 m), 0x007A8B9C (30 degrees), 0x006A3C66 (DISABLE_MOVEMENT), 0x007A8B0C (−5).
    #[test]
    fn a_swing_lunges_to_its_ring_place_only_when_off_it_and_facing_the_target() {
        let open = |_: Vec2, _: f32| Some(0.0);
        let (mut world, _, attacker, target) = fight(1, 0);
        // The target at (2, 0); the attacker 1.9 m off along -x, facing +x (the engine angle -90).
        world.get_mut(attacker).unwrap().position = Vec3::new(-1.9, 0.0, 0.0);
        world.get_mut(attacker).unwrap().set_facing(-90.0);
        let mut f = crate::world::game::human_spaces(&mut world);
        let spot = swing_lunge(
            &mut f,
            attacker,
            target,
            crate::game::combat::melee_ring::RingFit::By(&open),
        )
        .unwrap()
        .expect("a lunge");
        assert!(
            (spot.x - 2.0).hypot(spot.y) < 2.0,
            "the place is on the target's ring: {spot:?}"
        );
        assert!(world.get(attacker).unwrap().creature.root_motion.is_lunging());
        // Facing away: none.
        world.get_mut(attacker).unwrap().creature.root_motion.clear_flags();
        world.get_mut(attacker).unwrap().set_facing(90.0);
        assert_eq!(
            swing_lunge(
                &mut crate::world::game::human_spaces(&mut world),
                attacker,
                target,
                crate::game::combat::melee_ring::RingFit::By(&open)
            ),
            Ok(None)
        );
        // Rooted: none.
        world.get_mut(attacker).unwrap().set_facing(-90.0);
        world.get_mut(attacker).unwrap().effects.push(EffectData {
            flags: FLAG_MOVEMENT_DISABLED,
            ..EffectData::default()
        });
        assert_eq!(
            swing_lunge(
                &mut crate::world::game::human_spaces(&mut world),
                attacker,
                target,
                crate::game::combat::melee_ring::RingFit::By(&open)
            ),
            Ok(None)
        );
        assert!(!world.get(attacker).unwrap().creature.root_motion.is_lunging());
        // Standing on the place: none.
        world.get_mut(attacker).unwrap().effects.clear();
        world.get_mut(attacker).unwrap().position = spot;
        assert_eq!(
            swing_lunge(
                &mut crate::world::game::human_spaces(&mut world),
                attacker,
                target,
                crate::game::combat::melee_ring::RingFit::By(&open)
            ),
            Ok(None)
        );
        // No room on the ring.
        world.get_mut(attacker).unwrap().position = Vec3::new(-1.9, 0.0, 0.0);
        assert_eq!(
            swing_lunge(
                &mut crate::world::game::human_spaces(&mut world),
                attacker,
                target,
                crate::game::combat::melee_ring::RingFit::By(&|_, _| None)
            ),
            Err(crate::game::swing::NO_SPACE)
        );
        // The command's end ends it.
        world.get_mut(attacker).unwrap().creature.root_motion.run_without_clip();
        let done = world.get_mut(attacker).unwrap().current.take().unwrap();
        world.end_shared_creature(attacker, &done, crate::game::commands::SUCCESSFUL);
        assert!(!world.get(attacker).unwrap().creature.root_motion.is_lunging());
    }

    /// `StartRootMotionLunge` (0x006A3C50, 0x006A3C64 `TEST AL, 0x1; JNZ`): only bit 1 of the attacker's effects flags
    /// (`GetEffectsFlags` 0x00A64740, [`FLAG_MOVEMENT_DISABLED`]) stops the lunge, whatever other bits are with it; other bits
    /// alone leave it to start and the attacker lunging (+0x6A, `IsRootMotionLunging` 0x006A3CB0).
    #[test]
    fn start_root_motion_lunge_0x006a3c50_only_disabled_movement_stops_it() {
        let open = |_: Vec2, _: f32| Some(0.0);
        let other = FLAG_MOVEMENT_DISABLED << 1;
        for (flags, lunges) in [
            (0, true),
            (other, true),
            (FLAG_MOVEMENT_DISABLED, false),
            (FLAG_MOVEMENT_DISABLED | other, false),
        ] {
            let (mut world, _, attacker, target) = fight(1, 0);
            world.get_mut(attacker).unwrap().position = Vec3::new(-1.9, 0.0, 0.0);
            world.get_mut(attacker).unwrap().set_facing(-90.0);
            world.get_mut(attacker).unwrap().effects.push(EffectData {
                flags,
                ..EffectData::default()
            });
            let got = swing_lunge(
                &mut crate::world::game::human_spaces(&mut world),
                attacker,
                target,
                crate::game::combat::melee_ring::RingFit::By(&open),
            );
            assert_eq!(got.unwrap().is_some(), lunges, "flags {flags}");
            assert_eq!(
                world.get(attacker).unwrap().creature.root_motion.is_lunging(),
                lunges,
                "flags {flags}"
            );
        }
    }

    /// A large creature with turn attacks (apr_base `HasTurnAttacks`, the ogre's) strikes to the side at a target 45 to 135
    /// degrees off its facing, both ends taken, and turns to face one before or behind it (`AttackPrepare` 0x007A6150 at
    /// 0x007A62C4); a creature without them always turns. Branches: 0x007A62CB (`JZ`, no turn attacks), 0x007A6342 (`JNP`,
    /// |angle - 90| <= 45).
    #[test]
    fn only_a_creature_with_turn_attacks_strikes_to_the_side_and_only_at_a_side_target() {
        const OGRE: crate::test_support::Tables = crate::test_support::Tables {
            ints: &[
                (TABLE_APPEARANCE, "HasTurnAttacks", 47, 1),
                (TABLE_APPEARANCE, "HasTurnAttacks", crate::test_support::ANY, 0),
            ],
            ..crate::test_support::Tables::NONE
        };
        let (mut world, _, attacker, target) = fight(1, 0);
        // The target at (2, 0) from the attacker at the origin.
        world.get_mut(attacker).unwrap().appearance = 47;
        let wanted = |world: &mut World, facing: f32| {
            world.get_mut(attacker).unwrap().set_facing(facing);
            let mut f = Functions::new(world);
            f.data = Some(&OGRE);
            turn_attack_wanted(&f, attacker, target)
        };
        // Facing +y (0): the target is 90 degrees off; facing +x (-90): ahead; facing -x (90): behind.
        assert!(wanted(&mut world, 0.0));
        assert!(!wanted(&mut world, -90.0));
        assert!(!wanted(&mut world, 90.0));
        assert!(wanted(&mut world, -44.5), "45.5 degrees off: a side attack");
        assert!(!wanted(&mut world, -47.0), "43 degrees off: a turn");
        world.get_mut(attacker).unwrap().appearance = 1;
        assert!(!wanted(&mut world, 0.0), "no turn attacks");
    }

    /// GetEventTarget(GetCurrentEvent()) stored on OBJECT_SELF as the local object "target" (126, SetLocalObject 73).
    fn record_target() -> Vec<Op> {
        vec![
            Op::Action {
                command: crate::scripting::commands::names::GET_CURRENT_EVENT,
                args: 0,
            },
            Op::Action {
                command: crate::scripting::commands::names::GET_EVENT_TARGET,
                args: 1,
            },
            Op::Const(Value::String("target".into())),
            Op::SelfObject,
            Op::Action {
                command: crate::scripting::commands::names::SET_LOCAL_OBJECT,
                args: 3,
            },
        ]
    }

    /// The swing's COMMAND_PENDING (`SignalAttackPending` 0x006A4000, from `Swing` 0x007A8949) of an attacker whose script
    /// records the event, 2 m from its creature target; the attacker's locals after.
    fn signalled() -> (Recorded, u32, u32) {
        let (mut world, mut scripts, attacker, target) = turn_scene(Vec3::new(2.0, 0.0, 0.0), record_target());
        let _ = pending(&mut world, &mut scripts, attacker, target);
        let locals = world.get(attacker).unwrap().locals.clone();
        (Recorded { locals }, attacker, target)
    }

    /// The attacker's locals as its script left them.
    struct Recorded {
        locals: crate::world::state::script_variables::Locals,
    }

    /// 0x006A4063 `MOV [EAX + 0x20], 0x23`: the event is COMMAND_PENDING (35).
    #[test]
    fn signal_attack_pending_0x006a4000_raises_command_pending() {
        let (o, _, _) = signalled();
        assert_eq!(o.locals.ints.get("kind"), Some(&COMMAND_PENDING));
    }

    /// 0x006A40AD `CALL RunEventScript` (0x00698960): the event runs on the attacker's script inside the call, so what it
    /// writes is there as the call returns, and nothing is left queued for the dispatcher.
    #[test]
    fn signal_attack_pending_0x006a4000_runs_at_once_on_the_attackers_script() {
        let (mut world, mut scripts, attacker, target) = turn_scene(Vec3::new(2.0, 0.0, 0.0), Vec::new());
        let _ = pending(&mut world, &mut scripts, attacker, target);
        assert!(pending_ran(&world, attacker), "run inside the call");
        assert!(!pending_ran(&world, target), "the target's script is not the one run");
        let queued: Vec<i32> = world.take_due_for_test().into_iter().map(|(_, e)| e.kind).collect();
        assert!(!queued.contains(&COMMAND_PENDING), "{queued:?}");
    }

    /// 0x006A405A `MOV [EAX + 0x24], ESI` (ESI the attacker's id, 0x006A402A): the event's creator is the attacker.
    #[test]
    fn signal_attack_pending_0x006a4000_creator_is_the_attacker() {
        let (o, attacker, _) = signalled();
        assert_eq!(o.locals.objects.get("creator"), Some(&attacker));
    }

    /// The event's target is left OBJECT_INVALID by its constructor (0x0069BB06), and `DeliverEventScript` (0x006985F0) gives
    /// an invalid target the object it runs on: the attacker, not the attacked.
    #[test]
    fn signal_attack_pending_0x006a4000_target_is_the_attacker() {
        let (o, attacker, target) = signalled();
        assert_eq!(o.locals.objects.get("target"), Some(&attacker));
        assert_ne!(o.locals.objects.get("target"), Some(&target));
    }

    /// 0x006A4078 `SetInteger(0, 1)` and 0x006A4085 `SetInteger(1, 1)`: ints 0 and 1 are both 1.
    #[test]
    fn signal_attack_pending_0x006a4000_ints_are_one_and_one() {
        let (o, _, _) = signalled();
        assert_eq!(o.locals.ints.get("i0"), Some(&1));
        assert_eq!(o.locals.ints.get("i1"), Some(&1));
    }

    /// 0x006A4091 `SetObject(0, attacker)` and 0x006A40A1 `SetObject(1, param_2)`: object 0 is the attacker, object 1 the
    /// target passed in.
    #[test]
    fn signal_attack_pending_0x006a4000_objects_are_attacker_then_target() {
        let (o, attacker, target) = signalled();
        assert_eq!(o.locals.objects.get("o0"), Some(&attacker));
        assert_eq!(o.locals.objects.get("o1"), Some(&target));
    }
}

/// The attack command's contracts: how `Commands::AttackStart` (0x00742FD0) chooses the approach and its range
/// (`CCCreature::HasRangedWeapon` 0x006A2AD0), a creature's personal space (`CCCreature::PersonalSpace` 0x006A21A0), the turn to
/// face (`CSSubActionHandler::TurnToward` 0x007A51F0), the swing's every-run tests (`CSSubActionHandler::Swing` 0x007A87C0) and
/// the melee ring's claim (`CCCreature::MeleeRingSpot` 0x006A8EE0).
#[cfg(test)]
mod combat_tests {
    use crate::game::combat::attack::ATTACK_IMPACT;
    use crate::game::combat::attack::FAILED;
    use crate::game::combat::attack::RESULT_MISS;
    use crate::game::combat::attack::attack_record::Hand;
    use crate::game::combat::attack::swing::LEFT_SWING;
    use crate::game::combat::attack::swing::attack_end;
    use crate::game::combat::attack::swing::impact_hand;
    use crate::game::combat::attack::swing::on_anim_event_attack_impact;
    use crate::game::combat::attack::swing::on_attack_impact_reaction_event;
    use crate::game::combat::attack::swing::swing_is_main_hand;
    use crate::game::combat::attack::swing::swing_run_failure;
    use crate::game::combat::attack::tests_support::Tables;
    use crate::game::combat::attack::tests_support::armed;
    use crate::game::combat::attack::turn_toward::TURN_DISABLED;
    use crate::game::commands::SUCCESSFUL;
    use crate::math::Vec3;
    use crate::scripting::commands::Functions;
    use crate::test_support::set_health;
    use crate::test_support::world;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// `CSSubActionHandler::Swing` (0x007A87C0) tests its attacker on every run, the waits after the first too: no creature
    /// (0x007A880B) or dead (0x007A8820) is -1, the effects' bit 4 (0x007A8830) -8; so a swing whose attacker is disabled mid-clip
    /// ends there, its later blows never landing.
    #[test]
    fn swing_retests_its_attacker_every_run() {
        let (mut w, area) = world();
        let me = armed(&mut w, area, 1, None);
        let held = armed(&mut w, area, 4, None);
        let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::new(1.0, 0.0, 0.0));
        let disabled = Tables { flags: 4 };
        let ask = |w: &mut World, c: u32| {
            let mut f = Functions::new(w);
            f.data = Some(&disabled);
            swing_run_failure(&f, c)
        };
        assert_eq!(ask(&mut w, me), None);
        assert_eq!(ask(&mut w, held), Some(-8));
        assert_eq!(ask(&mut w, chest), Some(-1));
        set_health(&mut w, me, 0.0);
        assert_eq!(ask(&mut w, me), Some(-1));
    }

    /// `Commands::AttackEnd` (0x00746B30): the pause is played only for a ranged weapon's attacker and only when the command's status
    /// is not successful (the handler's +0x50 is 1).
    #[test]
    fn attack_end_pauses_a_ranged_attacker_unless_it_succeeded() {
        assert!(attack_end(FAILED, true));
        assert!(attack_end(TURN_DISABLED, true));
        assert!(!attack_end(SUCCESSFUL, true), "status 1 skips the pause");
        assert!(!attack_end(FAILED, false), "a melee attacker plays nothing");
    }

    /// `CCCreature::SwingIsMainHand` (0x0069E690): a string with "|Left" anywhere in it (0x00B0F2EC, `Find` at 0x0069E6E3
    /// not -1) is not the main hand's.
    #[test]
    fn swing_is_main_hand_0x0069e690_is_false_with_bar_left() {
        assert!(!crate::game::combat::attack::swing::swing_is_main_hand(
            crate::game::combat::attack::swing::LEFT_SWING
        ));
        assert!(!crate::game::combat::attack::swing::swing_is_main_hand("|Left"));
        assert!(!crate::game::combat::attack::swing::swing_is_main_hand("|PlayHit|Left"));
        assert!(!crate::game::combat::attack::swing::swing_is_main_hand("x|Leftover"));
    }

    /// `CCCreature::SwingIsMainHand` (0x0069E690): a string without "|Left" (`Find` -1, SETZ at 0x0069E6EF) is the main
    /// hand's, "Left" with no bar and the empty string among them.
    #[test]
    fn swing_is_main_hand_0x0069e690_is_true_without_bar_left() {
        for text in ["", " ", "|PlayHit", "Left", "LeftHand", "| Left"] {
            assert!(crate::game::combat::attack::swing::swing_is_main_hand(text), "{text:?}");
        }
    }

    /// `CCCreature::SwingIsMainHand` (0x0069E690): `ECString::Find` (0x004C0FB0) matches case and all, so "|left" and
    /// "|LEFT" are the main hand's.
    #[test]
    fn swing_is_main_hand_0x0069e690_matches_case() {
        assert!(crate::game::combat::attack::swing::swing_is_main_hand("|left"));
        assert!(crate::game::combat::attack::swing::swing_is_main_hand("|LEFT"));
    }

    /// The main hand's and the off hand's results and damage effects in [`both_hands`].
    const MAIN: (i32, i32) = (1, 3);
    const OFF: (i32, i32) = (2, 4);

    /// A world with an attacker whose two hands both attack a target, the main hand's record [`MAIN`] and the off
    /// hand's [`OFF`]: the attacker, then the target.
    fn both_hands() -> (World, u32, u32) {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let attacker = world.add(ObjectType::Creature, "a", "", area, Vec3::ZERO);
        let target = world.add(ObjectType::Creature, "t", "", area, Vec3::X);
        let hand = |(result, effect): (i32, i32)| Hand { result, target, effect };
        world.get_mut(attacker).unwrap().creature.attack.hands = [hand(MAIN), hand(OFF)];
        world.take_due_events_for_test();
        (world, attacker, target)
    }

    /// The attacker's clip reaches an AttackImpact event with `text`: the ATTACK_IMPACT events raised, each as its
    /// target, result and damage effect.
    fn impact_event(world: &mut World, attacker: u32, text: &str) -> Vec<(u32, i32, i32)> {
        let mut f = Functions::new(world);
        on_anim_event_attack_impact(&mut f, attacker, text);
        std::iter::from_fn(|| world.next_given_to())
            .map(|(_, q)| q.event)
            .filter(|e| e.kind == ATTACK_IMPACT)
            .map(|e| (e.target, e.ints[0], e.ints[1]))
            .collect()
    }

    /// `CCCreature::OnAnimEventAttackImpact` 0x006A6230: "Left" anywhere in the event's string (`ECString::Find` from 0
    /// not -1, 0x006A6292) raises the off hand's record (0x006A0170) alone.
    #[test]
    fn an_impact_event_naming_left_strikes_with_the_off_hands_record() {
        for text in ["Left", "|Left", "dw Left swing", "xLeftx"] {
            let (mut world, attacker, target) = both_hands();
            assert_eq!(
                impact_event(&mut world, attacker, text),
                [(target, OFF.0, OFF.1)],
                "{text:?}"
            );
        }
    }

    /// An event without "Left" raises the main hand's record (0x006A0160) alone; the find is case-sensitive, so "left"
    /// and "LEFT" are the main hand's too.
    #[test]
    fn an_impact_event_without_left_strikes_with_the_main_hands_record() {
        for text in ["", "Right", "|Lef", "impact", "left", "|left", "LEFT"] {
            let (mut world, attacker, target) = both_hands();
            assert_eq!(
                impact_event(&mut world, attacker, text),
                [(target, MAIN.0, MAIN.1)],
                "{text:?}"
            );
        }
    }

    /// The hand ("Left", 0x006A6230) and the on-hit weapon ([`LEFT_SWING`], `SwingIsMainHand` 0x0069E690 from
    /// `RaiseAttackImpact` 0x006A6080 at 0x006A61A1) are two tests: "Left" without the bar raises the off hand's record
    /// with the main hand's weapon; "|Left" the off hand's record with the off hand's weapon; a plain event the main
    /// hand's with the main hand's.
    #[test]
    fn the_hand_an_impact_raises_and_the_weapon_of_its_on_hit_events_are_two_tests() {
        assert_eq!((impact_hand("Left"), swing_is_main_hand("Left")), (1, true));
        assert_eq!((impact_hand(LEFT_SWING), swing_is_main_hand(LEFT_SWING)), (1, false));
        assert_eq!((impact_hand(""), swing_is_main_hand("")), (0, true));
    }

    /// `RaiseAttackImpact` 0x006A6080 returns at once for a record whose result is 0 (0x006A60AC): a creature with
    /// nothing in its off hand raises nothing at a "|Left" impact, though its main hand attacks (the rage demon's
    /// left-handed clips never strike); the main hand's empty record likewise at a plain one.
    #[test]
    fn an_impact_event_for_a_hand_with_no_record_raises_nothing() {
        let (mut world, attacker, _) = both_hands();
        world.get_mut(attacker).unwrap().creature.attack.hands[1] = Hand::RESET;
        assert!(impact_event(&mut world, attacker, LEFT_SWING).is_empty());
        let (mut world, attacker, _) = both_hands();
        world.get_mut(attacker).unwrap().creature.attack.hands[0] = Hand::RESET;
        assert!(impact_event(&mut world, attacker, "").is_empty());
    }

    /// The record is read as the event falls (0x006A6230 takes the creature's record then, 0x006A6080 its result,
    /// target and effect): a second event after the record changed raises the new result at the record's new target,
    /// and one after a command's end reset the record raises nothing.
    #[test]
    fn each_impact_event_strikes_with_the_record_as_it_stands_then() {
        let (mut world, attacker, target) = both_hands();
        assert_eq!(impact_event(&mut world, attacker, ""), [(target, MAIN.0, MAIN.1)]);
        let (other, miss) = (target + 100, RESULT_MISS);
        world.get_mut(attacker).unwrap().creature.attack.hands[0] = Hand {
            result: miss,
            target: other,
            effect: 0,
        };
        assert_eq!(impact_event(&mut world, attacker, ""), [(other, miss, 0)]);
        world.get_mut(attacker).unwrap().creature.attack.end_command();
        assert!(impact_event(&mut world, attacker, "").is_empty());
    }

    /// `CCCreature::OnAttackImpactReactionEvent` 0x006AB040: the record of the hand the event's text names goes to the
    /// target's evade, which is for a miss alone (`PlayMissEvadeReaction` 0x006AAE20): a miss names the record's
    /// target, a hit nobody.
    #[test]
    fn a_reaction_event_asks_the_evade_of_the_target_its_hands_record_missed() {
        let (mut world, attacker, target) = both_hands();
        assert_eq!(
            on_attack_impact_reaction_event(&world, attacker, ""),
            None,
            "the main hand hit"
        );
        world.get_mut(attacker).unwrap().creature.attack.hands[1].result = RESULT_MISS;
        assert_eq!(
            on_attack_impact_reaction_event(&world, attacker, ""),
            None,
            "the main hand's event"
        );
        assert_eq!(on_attack_impact_reaction_event(&world, attacker, "Left"), Some(target));
        world.get_mut(attacker).unwrap().creature.attack.end_command();
        assert_eq!(
            on_attack_impact_reaction_event(&world, attacker, "Left"),
            None,
            "the record is reset"
        );
    }
}
