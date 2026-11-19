//! The effects' requirements: the hand items' marks, the ghost's visual (`CCCreature::SetGhost` 0x006BBFC0) and the
//! stealth's (`CCCreature::RefreshHandItemStealth` 0x006BC420).

use super::*;
use crate::game::effects::DURATION_EQUIPPED;
use crate::game::effects::hand_items::{GHOST_ABILITY, GHOST_VFX, STEALTH_ABILITY};

/// When a creature becomes a ghost, the effects holder shall immediately put on each hand item a ghost visual effect of
/// row 3007, ability 150004 and a fresh id, and take it off when it stops being one. [SetGhost 0x006BBFC0,
/// ApplyGhostVfxToItem 0x006A6690, RemoveItemGhostEffect 0x006BBF10]
#[test]
fn a_ghosts_hand_items_wear_the_ghost_visual_until_it_stops_being_one() {
    let (mut w, creature, item) = armed();
    rule(&mut w, None, |f| {
        crate::game::effects::hand_items::ghost_changed(&mut f.game, creature, true)
    });
    assert_eq!(marks(&w, item), [GHOST_ABILITY]);
    let e = &list_of(&w, item)[0];
    let mark = (e.kind, e.duration_type, e.script.ints().first().copied());
    assert_eq!(mark, (TYPE_VISUAL_EFFECT, DURATION_EQUIPPED, Some(GHOST_VFX)));
    rule(&mut w, None, |f| {
        crate::game::effects::hand_items::ghost_changed(&mut f.game, creature, false)
    });
    assert!(marks(&w, item).is_empty());
    // Each mark a fresh, nonzero id (`CGameEffect` 0x00A652A0 for a nonzero type).
    rule(&mut w, None, |f| {
        crate::game::effects::hand_items::ghost_changed(&mut f.game, creature, true);
        crate::game::effects::hand_items::apply_ghost_vfx_to_item(&mut f.game, item);
    });
    let ids = valid_ids(&w, item);
    assert!(
        ids.len() == 2 && ids[0] != 0 && ids[1] != 0 && ids[0] != ids[1],
        "{ids:?}"
    );
}

/// When a party creature's stealth changes, the effects holder shall at the creature's next update put the stealth
/// visual effect on each hand item once, or take it off. [SetStealthEnabled 0x006A2400, RefreshHandItemStealth
/// 0x006BC420, ApplyHandItemStealth 0x006BC360, ClearHandItemStealth 0x006BC340]
#[test]
fn a_stealthed_party_creatures_hand_items_wear_the_stealth_mark_once() {
    use crate::game::effects::set_stealth_enabled;
    let (mut w, creature, item) = armed();
    struct Case {
        case: &'static str,
        stealth: i32,
        before: &'static [i32],
        after: &'static [i32],
    }
    #[rustfmt::skip]
    let cases: [Case; 3] = [
        Case { case: "stealth on", stealth: 1, before: &[], after: &[STEALTH_ABILITY] },
        Case { case: "stealth on again: one mark", stealth: 1, before: &[STEALTH_ABILITY], after: &[STEALTH_ABILITY] },
        Case { case: "stealth off", stealth: 0, before: &[STEALTH_ABILITY], after: &[] },
    ];
    for Case {
        case,
        stealth,
        before,
        after,
    } in cases
    {
        crate::test_support::creature_data_mut(w.get_mut(creature).unwrap())
            .concealment
            .stealth_mode = stealth;
        set_stealth_enabled(&mut w, creature);
        assert_eq!(marks(&w, item), before, "{case}: not before the update");
        rule(&mut w, None, |f| {
            crate::game::effects::hand_items::refresh_hand_item_stealth(&mut f.game, creature)
        });
        assert_eq!(marks(&w, item), after, "{case}");
    }
}

/// When a party creature's stealth ends, the effects holder shall at the creature's next client update show its hand
/// item's on-hit property visual again, the property's row read from the game's itemprps.gda. [RefreshHandItemStealth
/// 0x006BC420, run by the client update at 0x006BD6E3; ClearHandItemStealth 0x006BC340: ApplyLastOnHitPropertyVfx
/// 0x00759880 at 0x006BC351]
#[test]
fn a_party_creatures_stealth_ending_shows_its_weapons_property_visual_again_at_its_client_update() {
    /// Property 10 is an on-hit property (itemprps.gda, 107) whose visual is row 5000.
    const ON_HIT: i32 = 10;
    const ROWS: Tables = Tables {
        ints: &[(107, "IPType", ON_HIT, 2), (107, "VFX", ON_HIT, 5000)],
        ..Tables::NONE
    };
    let (mut w, creature, item) = armed();
    crate::test_support::install_scripts(&mut w, table(), Some(&ROWS));
    let mut data = crate::game::items::ItemData::of(&Default::default());
    data.owner = creature;
    data.props.properties = vec![ON_HIT];
    data.props.powers = vec![1];
    data.props.property_effects = vec![-1];
    w.get_mut(item).unwrap().item = Some(data);
    crate::test_support::creature_data_mut(w.get_mut(creature).unwrap())
        .concealment
        .stealth_mode = 0;
    crate::test_support::creature_data_mut(w.get_mut(creature).unwrap())
        .timers
        .stealth_dirty = true;
    crate::game::creature_update::refresh_hand_item_stealth(&mut w, creature);
    assert_eq!(marks(&w, item), [ON_HIT]);
}
