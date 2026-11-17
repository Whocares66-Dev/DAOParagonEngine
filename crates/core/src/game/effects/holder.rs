//! The effects holder's own functions (`SEffectsHolder`, `EffectsHolder`: the effect list every object keeps), read from
//! the exe: what a holder asks of its list. The removals by filter are `Functions::remove_effects_where`; this is what
//! the holder passes to them and what it keeps for a save.
//!
//! Bevy and the engine's shape: the exe's holder is a mixin of every object (the vtable thunks `SEffectsHolder::GetObjectType`
//! 0x006898D0, `CreateVisual` 0x00689AA0, `RunEventScript` 0x00689B20, `CallAttributeVfunction15` 0x00699F20, `PlayAnimation`
//! 0x00699F30, `SetFadeScale` 0x00699F60 only forward to the object's own slots), which `World` does as one object type.

use super::EffectData;
use crate::scripting::functions::Functions;

impl Functions<'_> {
    /// `EffectsHolder::RemoveSyncEffects` (0x007A0DC0): the holder's sync effects ([`crate::game::sync::is_sync`], the
    /// matcher `IsSync` 0x00A653D0) ended, each with its REMOVE_EFFECT, through `RemoveMatchingEffects` with the
    /// protection on (0x007A0D30's twin with `includeProtected` false): the matchers for duration types 6, 5 and 4 are
    /// added as exclusions, so a sync death (duration type 6), an innate or an equipped effect stays. The exe calls it
    /// as an object is deactivated (`CCObject::SetActive` 0x00698E3A) and before a safe `SetPosition` moves a creature
    /// (0x00655643), and as a jump finds its safe spot (`JumpToObject` at 0x007A3F48, `JumpToLocation` 0x007A4100 at
    /// 0x007A42AD), so a grab does not outlast the creature's place. No data to say what is sync: nothing is.
    pub fn remove_sync_effects(&mut self, holder: u32) {
        let Some(data) = self.data else { return };
        self.remove_effects_where(holder, |e| crate::game::sync::is_sync(data, e));
    }
}

