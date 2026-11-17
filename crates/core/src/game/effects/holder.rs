//! A summoned creature's link to its summoner, as an effect carries it (type 0x3F1): the creature and party code that reads
//! a holder's effects for it (`CCCreature::GetSummonEffectObject` 0x006BCE50, `RefreshPoolMemberState` 0x006BBCB0), and
//! the interface's choice of the creature its screens open on (`SelectDefaultCharacter` 0x0060C890).

use super::EffectData;

/// The type of the effect a summoned creature's link to its summoner is (0x3F1, `CCCreature::GetSummonEffectObject`).
pub const SUMMON_LINK: i32 = 0x3F1;

/// `CCCreature::GetSummonEffectObject` (0x006BCE50) for a creature that is summoned (the attribute at +0x604, the caller's to
/// say): the effects of type 0x3F1 on the creature are collected (`EffectMatcher::TypeIs` the one matcher); when exactly one is
/// held, its first object argument (`CDataArrays::GetObject(0)`) answers, else -1. Its one caller is the interface
/// (0x0060C906), the host's.
pub fn summon_effect_object(effects: &[EffectData]) -> u32 {
    let mut links = effects.iter().filter(|e| e.kind == SUMMON_LINK);
    match (links.next(), links.next()) {
        (Some(only), None) => only
            .script
            .objects
            .first()
            .copied()
            .unwrap_or(crate::scripting::value::OBJECT_INVALID),
        _ => crate::scripting::value::OBJECT_INVALID,
    }
}

/// The creature's `SummonedCreatureID` attribute (+0x614), as `CCCreature::RefreshPoolMemberState` 0x006BBCB0 sets it: with exactly
/// one effect of type [`SUMMON_LINK`] whose first object is the creature itself (0x006BBE74, `JNZ` 0x006BBE7C not taken), that
/// effect's second object (`GetObject(1)`, CALL 0x006BBEA2); else none, the attribute's -1 (`PUSH -1` at 0x006BBED1), whether the
/// effect names another creature (0x006BBEAF) or there is not exactly one (0x006BBEB3).
pub fn summoned_creature_id(effects: &[EffectData], creature: u32) -> Option<u32> {
    let mut links = effects.iter().filter(|e| e.kind == SUMMON_LINK);
    match (links.next(), links.next()) {
        (Some(only), None)
            if only
                .script
                .objects
                .first()
                .copied()
                .unwrap_or(crate::scripting::value::OBJECT_INVALID)
                == creature =>
        {
            Some(
                only.script
                    .objects
                    .get(1)
                    .copied()
                    .unwrap_or(crate::scripting::value::OBJECT_INVALID),
            )
        }
        _ => None,
    }
}

/// The creature's `IsSummonedCreature` attribute (+0x604), as `CCCreature::RefreshPoolMemberState` 0x006BBCB0 sets it for a
/// creature in the party pool: exactly one effect of type [`SUMMON_LINK`] (0x006BBDF8 pushes the matcher, 0x006BBE5B counts one)
/// whose first object is not the creature itself (0x006BBE89); else 0.
pub fn is_summoned_creature(effects: &[EffectData], creature: u32) -> bool {
    let mut links = effects.iter().filter(|e| e.kind == SUMMON_LINK);
    matches!((links.next(), links.next()), (Some(only), None)
        if only.script.objects.first().copied().unwrap_or(crate::scripting::value::OBJECT_INVALID) != creature)
}

