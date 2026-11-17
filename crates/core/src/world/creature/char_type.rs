//! A creature's CharType (`CCCreature` +0x7D4) and `IsHero`.

use crate::world::World;
use crate::world::state::object::ObjectType;

/// A creature's CharType, in its `state` (the byte +0x7D4; DAOLib dev/script_commands/players.md, IsHero, read
/// 2026-10-29 by lib-agent-2): 1 for a hero, which IsHero answers TRUE for and a destroy event spares. Its absence is
/// [`NO_CHAR_TYPE`]. Set from a template's `CharType` (0x006C0A41; of the shipped `.utc` only
/// aluviandarkstar's has one, 1), and to 1 on the hero `0x0069D910` builds from default_player (0x0069DA05), which the
/// world's own hero stands for. A save does not keep it (the creature writer 0x006B2470 has no CharType), so a loaded
/// hero has it from that make: `CCPlayer::CreateHero` 0x0069D910 calls `SetIsPlayerCharacter(true)` (0x0069E480, `mov
/// [ecx+0x7D4], al`, the call at 0x0069DA05) before it loads the template or the save's record, on both routes, the game
/// load (`LoadFromSavegame`, 0x0069DD16) and the party from chargen (`CreateHeroFromChargen`, 0x0069DFB8); the template's own
/// CharType is read with the current value as its default, so it keeps 1. The other party members keep the constructor's
/// [`NO_CHAR_TYPE`] unless their template has the field.
pub const CHAR_TYPE: &str = "char_type";

/// The CharType of a creature whose template has none: the constructor's. `CCCreature::InitMembers` (0x006B4070) first
/// writes 0xFF to the byte +0x7D4 (0x006B419A) and later 0 over it (0x006B453E), so a creature is made with 0, which its
/// template's read keeps as the default.
pub const NO_CHAR_TYPE: i32 = 0;

impl World {
    /// Whether an object is a creature whose CharType is exactly 1 (`IsHero`, 0x00660A20: the byte +0x7D4 == 1; any
    /// other value, an object not a creature or none, false). The stored flag, not the controlled creature nor the
    /// party leader.
    pub fn is_hero(&self, o: u32) -> bool {
        self.get(o)
            .is_some_and(|o| o.kind == ObjectType::Creature && o.state.get(CHAR_TYPE) == Some(&1))
    }
}

#[cfg(test)]
mod clock_tests {
    use super::*;
    use crate::math::Vec3;
    use crate::scripting::commands::names::IS_HERO;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::world::destroy;

    /// #52: IsHero (500) answers the creature's CharType == 1 (0x00660A20): the world's hero has it from its make, a
    /// template's CharType 1 (aluviandarkstar's) gives it, any other value or none (the constructor's 0xFF) does not, an
    /// object not a creature never; a destroy event spares a CharType 1 creature.
    #[test]
    fn is_hero_reads_the_char_type() {
        use crate::game::combat::tests::call;
        use crate::scripting::value::Value::{Int as I, Object as O};
        let mut w = World::default();
        let hero = w.hero();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let other = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let star = w.add(ObjectType::Creature, "star", "aluviandarkstar", area, Vec3::ZERO);
        let odd = w.add(ObjectType::Creature, "odd", "odd", area, Vec3::ZERO);
        let chest = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.get_mut(star).unwrap().state.insert(CHAR_TYPE, 1);
        w.get_mut(odd).unwrap().state.insert(CHAR_TYPE, 2);
        w.get_mut(chest).unwrap().state.insert(CHAR_TYPE, 1);
        let is_hero = |w: &mut World, o: u32| call(w, hero, IS_HERO, &[O(o)]);
        assert_eq!(is_hero(&mut w, hero), [I(1)]);
        assert_eq!(is_hero(&mut w, star), [I(1)]);
        assert_eq!(is_hero(&mut w, other), [I(0)]);
        assert_eq!(is_hero(&mut w, odd), [I(0)]);
        assert_eq!(is_hero(&mut w, chest), [I(0)]);
        assert_eq!(is_hero(&mut w, OBJECT_INVALID), [I(0)]);
        // A destroy event spares a CharType 1 creature, not the other.
        for o in [star, other] {
            destroy::queue(&mut w, o, 0.0);
        }
        w.destroy_due();
        assert!(w.get(star).is_some() && w.get(other).is_none());
    }

    /// IsHero on one object: what the command left on the stack.
    fn is_hero_of(w: &mut World, o: u32) -> Vec<crate::scripting::value::Value> {
        let hero = w.hero();
        crate::game::combat::tests::call(w, hero, IS_HERO, &[crate::scripting::value::Value::Object(o)])
    }

    /// A creature whose CharType byte (+0x7D4) is 1 is a hero: 1 is pushed (`CMP byte [EAX+0x7D4],1` at 0x00660A6C,
    /// `MOV EDI,1` at 0x00660A75).
    #[test]
    fn is_hero_0x00660a20_char_type_1_creature_pushes_1() {
        use crate::scripting::value::Value::Int as I;
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.get_mut(c).unwrap().state.insert(CHAR_TYPE, 1);
        assert_eq!(is_hero_of(&mut w, c), [I(1)]);
    }