/// `SEffectsHolder::HasEffectOfType` (0x0079F6C0): whether the list holds an effect of the type (`EffectMatcher::TypeIs` as
/// the only matcher, through `EffectList::CollectEffectsMatchingPattern` 0x00A64A80). That collection keeps every effect the matchers
/// accept (`CGameEffect::MatchesAll` 0x00A64770 runs only them) and does not itself skip an invalid one, which the exe keeps listed
/// until the next update pass; Paragon drops it at once (manager.rs), so nothing tells the two apart but a walk taken between,
/// and the test here passes over the invalid one the apply's "already held" test (0x007A0E30 at 0x007A11DC) has always passed.
pub fn has_effect_of_type(effects: &[EffectData], kind: i32) -> bool {
    effects.iter().any(|e| e.kind == kind && !e.invalid)
}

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
                .objects
                .first()
                .copied()
                .unwrap_or(crate::scripting::value::OBJECT_INVALID)
                == creature =>
        {
            Some(
                only.objects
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
        if only.objects.first().copied().unwrap_or(crate::scripting::value::OBJECT_INVALID) != creature)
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

/// The effects a save writes for a holder (`EffectsHolder::WriteToSave` 0x00A64E20, from `SEffectsHolder::WriteToSave`
/// 0x0079F200; the list is `SavegameEffectList`, 16623 = 0x40EF, `AddEffectListField` 0x00A64CE0). The writer sizes the
/// save's list at the effects held less those whose invalid word is 1 (collected at 0x00A64ECC), then walks all the effects in
/// order writing each whose invalid word (+0x48) is not 1 (`CMP dword ptr [ESI + 0x48], 1` at 0x00A64F33) into the next slot, the
/// forwarder's `JMP` at 0x0079F20D passing the holder on: the effects not invalid, in order, with no test of the duration type,
/// so an instant effect still held is written and none is dropped.
pub fn saved_effects(effects: &[EffectData]) -> Vec<&EffectData> {
    effects.iter().filter(|e| !e.invalid).collect()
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

    #[test]
    fn a_held_type_is_found_unless_the_effect_is_invalid() {
        let list = [effect(1, 4, 3, false), effect(2, 1014, 2, true)];
        assert!(has_effect_of_type(&list, 4));
        assert!(!has_effect_of_type(&list, 1014));
        assert!(!has_effect_of_type(&list, 9));
    }

    /// A summon link holding the objects given.
    fn link(id: i32, objects: Vec<u32>) -> EffectData {
        EffectData {
            objects,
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

    /// `EffectsHolder::WriteToSave` 0x00A64E20 (0x00A64F33): every effect whose invalid word is not 1 is written, in order, an instant
    /// one too; the invalid ones are left out and nothing else is dropped.
    #[test]
    fn a_save_writes_every_effect_that_is_not_invalid_in_order() {
        let list = [
            effect(1, 4, 3, false),
            effect(2, 5, 1, false),
            effect(3, 1040, 3, true),
            effect(4, 1014, 2, false),
        ];
        let ids: Vec<i32> = saved_effects(&list).iter().map(|e| e.id).collect();
        assert_eq!(ids, vec![1, 2, 4]);
        let plain = [effect(1, 4, 3, false), effect(2, 6, 2, false)];
        assert_eq!(saved_effects(&plain).len(), 2);
    }

    /// The ability whose `syncabilityanimations` row has a Percentage above 0: its effects are sync.
    const SYNC_ABILITY: i32 = 1;
    /// An ability with no sync row.
    const PLAIN_ABILITY: i32 = 2;

    /// The sync table with one row, [`SYNC_ABILITY`]'s.
    struct SyncRows;

    impl crate::world::game::Data for SyncRows {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            (table == crate::game::sync::TABLE_SYNC_ABILITIES && column == "Percentage" && row == SYNC_ABILITY)
                .then_some(0.5)
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// A scripted effect with an ability, an animation and a priority: sync where its ability has a sync row.
    fn scripted(id: i32, ability: i32, duration_type: i32) -> EffectData {
        EffectData {
            ability,
            animation: 148,
            priority: 981,
            ..effect(id, crate::game::sync::TYPE_GRABBED, duration_type, false)
        }
    }

    /// The ids left valid on a creature after `RemoveSyncEffects` over the effects given (an ended one stays listed, invalid,
    /// until the creature's update).
    fn kept_after_remove_sync(effects: Vec<EffectData>) -> Vec<i32> {
        use crate::math::Vec3;
        use crate::world::World;
        use crate::world::state::object::ObjectType;
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
        w.get_mut(c).unwrap().effects = effects.into();
        let rows = SyncRows;
        let mut f = Functions::new(&mut w);
        f.data = Some(&rows);
        f.remove_sync_effects(c);
        let listed = &w.get(c).unwrap().effects;
        listed.iter().filter(|e| !e.invalid).map(|e| e.id).collect()
    }

    /// 0x007A0DEA: the filter's one matcher is `EffectMatcher::IsSync` 0x0079F2C0, true exactly where
    /// `CGameEffect::IsSync` 0x00A653D0 is; each sync effect the holder has is ended and leaves its list.
    #[test]
    fn remove_sync_effects_0x007a0dc0_ends_every_sync_effect() {
        let kept = kept_after_remove_sync(vec![
            scripted(1, SYNC_ABILITY, crate::game::effects::DURATION_TEMPORARY),
            scripted(2, SYNC_ABILITY, crate::game::effects::DURATION_PERMANENT),
        ]);
        assert!(kept.is_empty());
    }

    /// An effect `EffectMatcher::IsSync` 0x0079F2C0 refuses (`CGameEffect::IsSync` false: no sync row for its ability)
    /// is not matched and stays.
    #[test]
    fn remove_sync_effects_0x007a0dc0_keeps_an_effect_that_is_not_sync() {
        let kept = kept_after_remove_sync(vec![
            scripted(1, PLAIN_ABILITY, crate::game::effects::DURATION_TEMPORARY),
            scripted(2, SYNC_ABILITY, crate::game::effects::DURATION_TEMPORARY),
        ]);
        assert_eq!(kept, [1]);
    }

    /// `RemoveMatchingEffects` with includeProtected false (`PUSH 0x0` at 0x007A0DF8): duration types 6, 5 and 4 are excluded
    /// (0x007A0CAE..0x007A0D0C), so a sync effect of the death's, an innate or an equipped duration stays.
    #[test]
    fn remove_sync_effects_0x007a0dc0_spares_death_innate_and_equipped_durations() {
        let kept = kept_after_remove_sync(vec![
            scripted(1, SYNC_ABILITY, crate::game::effects::DURATION_DEATH),
            scripted(2, SYNC_ABILITY, crate::game::effects::DURATION_INNATE),
            scripted(3, SYNC_ABILITY, crate::game::effects::DURATION_EQUIPPED),
            scripted(4, SYNC_ABILITY, crate::game::effects::DURATION_TEMPORARY),
        ]);
        assert_eq!(kept, [1, 2, 3]);
    }

    /// A death effect is sync by its int 0 above 0 (`IsSync` 0x00A653D0), no table asked: one of a temporary duration is
    /// ended, one with int 0 of 0 stays.
    #[test]
    fn remove_sync_effects_0x007a0dc0_ends_a_sync_death_of_an_unprotected_duration() {
        let death = |id, int0| EffectData {
            ints: vec![int0],
            ..effect(
                id,
                crate::game::effects::TYPE_DEATH,
                crate::game::effects::DURATION_TEMPORARY,
                false,
            )
        };
        let kept = kept_after_remove_sync(vec![death(1, 1), death(2, 0)]);
        assert_eq!(kept, [2]);
    }
}

/// What a save keeps of an effect (`EffectsHolder::WriteToSave` 0x00A64E20, `CGameEffect::WriteToSave` 0x00A65490): which
/// effects are written and the animation priority each is written with (`CGameEffect::GetAnimationPriority` 0x00A65380).
#[cfg(test)]
mod effects_save_game7_tests {
    use crate::game::effects::{
        DURATION_DEATH, DURATION_INSTANT, DURATION_TEMPORARY, EffectData, TYPE_VISUAL_EFFECT,
        animation::animation_priority, holder::saved_effects,
    };
    use crate::math::Vec3;

    fn effect(id: i32, kind: i32, duration_type: i32, invalid: bool) -> EffectData {
        EffectData {
            id,
            kind,
            duration_type,
            invalid,
            ..EffectData::default()
        }
    }

    /// 0x00A64F33 (`CMP dword ptr [ESI + 0x48], 1`): an effect is skipped only where its invalid word is 1, so an instant effect still
    /// held is written, and the list is not cut short for the invalid ones.
    #[test]
    fn effects_holder_write_to_save_0x00a64e20_writes_every_effect_not_invalid_in_order() {
        let held = [
            effect(1, TYPE_VISUAL_EFFECT, DURATION_TEMPORARY, false),
            effect(2, TYPE_VISUAL_EFFECT, DURATION_INSTANT, false),
            effect(3, 1040, DURATION_TEMPORARY, true),
            effect(4, 1014, DURATION_TEMPORARY, false),
        ];
        let ids: Vec<i32> = saved_effects(&held).iter().map(|e| e.id).collect();
        assert_eq!(ids, [1, 2, 4]);
    }

    /// 0x00A6555D: the priority a record is written with is `GetAnimationPriority`'s: 999 for the death's duration type, 0 for a
    /// scripted type with no animation, else the effect's own.
    #[test]
    fn cgame_effect_write_to_save_0x00a65490_writes_the_animation_priority() {
        let held = EffectData {
            kind: 1014,
            duration_type: DURATION_TEMPORARY,
            animation: 148,
            priority: 981,
            ..EffectData::default()
        };
        assert_eq!(animation_priority(&held), 981);
        assert_eq!(
            animation_priority(&EffectData {
                animation: 0,
                ..held.clone()
            }),
            0
        );
        assert_eq!(
            animation_priority(&EffectData {
                duration_type: DURATION_DEATH,
                ..held
            }),
            999
        );
    }

    /// The hide and show of an object (`CCObject::SetVisible` 0x0069A950 with the effects holder's slot 0x18 on a hide of a cutscene actor,
    /// `CCCreature::SetEffectsActive` 0x006A0F10, and slot 0x14 with 0 on a show, 0x0069AA02): a visual stopped by the hide is made
    /// once on the show, through the public requests the host drains.
    #[test]
    fn set_visible_0x0069a950_applies_the_effects_again_once_the_host_drains_the_request() {
        use crate::scripting::functions::Functions;
        use crate::world::World;
        use crate::world::objects::scene::set_visible;
        use crate::world::state::effects_holder::HolderEffects;
        use crate::world::state::object::ObjectType;
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
        let mut vfx = effect(1, TYPE_VISUAL_EFFECT, DURATION_TEMPORARY, false);
        vfx.ints = vec![77];
        vfx.visual_stopped = true;
        w.get_mut(c).unwrap().effects.push(vfx);
        set_visible(&mut w, c, false, 0.0, 0.0);
        set_visible(&mut w, c, true, 0.0, 0.0);
        assert_eq!(w.effects_requests, [(c, HolderEffects::Apply)]);
        crate::game::effects::apply_requested_effects(&mut Functions::new(&mut w));
        assert!(w.effects_requests.is_empty());
        assert!(!w.get(c).unwrap().effects[0].visual_stopped);
        assert_eq!(w.applied_visuals, [(c, 1, 77)]);
        // Shown as it is: no second apply, no second visual.
        w.applied_visuals.clear();
        set_visible(&mut w, c, true, 0.0, 0.0);
        crate::game::effects::apply_requested_effects(&mut Functions::new(&mut w));
        assert!(w.applied_visuals.is_empty());
    }
}
