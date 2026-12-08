//! Test helpers the party command tests of several files share.

pub(crate) mod tests {
    use crate::game::party::membership::AVAILABLE;
    use crate::math::Vec3;
    use crate::scripting::commands::names::{SET_FOLLOWER_APPROVAL_ENABLED, SET_FOLLOWER_STATE};
    use crate::scripting::value::Value::Int as I;
    use crate::scripting::value::Value::Object as O;
    use crate::test_support::call;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// A world with `f` in the pool (AVAILABLE) and its approval enabled.
    pub(crate) fn approving_follower() -> (World, u32, u32) {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(AVAILABLE)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        (w, hero, f)
    }

    /// The ids of the approval records the party keeps.
    pub(crate) fn record_ids(w: &World) -> Vec<i32> {
        crate::game::party::tests_support::approval_rows(w)
            .into_iter()
            .map(|(id, _, _)| id)
            .collect()
    }
}
