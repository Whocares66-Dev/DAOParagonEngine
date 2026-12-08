/// `GameModeExplore::EndTargeting` (0x007113F0): the aim ended. `ResetAbilityTargeting` (0x0070AB60, at 0x0071141B, on
/// the global 0x00C35F60 whichever mode calls) leaves no aim up, an ability's or a script's request alike; `UpdateAim`
/// (0x00710F80, at 0x00711422) then finds none and takes the mark away ([`super::update_aim`] with no good aim, which the
/// host's mark follows from the aim being none); and the GUI system's cursor is set (`GUISystem::SetCursor`, the slot
/// 0x110 of the app's +0x158, at 0x00711455, as `ClearCursorLookTarget` 0x0070BF64 calls it) to the name returned,
/// "standard" (the wstring built from 0x00AE01F0 at 0x00711430), whether or not an aim was up: there is no test in the
/// function.
///
/// `aim` is the host's aim (`g_abilityTargeting`), whatever it keeps of it.
///
/// Left: the SEH frame, security cookie and saved registers (0x007113F0 to 0x00711414, 0x00711468 to 0x00711478), the
/// compiler's; the wstring's making and destroying (0x00711430, 0x00711463), how the name is passed.
pub fn end_targeting<A>(aim: &mut Option<A>) -> &'static str {
    *aim = None;
    crate::input::cursor::STANDARD
}

/// `GameModeExplore::CheckTargeting` (0x00711E80), the explore mode's update's check of the aim (0x00712F90): the
/// cursor [`end_targeting`] set where it ended the aim, none where it left it. `key` reads the aim's caster
/// (`g_abilityTargeting_caster` 0x00C35FB0) and ability (`g_abilityTargeting_ability` 0x00C35FA0).
///
/// No aim up (the attribute 0x00C35F60 off, 0x00711E8F) and an aim with no ability (a script's request, 0x00711E98) are
/// left alone. Any other aim ends where the controlled creature (`GetControlledCreatureId` 0x005D5CA0, -1 with no party
/// or app, 0x00711EA7 and 0x00711EB3) is not its caster (0x00711EC3), where `GetCreatureById` finds no caster
/// (0x00711EDF), or where the caster's `CanUseAbility(ability, 0, 0)` (0x00711EF9: no reason kept and no tag,
/// [`crate::game::combat::ability::usable`]) refuses it (0x00711F05).
///
/// Left: the exe's second `EndTargeting` (0x00711F05) after a first (0x00711EC7) for a caster no longer controlled,
/// which finds the aim already gone and sets the same cursor again; the stats attribute's read (+0x7C4, 0x00711EE7),
/// how the exe reaches the creature's stats; the saved register (ESI), the compiler's.
pub fn check_targeting<A>(
    f: &mut crate::scripting::commands::Functions<'_>,
    aim: &mut Option<A>,
    key: impl Fn(&A) -> (u32, i32),
) -> Option<&'static str> {
    let (caster, ability) = key(aim.as_ref()?);
    if ability == 0 {
        return None;
    }
    let keeps = crate::game::party::selection::controlled(f.game.world.party_state()) == caster
        && f.game.world.get(caster).is_some()
        && crate::game::combat::ability::usable(&mut f.game, caster, ability).is_ok();
    (!keeps).then(|| end_targeting(aim))
}

/// What the cancel ([`handle_message_cancel_ability_targeting_message`]) has the host do: the interface sound played
/// and the cursor given to the GUI system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CancelledAim {
    /// `sound_gui`'s row and the column's name played (`GUISystem` slot 0x124).
    pub sound: (i32, &'static str),
    /// The cursor [`end_targeting`] sets.
    pub cursor: &'static str,
}

/// `GameModeExplore::HandleMessage_CancelAbilityTargetingMessage` (0x00711AC0): the interface's "Click" played (the GUI
/// system, the app's +0x158, slot 0x124 at 0x00711B16 with row 3 pushed at 0x00711B0C and the wstring of 0x00B05DAC,
/// [`crate::game::party::follow::CLICK_SOUND_INDEX`] and [`crate::game::party::follow::CLICK_SOUND`]), then the aim
/// ended ([`end_targeting`] at 0x00711B2B). There is no test: the sound is played and the aim ended whether or not one
/// was up; the input contexts that bind the message are the targeting ones alone (0x00710120). The message is always
/// taken (`MOV AL, 1` at 0x00711B30).
///
/// Left: the answer itself (AL 1 at 0x00711B30, on the one path there is), which no host reads: the app calls the
/// cancel straight from Escape's press and the act button's release, with no dispatcher to tell the message was taken;
/// the SEH frame, security cookie and saved registers (0x00711AC0 to 0x00711AE4, 0x00711B32 to 0x00711B42), the
/// compiler's; the wstring's making and destroying (0x00711AEF, 0x00711B24), how the name is passed.
pub fn handle_message_cancel_ability_targeting_message<A>(aim: &mut Option<A>) -> CancelledAim {
    let sound = (
        crate::game::party::follow::CLICK_SOUND_INDEX,
        crate::game::party::follow::CLICK_SOUND,
    );
    CancelledAim {
        sound,
        cursor: end_targeting(aim),
    }
}

#[cfg(test)]
#[path = "state_tests.rs"]
mod tests;