/// The creature the screens select by default instead of the controlled one (`GUI::DragonAgeGUISystem::SelectDefaultCharacter`
/// 0x0060C890, 0x0060C906): in the GUI game mode (3), a controlled creature in the party pool that [`is_summoned_creature`]
/// answers for the object of its summon link ([`summon_effect_object`]) unless that is -1; none otherwise.
pub fn summon_redirect(effects: &[EffectData], creature: u32, in_pool: bool, gui_mode: bool) -> Option<u32> {
    if !(gui_mode && in_pool && is_summoned_creature(effects, creature)) {
        return None;
    }
    Some(summon_effect_object(effects)).filter(|&o| o != crate::scripting::value::OBJECT_INVALID)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn effect(id: i32, kind: i32, duration_type: i32, invalid: bool) -> EffectData {
        EffectData {
            id,
            kind,
            duration_type,
            invalid,
            ..EffectData::default()
        }
    }

    /// A summon link holding the objects given.
    fn link(id: i32, objects: Vec<u32>) -> EffectData {
        EffectData {
            script: crate::game::effects::Arguments {
                objects,
                ..crate::game::effects::Arguments::default()
            },
            ..effect(id, SUMMON_LINK, 3, false)
        }
    }

    /// 0x006BCF18: with exactly one effect of type [`SUMMON_LINK`], its first object (`GetObject(0)`) answers; effects of
    /// other types (`TypeIs` the one matcher) neither count nor answer, before or after it.
    #[test]
    fn get_summon_effect_object_0x006bce50_answers_the_one_links_first_object() {
        assert_eq!(
            summon_effect_object(&[effect(2, 4, 3, false), link(1, vec![42, 7]), effect(3, 5, 3, false)]),
            42
        );
    }

    /// 0x006BCEF9: no effect of type [`SUMMON_LINK`] answers -1, EDI's value from 0x006BCE7D.
    #[test]
    fn get_summon_effect_object_0x006bce50_answers_invalid_without_a_link() {
        assert_eq!(
            summon_effect_object(&[effect(2, 4, 3, false)]),
            crate::scripting::value::OBJECT_INVALID
        );
        assert_eq!(summon_effect_object(&[]), crate::scripting::value::OBJECT_INVALID);
    }

    /// 0x006BCF04 (`CMP EAX, 1`): two links answer -1, not either one's object.
    #[test]
    fn get_summon_effect_object_0x006bce50_answers_invalid_for_two_links() {
        assert_eq!(
            summon_effect_object(&[link(1, vec![42]), link(2, vec![43])]),
            crate::scripting::value::OBJECT_INVALID
        );
    }

    /// `CDataArrays::GetObject` 0x00A5A2B0 past the end (0x00A5A2D9): the one link with no object answers -1.
    #[test]
    fn get_summon_effect_object_0x006bce50_answers_invalid_for_a_link_without_objects() {
        assert_eq!(
            summon_effect_object(&[link(1, vec![])]),
            crate::scripting::value::OBJECT_INVALID
        );
    }

    /// 0x006BCE80 (`IsSummonedCreature`, +0x604): a creature that is not summoned (its one link names itself, 0x006BBE89) is
    /// not redirected to its link's object, whatever the link holds.
    #[test]
    fn get_summon_effect_object_0x006bce50_answers_nothing_for_a_creature_not_summoned() {
        assert_eq!(summon_redirect(&[link(1, vec![42])], 42, true, true), None);
        assert_eq!(summon_redirect(&[link(1, vec![42])], 7, true, true), Some(42));
    }

    /// `SelectDefaultCharacter` 0x0060C890 (0x0060C906-0x0060C910): in game mode 3, a summoned controlled creature in the pool
    /// (+0x604) has its screens open on its summon link's object.
    #[test]
    fn select_default_character_0x0060c890_redirects_a_summon_in_gui_mode_to_its_links_object() {
        assert_eq!(summon_redirect(&[link(1, vec![42])], 7, true, true), Some(42));
    }

    /// 0x0060C902 (`CMP EAX, 3` / `JNZ`): outside the GUI mode a summoned controlled creature is selected itself.
    #[test]
    fn select_default_character_0x0060c890_redirects_nothing_outside_gui_mode() {
        assert_eq!(summon_redirect(&[link(1, vec![42])], 7, true, false), None);
    }

    /// 0x0060C8F2: no redirect for a creature whose +0x604 is 0: out of the pool (`RefreshPoolMemberState` sets it only for
    /// pool members), no link, two links, or one link naming the creature itself (0x006BBE89).
    #[test]
    fn select_default_character_0x0060c890_redirects_nothing_for_a_creature_not_summoned() {
        assert_eq!(summon_redirect(&[link(1, vec![42])], 7, false, true), None);
        assert_eq!(summon_redirect(&[], 7, true, true), None);
        assert_eq!(summon_redirect(&[effect(1, 4, 3, false)], 7, true, true), None);
        assert_eq!(
            summon_redirect(&[link(1, vec![42]), link(2, vec![43])], 7, true, true),
            None
        );
        assert_eq!(summon_redirect(&[link(1, vec![7])], 7, true, true), None);
    }

    /// 0x0060C90E (`CMP EAX, -1` / `JZ`): a summoned creature whose link has no object (`GetSummonEffectObject` answering -1)
    /// keeps the controlled creature selected.
    #[test]
    fn select_default_character_0x0060c890_redirects_nothing_when_the_link_object_is_invalid() {
        assert!(is_summoned_creature(&[link(1, vec![])], 7));
        assert_eq!(summon_redirect(&[link(1, vec![])], 7, true, true), None);
        assert!(is_summoned_creature(
            &[link(1, vec![crate::scripting::value::OBJECT_INVALID])],
            7
        ));
        assert_eq!(
            summon_redirect(&[link(1, vec![crate::scripting::value::OBJECT_INVALID])], 7, true, true),
            None
        );
    }
}
