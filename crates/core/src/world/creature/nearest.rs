//! `GetNearestObjects`' order and the area's creatures by x.

use crate::world::state::object::ObjectType;

/// What a GetNearestObject* asks for (the shared handler ScriptCommand::GetNearestObjects 0x00671510 serves 127 and 433
/// to 436) besides the type and the flags: a tag (435; empty for the
/// rest), a group (436; -1, any, for the rest) and whether only hostile objects count (127, an
/// on/off switch; off for the rest). The handler starts the group at -1 and the hostility at 0
/// (0x0067156E, 0x00671572), which the commands that pop neither keep.
pub(crate) struct Nearest {
    pub(crate) tag: String,
    pub(crate) group: i32,
    pub(crate) hostile: bool,
}

impl Nearest {
    pub(crate) fn any() -> Self {
        Nearest {
            tag: String::new(),
            group: -1,
            hostile: false,
        }
    }
}

/// Part of the nearest-object script commands: the ids of an area's objects in the order of its list sorted by x
/// (CCArea +0x690, which those queries walk); equal x are in the reverse of the order they joined the area in: `AddToObjectLists`
/// (0x00682450) inserts at `FindObjectIndexByX` (0x0067CD00), whose search goes right only of an element below the x (the
/// `FCOMPP` at 0x0067CD7C and the `JP` at 0x0067CD83 take the right half for x above the element alone, so an equal one is
/// gone left of), so a later one comes before an equal one. The list follows each object's current x, not its x when it
/// joined: every kind's position change (`OnPositionChanged`: CCObject 0x00697AE0, CCCreature 0x006B5EF0, CCPlaceable
/// 0x0074BB70, CCSoundObject 0x007C2010, CCAreaOfEffectObject 0x007E64A0) runs `ResortObjectByX` (0x0067F660), one insertion
/// step that carries the object past each neighbour whose x is strictly beyond its own and stops at an equal one, so the
/// list stays sorted. Only where a moved object lands on exactly another's x does history decide (it stays on the side it
/// came from); the join order stands for it here. Core has no area type (an area is an id the world's objects carry), so
/// the list is built from the world here, beside the commands that read it; every walk of +0x690 takes this order.
///
/// A projectile carries an area's id and is on no area's list: `CProjectile::Start` (0x007E8700) writes its +0x254
/// (0x007E8728) and puts its model in the area's scene (`AddModelToArea` 0x007E69B0), and does not call `CCArea::AddObject`
/// (0x0068BF90), the one caller of `AddToObjectLists`, itself called by `CCObject::SetLocation` (0x00696F90) alone.
pub fn area_by_x(world: &crate::world::World, area: u32) -> Vec<u32> {
    let mut sorted: Vec<(f32, u64, u32)> = world
        .ids()
        .into_iter()
        .filter_map(|id| world.get(id))
        .filter(|o| o.area == area && o.kind != ObjectType::Projectile)
        .map(|o| (o.position.x, o.area_joined, o.id))
        .collect();
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)).then(a.2.cmp(&b.2)));
    sorted.into_iter().map(|(_, _, id)| id).collect()
}

#[cfg(test)]
mod tests {
    use crate::game::combat::tests::call;
    use crate::math::Vec3;
    use crate::scripting::commands::names::GET_NEAREST_OBJECT;
    use crate::scripting::commands::names::GET_NEAREST_OBJECT_BY_GROUP;
    use crate::scripting::commands::names::GET_NEAREST_OBJECT_BY_HOSTILITY;
    use crate::scripting::commands::names::GET_NEAREST_OBJECT_BY_TAG;
    use crate::scripting::value::Value;
    use crate::scripting::value::Value::Int as I;
    use crate::scripting::value::Value::Object as O;
    use crate::world::World;
    use crate::world::creature::tests_support::GROUP_HOSTILE;
    use crate::world::creature::tests_support::GROUP_PC;
    use crate::world::creature::tests_support::set_group_hostility;
    use crate::world::state::object::ObjectType;

