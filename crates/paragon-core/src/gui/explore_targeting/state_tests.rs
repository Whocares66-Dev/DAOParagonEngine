use super::*;
use crate::{
    gui::explore_targeting::{
        ScriptTarget, TARGET_PLACEABLE,
        test_support::{aimed_world, request_of},
    },
    math::Vec3,
    scripting::value::OBJECT_INVALID,
    world::{World, state::object::ObjectType},
};

/// GameModeExplore::EndTargeting 0x007113F0 (0x0071141B): `ResetAbilityTargeting` leaves no aim up, a script's
/// request or any other the host keeps. 0x00711427 to 0x00711455: the cursor set is "standard" on every call, with
/// no test of the aim: the same with one up and with none.
#[test]
fn game_mode_explore_end_targeting_0x007113f0_leaves_no_aim_up() {
    let mut script = Some(request_of(4.0));
    assert_eq!(end_targeting(&mut script), crate::input::cursor::STANDARD);
    assert_eq!(script, None);
    let mut ability = Some(7);
    end_targeting(&mut ability);
    assert_eq!(ability, None);
    assert_eq!(
        end_targeting(&mut script),
        crate::input::cursor::STANDARD,
        "with no aim up"
    );
    assert_eq!(end_targeting(&mut None::<ScriptTarget>), "standard");
}

/// 0x00711AEF to 0x00711B16: the cancel plays sound_gui row 3 (PUSH 0x3), column "Click" (0x00B05DAC). 0x00711455
/// inside EndTargeting: it gives the GUI system the "standard" cursor. No branch in 0x00711AC0 to 0x00711B42: with
/// no aim up the click is still played and the cursor still set. 0x00711B16 before 0x00711B2B: the sound is played
/// before the end, so it is the same whatever aim was up.
#[test]
fn handle_message_cancel_ability_targeting_message_0x00711ac0_plays_the_click_and_sets_the_standard_cursor() {
    let expected = CancelledAim {
        sound: (
            crate::game::party::follow::CLICK_SOUND_INDEX,
            crate::game::party::follow::CLICK_SOUND,
        ),
        cursor: crate::input::cursor::STANDARD,
    };
    assert_eq!(expected.sound, (3, "Click"));
    assert_eq!(handle_message_cancel_ability_targeting_message(&mut Some(1)), expected);
    assert_eq!(handle_message_cancel_ability_targeting_message(&mut Some(5)), expected);
    let mut aim: Option<i32> = None;
    assert_eq!(handle_message_cancel_ability_targeting_message(&mut aim), expected);
    assert_eq!(aim, None);
}

/// 0x00711B2B: EndTargeting leaves an ability's aim ended, and its reset clears a script's request alike.
#[test]
fn handle_message_cancel_ability_targeting_message_0x00711ac0_ends_an_aim() {
    let mut aim = Some(42);
    handle_message_cancel_ability_targeting_message(&mut aim);
    assert_eq!(aim, None);
    let mut aim = Some(ScriptTarget {
        target_type: TARGET_PLACEABLE,
        event: 7,
        caller: OBJECT_INVALID,
        receiver: OBJECT_INVALID,
        text: String::new(),
        size: 2.0,
    });
    handle_message_cancel_ability_targeting_message(&mut aim);
    assert_eq!(aim, None);
}

type Kept = (u32, i32);

/// Exercise the real aim and the cursor consumed by the next interface update.
fn check(w: &mut World, aim: Option<Kept>) -> (Option<&'static str>, Option<Kept>) {
    if let Some((caster, ability)) = aim {
        w.input_mut().aim.begin_targeting(
            &mut crate::gui::Interface::default(),
            &|_, _, _| None,
            ability,
            caster,
            OBJECT_INVALID,
            TARGET_PLACEABLE,
        );
    }
    check_targeting(&mut crate::scripting::delivery::functions(w).game);
    let state = &mut w.input_mut().aim;
    (state.take_ended_cursor(), state.aim().map(|a| (a.caster, a.ability)))
}

/// The aimed ability; with no table it is of type 0 and costs nothing, so only a cooldown refuses it.
const ABILITY: i32 = 10100;

/// A cooldown of `ability` under `tag` on `who`, running until 6 s.
fn cool(w: &mut World, who: u32, ability: i32, tag: &str) {
    w.abilities_mut(who)
        .unwrap()
        .cooldowns_mut()
        .running(ability, tag, 6.0, 6.0);
}

/// 0x00711E8F: with no aim up nothing is done, no end and no cursor. 0x00711E98: an aim with no ability (a script's
/// request) is left alone, though its caster is not controlled. 0x00711EC3, 0x00711F00: the controlled creature's
/// aim of an ability it can use is kept.
#[test]
fn check_targeting_0x00711e80_no_aim_does_nothing() {
    let (mut w, area, me) = aimed_world();
    assert_eq!(check(&mut w, None), (None, None));
    let other = w.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
    assert_eq!(check(&mut w, Some((other, 0))), (None, Some((other, 0))));
    assert_eq!(
        check(&mut w, Some((OBJECT_INVALID, 0))),
        (None, Some((OBJECT_INVALID, 0)))
    );
    assert_eq!(check(&mut w, Some((me, ABILITY))), (None, Some((me, ABILITY))));
}

/// 0x00711EC3-0x00711EC7: an aim whose caster is not the controlled creature ends, the standard cursor set, though
/// the caster could use the ability. 0x00711EA7, 0x00711EB3: with no controlled creature (-1) the aim of a real
/// caster ends. 0x00711EDF: a caster `GetCreatureById` does not find ends the aim.
#[test]
fn check_targeting_0x00711e80_a_caster_not_controlled_or_gone_ends_the_aim() {
    let (mut w, area, me) = aimed_world();
    let ended = (Some(crate::input::cursor::STANDARD), None);
    let other = w.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
    assert_eq!(
        check(&mut w, Some((other, ABILITY))),
        ended,
        "not the controlled creature"
    );
    let gone = w.ids().into_iter().max().unwrap() + 1;
    assert_eq!(check(&mut w, Some((gone, ABILITY))), ended, "gone");
    w.party_state_mut().selection.put(&[]);
    assert_eq!(check(&mut w, Some((me, ABILITY))), ended, "no controlled creature");
}

/// 0x00711F00-0x00711F05: the controlled caster's aim ends once `CanUseAbility` refuses it (here its cooldown), and
/// is kept again once the cooldown is over.
#[test]
fn check_targeting_0x00711e80_an_ability_the_caster_cannot_use_ends_the_aim() {
    let (mut w, _, me) = aimed_world();
    cool(&mut w, me, ABILITY, "");
    assert_eq!(
        check(&mut w, Some((me, ABILITY))),
        (Some(crate::input::cursor::STANDARD), None)
    );
    w.abilities_mut(me).unwrap().cooldowns_mut().tick(7.0);
    assert_eq!(check(&mut w, Some((me, ABILITY))), (None, Some((me, ABILITY))));
}

/// 0x00711EF2: `CanUseAbility` is asked with no tag, so a cooldown of the ability under a tag does not end the aim.
#[test]
fn check_targeting_0x00711e80_asks_under_no_tag() {
    let (mut w, _, me) = aimed_world();
    cool(&mut w, me, ABILITY, "an_item");
    assert_eq!(check(&mut w, Some((me, ABILITY))), (None, Some((me, ABILITY))));
    cool(&mut w, me, ABILITY + 1, "");
    assert_eq!(
        check(&mut w, Some((me, ABILITY))),
        (None, Some((me, ABILITY))),
        "another ability's cooldown"
    );
}
