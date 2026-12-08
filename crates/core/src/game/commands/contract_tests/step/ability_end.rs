use super::*;

/// A use-ability command whose int 0 is `ability`.
fn use_of(ability: i32) -> CommandData {
    CommandData {
        kind: USE_ABILITY,
        ints: vec![ability],
        ..CommandData::default()
    }
}

/// An item in `area` whose reservations (+0x6EC) are `held`.
fn reserved_item(w: &mut World, area: u32, held: Vec<u32>) -> u32 {
    let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
    let mut data = crate::game::items::ItemData::of(&crate::game::items::ItemTemplate {
        base_item: 1,
        stack: 1,
        ..Default::default()
    });
    data.reservations = held;
    w.insert_part(item, data);
    item
}

/// When a creature's UseAbility ends with any result but 1, the use's end shall immediately have the ability take its
/// conjure visual off. [UseAbilityEnd 0x00746BA0: the result against 1 at 0x00746BE6, 0x00746C29]
#[test]
fn a_use_that_did_not_succeed_takes_its_conjure_off() {
    /// Fixture: an ability id.
    const ABILITY: i32 = 10_000;
    // (case, the command, the result, whether the conjure goes)
    #[rustfmt::skip]
    let cases = [
        ("a use failing", use_of(ABILITY), FAILED, true),
        ("a use cleared", use_of(ABILITY), CLEARED, true),
        ("a use succeeding", use_of(ABILITY), SUCCESSFUL, false),
        ("another type failing", CommandData { ints: vec![ABILITY], ..of(WAIT) }, FAILED, false),
    ];
    for (case, command, status, goes) in cases {
        let (mut w, _, c) = owner();
        w.command_ended(&NoTables, c, &command, status, status != CLEARED);
        let expected: &[(u32, i32)] = if goes { &[(c, ABILITY)] } else { &[] };
        assert_eq!(failed_uses(&w), expected, "{case}");
    }
    // Through the queue: started, then failed in its step.
    let (mut w, _, c) = owner();
    failed(&mut w, c, use_of(ABILITY), FAILED);
    assert_eq!(failed_uses(&w), [(c, ABILITY)], "a started use failing");
}

/// The uses told as failed, each creature with its ability, in the order told.
fn failed_uses(w: &World) -> Vec<(u32, i32)> {
    w.told::<crate::game::cast::use_ability::FailedUse>()
        .into_iter()
        .map(|f| (f.creature, f.ability))
        .collect()
}

/// When a creature's item ability's UseAbility ends with any result but 1, the use's end shall immediately take the
/// creature off its item's reservations, the others kept in order. [UseAbilityEnd 0x00746BA0 at 0x00746CE2:
/// VectorRemoveValue]
#[test]
fn a_failed_item_use_lets_go_the_items_reservation() {
    // (case, the result, the reservations after: the user's place kept or not)
    const CASES: [(&str, i32, bool); 3] = [
        ("a failure lets go", FAILED, false),
        ("a clear lets go", CLEARED, false),
        ("a success keeps it", SUCCESSFUL, true),
    ];
    for (case, status, kept) in CASES {
        let (mut w, area, c) = owner();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let b = creature(&mut w, area, 0, Vec3::ZERO);
        let item = reserved_item(&mut w, area, vec![a, c, b]);
        w.creature_data_mut(c).cast.item = item;
        w.command_completed(&NoTables, c, &use_of(7), status, false);
        let expected = if kept { vec![a, c, b] } else { vec![a, b] };
        assert_eq!(w.item(item).unwrap().reservations, expected, "{case}");
    }
    // An owner that is no creature: its end goes straight to EndShared.
    let (mut w, area, _) = owner();
    let p = placeable(&mut w, area);
    let item = reserved_item(&mut w, area, vec![p]);
    w.command_completed(&NoTables, p, &use_of(7), FAILED, false);
    assert!(failed_uses(&w).is_empty(), "no conjure for a placeable");
    assert_eq!(w.item(item).unwrap().reservations, [p], "its reservation kept");
    assert_eq!(
        previous_of(&mut w, p),
        (USE_ABILITY, vec![7]),
        "the shared end all the same"
    );
}

/// When a UseAbility of a party member out of combat ends, the use's end shall immediately clear the creature's attack
/// target, whatever the result. [UseAbilityEnd 0x00746BA0 at 0x00746D16..0x00746D32: the party byte +0xC95, the combat
/// data +0]
#[test]
fn a_party_members_use_out_of_combat_clears_its_target() {
    // (case, in the party, the combat state, whether the target is kept)
    const CASES: [(&str, bool, i32, bool); 3] = [
        ("a party member out of combat", true, 0, false),
        ("a party member in combat keeps it", true, 1, true),
        ("a creature outside the party keeps it", false, 0, true),
    ];
    for (case, party, combat, kept) in CASES {
        for status in [SUCCESSFUL, FAILED] {
            let (mut w, area, c) = owner();
            let target = creature(&mut w, area, 0, Vec3::ZERO);
            w.creature_data_mut(c).timers.party_byte = party;
            w.creature_data_mut(c)
                .combat
                .set_state(crate::game::combat::combat_data::CombatState::from_script(combat));
            w.creature_data_mut(c).combat.set_attack_target(Some(target));
            w.command_completed(&NoTables, c, &use_of(7), status, false);
            let target_after = w.creature_data(c).combat.attack_target();
            assert_eq!(target_after, kept.then_some(target), "{case}, result {status}");
        }
    }
}
