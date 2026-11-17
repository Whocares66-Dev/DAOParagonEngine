//! `PartyPickerEntry`: the party picker's rows and their tints.

use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;

/// One row of the party picker's list (`PartyPickerEntry`, 0xE4 bytes): the creature (-1 for an empty seat), its tag,
/// its follower state (the hero's 7, an empty seat's 0).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickerEntry {
    pub creature: u32,
    pub tag: String,
    pub state: i32,
}

/// The party picker's list (`CCParty::BuildPartyPickerList` 0x00638580): the hero first (state 7, LOCKED_ACTIVE), then for
/// each tag the module's picker table names, in its order, the entry of every pool member whose tag it is with that
/// member's follower state, or, if no pool member has it, an empty seat (creature -1, state 0). The table's tags (the
/// module's `PartyPicker` table, column 2) are the caller's.
pub fn party_picker_entries(world: &World, tags: &[String]) -> Vec<PickerEntry> {
    let mut entries = Vec::new();
    let hero = world.hero();
    if let Some(h) = world.get(hero) {
        entries.push(PickerEntry {
            creature: hero,
            tag: h.tag.clone(),
            state: crate::game::party::membership::LOCKED_ACTIVE,
        });
    }
    let pool = crate::game::party::membership::pool(world);
    for tag in tags {
        let mut found = false;
        for &o in &pool {
            if let Some(c) = world.get(o).filter(|c| c.tag == *tag) {
                found = true;
                entries.push(PickerEntry {
                    creature: o,
                    tag: c.tag.clone(),
                    state: crate::game::party::membership::follower_state(world, o),
                });
            }
        }
        if !found {
            entries.push(PickerEntry {
                creature: OBJECT_INVALID,
                tag: tag.clone(),
                state: 0,
            });
        }
    }
    entries
}

/// The colour `PartyPickerEntry::RefreshTint` (0x00765830) and `GameModePartyPicker::RedrawMouseOverTint` (0x007658E0, for an
/// entry in state 3 or 5) tint an entry with: the three floats at 0x00C374B0, which nothing writes (black).
pub const PICKER_TINT_COLOUR: [f32; 3] = [0.0; 3];

/// `PartyPickerEntry::SetTint` (0x00765470): the entry's clone's model (its slot +0x60) is given the colour, unforced (slot
/// +0x24 with 0: `AnimBaseWield::SetTintColor` 0x00A67010 hands it to the two wielded models, then `AnimBase::SetTintColor`
/// 0x00A5D730 to the body), then the alpha `amount` (slot +0x28: `AnimBaseWield::SetColorAlpha` 0x00A67080 to the wielded
/// models, then `AnimBase::SetColorAlpha` 0x00A5D780 to the body). So every mesh node of the body and the weapons
/// (`ApplyTintColor` 0x005452C0) holds `rgb` and `amount`. `held` is a model's tint before; the four floats applied after are
/// returned.
pub fn set_tint(held: &mut crate::rendering::scene_object::ObjectTint, rgb: [f32; 3], amount: f32) -> [f32; 4] {
    held.anim_base_set_tint_color(rgb);
    held.set_tint_alpha(amount)
}

/// The tint amount an unavailable picker entry is given (the float 0.85 at 0x00C0D700).
pub const PICKER_UNAVAILABLE_TINT: f32 = 0.85;