    /// `ForScript_SetGroupHostility` (0x0064C060) files the pair in the row of the higher group (0x0064C092..0x0064C0CB),
    /// made at the first set (`FindOrCreateHostilityRow` 0x0064BF00) whether hostile or not, so the save lists that row,
    /// with no row for the lower group, and keeps it, empty, once the pair is set not hostile again.
    #[test]
    fn setgrouphostility_0x0065b9a0_files_the_pair_in_the_higher_groups_row() {
        let mut w = World::default();
        set_group_hostility(&mut w, 4, 9, 1);
        assert_eq!(w.groups_set(), [9]);
        assert!(w.saved_hostility_rows().contains(&(9, vec![4])));
        assert!(!w.saved_hostility_rows().iter().any(|(g, _)| *g == 4));
        set_group_hostility(&mut w, 9, 4, 0);
        assert_eq!(w.groups_set(), [9]);
        assert!(w.saved_hostility_rows().contains(&(9, Vec::new())));
        // A not-hostile set of a default pair makes its higher group's row too.
        set_group_hostility(&mut w, GROUP_HOSTILE, GROUP_PC, 0);
        assert_eq!(w.groups_set(), [GROUP_HOSTILE, 9]);
        assert!(w.saved_hostility_rows().contains(&(GROUP_HOSTILE, Vec::new())));
    }

    #[test]
    fn an_inactive_object_found_by_its_tag_only() {
        // GetNearestObjectByTag (435) finds an inactive object with the tag (the exe's filter:
        // bhm000pt_tranquility shows the inactive bookcase_2 it finds); GetNearestObject (433)
        // finds active ones only.
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let me = w.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
        let case = w.add(ObjectType::Placeable, "bookcase_2", "b", area, Vec3::new(3.0, 0.0, 0.0));
        w.get_mut(case).unwrap().active = false;
        let by_tag = |w: &mut World| {
            let args = [O(me), Value::String("bookcase_2".into()), I(-1), I(1), I(0), I(0), I(0)];
            call(w, me, GET_NEAREST_OBJECT_BY_TAG, &args)
        };
        assert_eq!(by_tag(&mut w), [Value::array(0x43, vec![O(case)])]);
        let any = call(&mut w, me, GET_NEAREST_OBJECT, &[O(me), I(-1), I(5), I(0), I(0), I(0)]);
        assert_eq!(any, [Value::array(0x43, vec![])]);
    }