    /// A creature with any other CharType, another value or the constructor's [`NO_CHAR_TYPE`] (none set), is not: 0
    /// (the JNZ at 0x00660A73 past `MOV EDI,1`; EDI zeroed at 0x00660A49).
    #[test]
    fn is_hero_0x00660a20_other_char_type_creature_pushes_0() {
        use crate::scripting::value::Value::Int as I;
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let two = w.add(ObjectType::Creature, "two", "two", area, Vec3::ZERO);
        let zero = w.add(ObjectType::Creature, "zero", "zero", area, Vec3::ZERO);
        let unset = w.add(ObjectType::Creature, "unset", "unset", area, Vec3::ZERO);
        w.get_mut(two).unwrap().state.insert(CHAR_TYPE, 2);
        w.get_mut(zero).unwrap().state.insert(CHAR_TYPE, NO_CHAR_TYPE);
        assert_eq!(is_hero_of(&mut w, two), [I(0)]);
        assert_eq!(is_hero_of(&mut w, zero), [I(0)]);
        assert_eq!(is_hero_of(&mut w, unset), [I(0)]);
    }

    /// An object not a creature is never a hero, whatever CharType its state carries: the creature cast (vtable +0x10)
    /// gives null and the JZ at 0x00660A61 skips the read.
    #[test]
    fn is_hero_0x00660a20_not_a_creature_pushes_0() {
        use crate::scripting::value::Value::Int as I;
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let chest = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.get_mut(chest).unwrap().state.insert(CHAR_TYPE, 1);
        w.get_mut(area).unwrap().state.insert(CHAR_TYPE, 1);
        assert_eq!(is_hero_of(&mut w, chest), [I(0)]);
        assert_eq!(is_hero_of(&mut w, area), [I(0)]);
    }

    /// An id that is no object, OBJECT_INVALID or a creature destroyed, pushes 0 (`GetObjectById` null, the JZ at
    /// 0x00660A54).
    #[test]
    fn is_hero_0x00660a20_no_object_pushes_0() {
        use crate::scripting::value::Value::Int as I;
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let gone = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.get_mut(gone).unwrap().state.insert(CHAR_TYPE, 2);
        destroy::queue(&mut w, gone, 0.0);
        w.destroy_due();
        assert!(w.get(gone).is_none());
        assert_eq!(is_hero_of(&mut w, gone), [I(0)]);
        assert_eq!(is_hero_of(&mut w, OBJECT_INVALID), [I(0)]);
    }

    /// One object popped, one int pushed, the stack below left as it was; with no object to pop the command fails and
    /// pushes nothing (the JNZ at 0x00660A32 to the failed return).
    #[test]
    fn is_hero_0x00660a20_pops_one_object_pushes_one_int() {
        use crate::scripting::commands::Functions;
        use crate::scripting::machine::{Machine, Op, Script};
        use crate::scripting::value::Value::{Int as I, Object as O, String as S};
        use std::sync::Arc;
        let mut w = World::default();
        let hero = w.hero();
        let run = |w: &mut World, ops: Vec<Op>| {
            let script = Arc::new(Script::assemble("test", ops));
            let mut m = Machine::default();
            m.caller = hero;
            let r = m.run(&script, &mut Functions::new(w));
            (r.is_ok(), m.stack().to_vec())
        };
        let action = Op::Action {
            command: IS_HERO,
            args: 1,
        };
        let below = S(Arc::from("below"));
        let ops = vec![Op::Const(below.clone()), Op::Const(O(hero)), action.clone(), Op::Retn];
        assert_eq!(run(&mut w, ops), (true, vec![below, I(1)]));
        // Not an object on top: the pop fails.
        let ops = vec![Op::Const(I(1)), action.clone(), Op::Retn];
        let (ok, _) = run(&mut w, ops);
        assert!(!ok);
        // Nothing on the stack at all.
        let (ok, stack) = run(&mut w, vec![action, Op::Retn]);
        assert!(!ok);
        assert!(!stack.contains(&I(0)) && !stack.contains(&I(1)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::world::area_objects::SPAWNED;

    /// `CCCreature::InitMembers` (0x006B4070): a creature just made is unseen by the party (+0xB80 = 0, 0x006B4163), not a
    /// plot giver (+0x25A = 0, 0x006B416A), not stealthed (+0x7F0 = 0, 0x006B4545), out of combat (`SetCombatState(0)`,
    /// 0x006B4597) with an empty perception list (+0xC18, 0x006B457F), no sub-action progress (+0xB64 = 0, 0x006B413D), its
    /// effects dirty (+0xC3D = 1, 0x006B4627), an upkeep cost of 0 (0x006B462E), not yet spawned (+0xC54 = 0, 0x006B4551)
    /// and no CharType but the constructor's (0x006B453E), so not a hero.
    #[test]
    fn init_members_0x006b4070_a_creature_starts_unseen_calm_and_dirty() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        let o = w.get(c).unwrap();
        assert!(!o.creature.seen_by_party);
        assert!(o.creature.perception.is_empty());
        assert!(o.creature.timers.effects_dirty);
        assert_eq!(o.creature.ability_upkeep_cost, 0.0);
        assert_eq!(o.progress, crate::game::cast::SubActionProgress::default());
        assert_eq!(o.state.get("stealth").copied().unwrap_or(0), 0);
        assert_eq!(o.state.get("plot_giver").copied().unwrap_or(0), 0);
        assert_eq!(o.state.get(CHAR_TYPE).copied().unwrap_or(NO_CHAR_TYPE), 0);
        assert!(!o.state.contains_key(SPAWNED));
        assert!(!crate::game::approach::is_in_combat(&w, c));
        assert!(!w.is_hero(c));
    }
}