/// `PartyPickerEntry::RefreshTint` (0x00765830): an entry in state 3 (UNAVAILABLE) is tinted [`PICKER_UNAVAILABLE_TINT`],
/// any other (state 1 by its own test, 0x00765839) 0, both with [`PICKER_TINT_COLOUR`], through [`set_tint`]
/// (`PartyPickerEntry::SetTint` 0x00765470). `held` is a model's tint before; the four floats applied after are returned.
pub fn refresh_tint(held: &mut crate::rendering::scene_object::ObjectTint, state: i32) -> [f32; 4] {
    let amount = if state == crate::game::party::membership::UNAVAILABLE {
        PICKER_UNAVAILABLE_TINT
    } else {
        0.0
    };
    set_tint(held, PICKER_TINT_COLOUR, amount)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::party::tests_support::party_of_three;
    use crate::math::Vec3;
    use crate::rendering::scene_object::ObjectTint;
    use crate::world::state::object::ObjectType;

    /// `PartyPickerEntry::SetTint` (0x00765470): the model's colour (slot +0x24, 0x00765493) and then its alpha (slot +0x28,
    /// 0x007654A4): the body's meshes hold (r, g, b, amount).
    #[test]
    fn set_tint_0x00765470_gives_the_body_the_colour_and_the_amount() {
        let mut body = ObjectTint {
            rgb: [0.5, 0.5, 0.5],
            alpha: 0.25,
        };
        assert_eq!(set_tint(&mut body, [0.1, 0.2, 0.3], 0.85), [0.1, 0.2, 0.3, 0.85]);
        assert_eq!(
            body,
            ObjectTint {
                rgb: [0.1, 0.2, 0.3],
                alpha: 0.85
            }
        );
    }

    /// 0x00765495 `FLD [ESP+0x14]`: the alpha is the fourth argument, `amount`, not `g` (as the decompile reads it).
    #[test]
    fn set_tint_0x00765470_the_alpha_is_the_amount_not_g() {
        let mut body = ObjectTint {
            rgb: [0.0; 3],
            alpha: 0.0,
        };
        let applied = set_tint(&mut body, [0.1, 0.2, 0.3], 0.85);
        assert_eq!(applied[3], 0.85);
        assert_ne!(applied[3], 0.2);
    }

    /// `AnimBaseWield::SetTintColor` (0x00A67010) and `SetColorAlpha` (0x00A67080) hand the colour and the amount to both
    /// wielded models (+0x230) before the body: each weapon, whatever it held, ends as the body does.
    #[test]
    fn set_tint_0x00765470_reaches_both_wielded_weapons() {
        let mut body = ObjectTint {
            rgb: [0.5; 3],
            alpha: 1.0,
        };
        let mut weapons = [
            ObjectTint {
                rgb: [0.9, 0.1, 0.1],
                alpha: 0.5,
            },
            ObjectTint {
                rgb: [0.0; 3],
                alpha: 0.0,
            },
        ];
        let body_applied = set_tint(&mut body, PICKER_TINT_COLOUR, 0.85);
        for weapon in &mut weapons {
            assert_eq!(set_tint(weapon, PICKER_TINT_COLOUR, 0.85), body_applied);
        }
        assert!(weapons.iter().all(|w| *w == body));
    }

    /// The colour is given unforced (0 pushed at 0x0076548A): a colour held already is not handed on (0x00A5D74E), but the
    /// alpha is set all the same, so a second call changing only the amount changes only the alpha.
    #[test]
    fn set_tint_0x00765470_a_held_colour_still_takes_the_new_amount() {
        let mut body = ObjectTint {
            rgb: PICKER_TINT_COLOUR,
            alpha: 0.85,
        };
        assert_eq!(set_tint(&mut body, PICKER_TINT_COLOUR, 0.0), [0.0, 0.0, 0.0, 0.0]);
        assert_eq!(body.rgb, PICKER_TINT_COLOUR);
        assert_eq!(body.alpha, 0.0);
    }

    /// `Object::SetTintColor` (0x00546920) keeps the alpha and `SetTintAlpha` (0x00546970) the colour: a call leaves nothing
    /// but the four floats given, and calling again with the same values changes nothing.
    #[test]
    fn set_tint_0x00765470_each_half_keeps_the_other() {
        let mut body = ObjectTint {
            rgb: [0.4, 0.4, 0.4],
            alpha: 0.6,
        };
        set_tint(&mut body, [0.4, 0.4, 0.4], 0.1);
        assert_eq!(
            body,
            ObjectTint {
                rgb: [0.4, 0.4, 0.4],
                alpha: 0.1
            }
        );
        set_tint(&mut body, [0.7, 0.8, 0.9], 0.1);
        assert_eq!(
            body,
            ObjectTint {
                rgb: [0.7, 0.8, 0.9],
                alpha: 0.1
            }
        );
        let again = body;
        set_tint(&mut body, [0.7, 0.8, 0.9], 0.1);
        assert_eq!(body, again);
    }

    fn untinted() -> ObjectTint {
        ObjectTint {
            rgb: [0.5, 0.6, 0.7],
            alpha: 0.25,
        }
    }

    /// `PartyPickerEntry::RefreshTint` (0x00765830): an entry in state 3 (UNAVAILABLE) takes the amount at 0x00C0D700
    /// (0x00765842).
    #[test]
    fn refresh_tint_0x00765830_an_unavailable_entry_takes_the_unavailable_amount() {
        let mut body = untinted();
        let applied = refresh_tint(&mut body, crate::game::party::membership::UNAVAILABLE);
        assert_eq!(applied[3], PICKER_UNAVAILABLE_TINT);
        assert_eq!(body.alpha, PICKER_UNAVAILABLE_TINT);
    }

    /// 0x00765839: state 1 (ACTIVE, chosen) jumps straight to the FLDZ at 0x0076584C: amount 0.
    #[test]
    fn refresh_tint_0x00765830_a_chosen_entry_takes_no_amount() {
        let mut body = untinted();
        assert_eq!(refresh_tint(&mut body, crate::game::party::membership::ACTIVE)[3], 0.0);
        assert_eq!(body.alpha, 0.0);
    }

    /// 0x0076583B-0x00765840: any state but 3 (available, suspended, locked, an empty seat's 0) falls to the FLDZ: amount 0.
    #[test]
    fn refresh_tint_0x00765830_every_other_state_takes_no_amount() {
        for state in [
            0,
            crate::game::party::membership::AVAILABLE,
            crate::game::party::membership::SUSPENDED,
            crate::game::party::membership::LOCKED_ACTIVE,
        ] {
            let mut body = untinted();
            assert_eq!(refresh_tint(&mut body, state)[3], 0.0, "state {state}");
            assert_eq!(body.alpha, 0.0, "state {state}");
        }
    }

    /// 0x00765852-0x0076586C: whatever the state, the colour handed to `SetTint` (0x00765470) is the three floats at
    /// 0x00C374B0, and the model ends holding that colour and the amount, the four floats returned.
    #[test]
    fn refresh_tint_0x00765830_always_gives_the_picker_colour_through_set_tint() {
        for state in [
            0,
            crate::game::party::membership::ACTIVE,
            crate::game::party::membership::AVAILABLE,
            crate::game::party::membership::UNAVAILABLE,
            crate::game::party::membership::SUSPENDED,
            crate::game::party::membership::LOCKED_ACTIVE,
        ] {
            let mut body = untinted();
            let applied = refresh_tint(&mut body, state);
            let amount = if state == crate::game::party::membership::UNAVAILABLE {
                PICKER_UNAVAILABLE_TINT
            } else {
                0.0
            };
            let mut expected = untinted();
            assert_eq!(
                applied,
                set_tint(&mut expected, PICKER_TINT_COLOUR, amount),
                "state {state}"
            );
            assert_eq!(body, expected, "state {state}");
            assert_eq!(body.rgb, PICKER_TINT_COLOUR, "state {state}");
            assert_eq!(&applied[..3], &PICKER_TINT_COLOUR[..], "state {state}");
        }
    }

    /// The callers (`SelectEntry` 0x00766040, `DeselectEntry` 0x007661B0) refresh after the state changes: an entry tinted
    /// while unavailable that is refreshed in another state loses the amount, and its weapons with it.
    #[test]
    fn refresh_tint_0x00765830_a_later_refresh_clears_the_unavailable_amount() {
        let mut body = untinted();
        let mut weapon = untinted();
        refresh_tint(&mut body, crate::game::party::membership::UNAVAILABLE);
        refresh_tint(&mut weapon, crate::game::party::membership::UNAVAILABLE);
        assert_eq!(body.alpha, PICKER_UNAVAILABLE_TINT);
        assert_eq!(
            refresh_tint(&mut body, crate::game::party::membership::AVAILABLE),
            [0.0, 0.0, 0.0, 0.0]
        );
        refresh_tint(&mut weapon, crate::game::party::membership::AVAILABLE);
        assert_eq!(body.alpha, 0.0);
        assert_eq!(weapon, body);
    }

    /// The picker lists the hero locked, then a seat per tag of the table: filled by a pool member with that tag, else empty.
    #[test]
    fn the_picker_fills_a_seat_from_the_pool_or_leaves_it_empty() {
        let (w, hero, a, _) = party_of_three();
        let tag_a = w.get(a).unwrap().tag.clone();
        let rows = party_picker_entries(&w, &[tag_a.clone(), "nobody_here".into()]);
        assert_eq!(rows[0].creature, hero);
        assert_eq!(rows[0].state, crate::game::party::membership::LOCKED_ACTIVE);
        assert_eq!(
            (rows[1].creature, rows[1].state),
            (a, crate::game::party::membership::ACTIVE)
        );
        assert_eq!((rows[2].creature, rows[2].state), (OBJECT_INVALID, 0));
    }

    /// The table's tags as plain strings.
    fn tags(t: &[&str]) -> Vec<String> {
        t.iter().map(|s| (*s).to_owned()).collect()
    }

    /// `party_of_three` with tags "a" and "b" on the two followers.
    fn tagged_party() -> (World, u32, u32, u32) {
        let (mut w, hero, a, b) = party_of_three();
        w.get_mut(a).unwrap().tag = "a".into();
        w.get_mut(b).unwrap().tag = "b".into();
        (w, hero, a, b)
    }

    /// 0x006385B8 (`ClearAttribute_0x270` 0x00636090): each build starts from an empty list, so building twice lists the
    /// same entries once.
    #[test]
    fn build_party_picker_list_0x00638580_starts_from_empty() {
        let (w, _, _, _) = tagged_party();
        let once = party_picker_entries(&w, &tags(&["a", "b"]));
        assert_eq!(party_picker_entries(&w, &tags(&["a", "b"])), once);
        assert_eq!(once.len(), 3);
    }

    /// 0x0063861C-0x00638684: the hero's entry is first, with its tag and state 7 (`PUSH 0x7` at 0x0063863F) whatever its
    /// own follower state.
    #[test]
    fn build_party_picker_list_0x00638580_lists_the_hero_first_locked_active() {
        let (mut w, hero, _, _) = tagged_party();
        w.get_mut(hero).unwrap().tag = "player".into();
        crate::game::party::membership::set_follower_state(&mut w, hero, crate::game::party::membership::ACTIVE);
        let rows = party_picker_entries(&w, &tags(&["b", "a"]));
        assert_eq!(
            rows[0],
            PickerEntry {
                creature: hero,
                tag: "player".into(),
                state: crate::game::party::membership::LOCKED_ACTIVE,
            }
        );
    }

    /// The hero is a pool member too (+0x244), and the walk at 0x00638790 leaves nobody out: a row with the hero's tag lists
    /// the hero a second time, with its own follower state from the map (0x00638869) and not the first entry's 7, and no
    /// empty seat.
    #[test]
    fn build_party_picker_list_0x00638580_lists_the_hero_again_under_its_own_row() {
        let (mut w, hero, _, _) = tagged_party();
        w.get_mut(hero).unwrap().tag = "player".into();
        crate::game::party::membership::set_follower_state(&mut w, hero, crate::game::party::membership::ACTIVE);
        let rows = party_picker_entries(&w, &tags(&["player"]));
        let seats: Vec<(u32, &str, i32)> = rows.iter().map(|e| (e.creature, e.tag.as_str(), e.state)).collect();
        assert_eq!(
            seats,
            [
                (hero, "player", crate::game::party::membership::LOCKED_ACTIVE),
                (hero, "player", crate::game::party::membership::ACTIVE)
            ]
        );
    }

    /// 0x00638790-0x006388D4: after the hero, the rows in the table's order, each filled by the pooled member of that tag
    /// with its own follower state (the map at +0x2A8).
    #[test]
    fn build_party_picker_list_0x00638580_fills_each_row_with_its_member_and_state() {
        let (mut w, hero, a, b) = tagged_party();
        crate::game::party::membership::set_follower_state(&mut w, b, crate::game::party::membership::AVAILABLE);
        let rows = party_picker_entries(&w, &tags(&["b", "a"]));
        let seats: Vec<(u32, &str, i32)> = rows.iter().map(|e| (e.creature, e.tag.as_str(), e.state)).collect();
        assert_eq!(seats[0].0, hero);
        assert_eq!(
            seats[1..],
            [
                (b, "b", crate::game::party::membership::AVAILABLE),
                (a, "a", crate::game::party::membership::ACTIVE)
            ]
        );
    }

    /// 0x006388C9: the pool walk goes on after a match, so two pooled members of one tag each have an entry under its row,
    /// in the pool's order, and no empty seat follows.
    #[test]
    fn build_party_picker_list_0x00638580_lists_every_member_of_a_shared_tag() {
        let (mut w, _, a, b) = tagged_party();
        w.get_mut(b).unwrap().tag = "a".into();
        let rows = party_picker_entries(&w, &tags(&["a"]));
        let pool: Vec<u32> = crate::game::party::membership::pool(&w)
            .into_iter()
            .filter(|&o| o == a || o == b)
            .collect();
        assert_eq!(rows[1..].iter().map(|e| e.creature).collect::<Vec<_>>(), pool);
        assert_eq!(rows.len(), 3);
    }

    /// 0x006388ED-0x0063897C: a row whose tag no pooled member has is an empty seat: -1, the row's tag, state 0.
    #[test]
    fn build_party_picker_list_0x00638580_leaves_an_unmatched_row_an_empty_seat() {
        let (w, _, a, _) = tagged_party();
        let rows = party_picker_entries(&w, &tags(&["nobody", "a"]));
        assert_eq!(
            rows[1],
            PickerEntry {
                creature: OBJECT_INVALID,
                tag: "nobody".into(),
                state: 0,
            }
        );
        assert_eq!(rows[2].creature, a);
    }

    /// `std::operator==` (0x004C0DE0 at 0x006387DF) compares the tags exactly: a member whose tag differs in case matches
    /// no row, which stays an empty seat.
    #[test]
    fn build_party_picker_list_0x00638580_compares_tags_with_case() {
        let (w, _, _, _) = tagged_party();
        let rows = party_picker_entries(&w, &tags(&["A"]));
        assert_eq!(rows.len(), 2);
        assert_eq!(
            (rows[1].creature, rows[1].tag.as_str(), rows[1].state),
            (OBJECT_INVALID, "A", 0)
        );
    }

    /// Only the pool (+0x244) is walked, and only for a row's tag: a creature with a row's tag but no follower state is not
    /// listed, nor is a pooled member whose tag has no row.
    #[test]
    fn build_party_picker_list_0x00638580_lists_only_pooled_members_of_a_row() {
        let (mut w, hero, a, b) = tagged_party();
        let here = w.get(hero).unwrap().area;
        let stranger = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        w.get_mut(stranger).unwrap().tag = "c".into();
        let rows = party_picker_entries(&w, &tags(&["c", "a"]));
        let listed: Vec<u32> = rows.iter().map(|e| e.creature).collect();
        assert_eq!(listed, [hero, OBJECT_INVALID, a]);
        assert!(!listed.contains(&b));
    }

    /// 0x00638705 and 0x00638720: with no table (or no rows) the list is the hero alone.
    #[test]
    fn build_party_picker_list_0x00638580_with_no_tags_is_the_hero_alone() {
        let (w, hero, _, _) = tagged_party();
        let rows = party_picker_entries(&w, &[]);
        assert_eq!(rows.iter().map(|e| e.creature).collect::<Vec<_>>(), [hero]);
    }

    /// 0x00766B39: every entry's tint is refreshed as its pose is set: an unavailable one tinted, a chosen one not.
    #[test]
    fn set_opening_poses_refreshes_every_entrys_tint() {
        let mut unavailable = untinted();
        assert_eq!(
            refresh_tint(&mut unavailable, crate::game::party::membership::UNAVAILABLE)[3],
            PICKER_UNAVAILABLE_TINT
        );
        let mut chosen = untinted();
        assert_eq!(
            refresh_tint(&mut chosen, crate::game::party::membership::ACTIVE)[3],
            0.0
        );
    }
}