    /// The GetNearestObject* filters as the exe's 0x0067FEC0 applies them (lib-agent-2-nearest.md):
    /// perceived is the source's perceived set alone; hostility is an on/off switch (off finds
    /// everything, not the non-hostile); living is health above 0, so never an item; a count of 0
    /// is 1; the group -1 is any; tags compare without case.
    #[test]
    fn the_nearest_searches_filters() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let me = w.add(ObjectType::Creature, "me", "", area, Vec3::ZERO);
        let foe = w.add(ObjectType::Creature, "wolf", "", area, Vec3::new(5.0, 0.0, 0.0));
        let far_foe = w.add(ObjectType::Creature, "wolf", "", area, Vec3::new(9.0, 0.0, 0.0));
        let friend = w.add(ObjectType::Creature, "Wolf", "", area, Vec3::new(1.0, 0.0, 0.0));
        let item = w.add(ObjectType::Item, "wolf", "", area, Vec3::new(0.5, 0.0, 0.0));
        for (o, g) in [(me, 0), (foe, 4), (far_foe, 4), (friend, 0)] {
            w.get_mut(o).unwrap().state.insert("group", g);
        }
        w.set_hostile(0, 4, true);
        const ALL: i32 = -1;
        const CREATURE: i32 = 32;
        let ids = |v: Vec<Value>| match v.into_iter().next() {
            Some(Value::Array(_, items)) => items.to_vec(),
            other => panic!("{other:?}"),
        };
        // ByHostility(TRUE), perceived: only what `me` perceives; none yet.
        let by_hostility = |w: &mut World, hostile: i32, count: i32, perceived: i32| {
            ids(call(
                w,
                me,
                GET_NEAREST_OBJECT_BY_HOSTILITY,
                &[O(me), I(hostile), I(CREATURE), I(count), I(0), I(perceived), I(0)],
            ))
        };
        assert!(by_hostility(&mut w, 1, 5, 1).is_empty());
        w.get_mut(me).unwrap().creature.perception.replace([far_foe]);
        assert_eq!(by_hostility(&mut w, 1, 5, 1), [O(far_foe)]);
        // Not asking for perceived: both foes, nearest first.
        assert_eq!(by_hostility(&mut w, 1, 5, 0), [O(foe), O(far_foe)]);
        // Off: everything, the friend first (not "non-hostile only"); a count of 0 is 1.
        assert_eq!(by_hostility(&mut w, 0, 5, 0), [O(friend), O(foe), O(far_foe)]);
        assert_eq!(by_hostility(&mut w, 1, 0, 0), [O(foe)]);
        // GetNearestObject, living: the item (health -1) is never living.
        let nearest = |w: &mut World, living: i32| {
            ids(call(
                w,
                me,
                GET_NEAREST_OBJECT,
                &[O(me), I(ALL), I(1), I(living), I(0), I(0)],
            ))
        };
        assert_eq!(nearest(&mut w, 0), [O(item)]);
        assert_eq!(nearest(&mut w, 1), [O(friend)]);
        // ByTag compares without case (EqualsNoCase, 0x0067FEC0): "Wolf" is "wolf"; the item is not a creature.
        let by_tag = ids(call(
            &mut w,
            me,
            GET_NEAREST_OBJECT_BY_TAG,
            &[O(me), Value::String("wolf".into()), I(CREATURE), I(5), I(0), I(0), I(0)],
        ));
        assert_eq!(by_tag, [O(friend), O(foe), O(far_foe)]);
        // ByGroup -1 is any group.
        let by_group = ids(call(
            &mut w,
            me,
            GET_NEAREST_OBJECT_BY_GROUP,
            &[O(me), I(-1), I(CREATURE), I(5), I(0), I(0), I(0)],
        ));
        assert_eq!(by_group.len(), 3);
    }
}

/// Contracts of a creature's client update, through core's public API (DAOLib dev/EFFECTS.md, COMBAT.md; the exe's address in each
/// name). A refactor that breaks one changes what scripts read or what is drawn.
#[cfg(test)]
mod creature_tests {
    use crate::math::Vec3;
    use crate::scripting::commands::names::UT_GET_NEAREST_OBJECT_BY_TAG;
    use crate::world::state::object::ObjectType;

    /// `UT_GetNearestObjectByTag` (0x0066DB20, command 360) is GetNearestObjects over the area's x-sorted list (CALL at
    /// 0x0066DC0A): of two matches at one distance the walk meets the upper neighbour first (+1 before -1) and a later equal
    /// goes after the first held, so the one on the greater x wins, not the lower id.
    #[test]
    fn ut_get_nearest_object_by_tag_0x0066db20_breaks_a_tie_by_the_x_sorted_walk() {
        use crate::scripting::value::Value::{Int as I, Object as O, String as S};
        use crate::test_support::world;
        let (mut w, area) = world();
        let hero = w.hero();
        let lower = w.add(ObjectType::Placeable, "t", "t", area, Vec3::new(-3.0, 0.0, 0.0));
        let upper = w.add(ObjectType::Placeable, "t", "t", area, Vec3::new(3.0, 0.0, 0.0));
        assert!(lower < upper);
        let found = crate::test_support::call(
            &mut w,
            hero,
            UT_GET_NEAREST_OBJECT_BY_TAG,
            &[O(hero), S(std::sync::Arc::from("t")), I(0)],
        );
        assert_eq!(found, [O(upper)]);
    }
}
