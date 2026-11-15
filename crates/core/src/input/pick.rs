//! The cursor's pick (`GameModeExplore`'s 0x0070EAA0 over `World::Raycast`'s classified hits, 0x00648B70; DAOLib dev/GUI.md,
//! "The cursor's pick"): what a hit is by its shape's groups, and which of the ray's hits is taken. The app casts the ray,
//! names each shape's owner and judges each object met.

/// The groups of a creature's coarse selection actor (0x006A1730: "CoarseSelectionActor", groups 0x20000).
pub const SELECTION: u32 = 0x2_0000;
/// The group bit of a shape that is not walkable: `ReadPHYShape` gives a shape it from its file's Nonwalkable byte (`AND
/// EAX, 0x1000000` at 0x0058A136), and `World::Raycast` (0x006497A0) writes the record's byte +0x18 as the groups' byte
/// +0x23 (bits 24 to 31) inverted and masked to its low bit, `~bit 24` (0x0064992B-0x00649933).
pub const NONWALKABLE: u32 = 0x0100_0000;
/// The groups the classifier takes for an object: Items, Creatures, Placeables and the selection group (0x00648B70).
const OBJECT_GROUPS: u32 = 0x1 | 0x2 | 0x4 | SELECTION;
/// The groups the classifier takes for the ground: static geometry (0x20) and a trigger's group (0x8).
const GROUND_GROUPS: u32 = 0x20 | 0x8;

/// One thing the cursor's ray met, as World::Raycast's classifier (0x00648B70) kinds it from the shape's groups.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Met {
    /// Kind 1: static geometry (0x20) or a trigger's group (0x8); walkable unless the shape is Nonwalkable (the record's
    /// byte +0x18, `~bit 24`, 0x0064992B-0x00649933).
    Ground { walkable: bool, at: [f32; 3] },
    /// Kind 2: Items, Creatures, Placeables or the selection group (0x1, 0x2, 0x4, 0x20000) on a shape with an owner.
    Object(u32),
    /// Anything else the mask meets, an object's group with no owner among them: the classifier writes no kind, and
    /// the record keeps the one already in the buffer. INFERRED (#169): taken as kind 0, neither.
    Other,
}

/// The classifier (0x00648B70): an object by its groups when the shape has an owner, else the ground, else neither.
pub fn classify(bits0: u32, owner: Option<u32>, at: [f32; 3]) -> Met {
    if bits0 & OBJECT_GROUPS != 0 {
        owner.map_or(Met::Other, Met::Object)
    } else if bits0 & GROUND_GROUPS != 0 {
        Met::Ground {
            walkable: bits0 & NONWALKABLE == 0,
            at,
        }
    } else {
        Met::Other
    }
}

/// What the pick makes of an object met.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Passed over: the walk goes on to what is behind.
    Skip,
    /// Picked.
    Take,
    /// The walk ends with nothing picked, ground included.
    Stop,
}

/// What the cursor picks: the ground with the point met (game axes), or an object.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Picked {
    Ground { walkable: bool, at: [f32; 3] },
    Object(u32),
    Nothing,
}

/// The pick (0x0070EAA0, ID 16269; DAOLib dev/GUI.md "The cursor's pick") over the ray's hits, nearest first:
///
/// - **Ground** (kind 1): in a room never seen (`CCArea::RoomAt`, the room's +0x100 at 0), unwalkable ground with flag
///   B is taken and the walk goes on, anything else ends the walk with no ground taken; elsewhere the ground is taken,
///   and the walk goes on only with B and the ground unwalkable. B (`flag_b`) is false with the close camera, when any
///   ground ends the walk. The last ground taken is the answer when no object is.
/// - **Neither** (kind 0) ends the walk with that hit, which is no object and no ground: nothing.
/// - **An object** (kind 2): as the caller's verdict says ([`Verdict`]; the app's `object_verdict`). A creature's selection hit (0x20000), which the engine keeps
///   as a fallback that beats the ground after the walk, does not arise here: the app's bodies stand in (its `creature_bodies`).
pub fn pick(
    hits: &[(f32, Met)],
    flag_b: bool,
    hidden_room: impl Fn([f32; 3]) -> bool,
    verdict: impl Fn(u32) -> Verdict,
) -> Picked {
    let mut ground = None;
    for (_, met) in hits {
        match *met {
            Met::Ground { walkable, at } => {
                let goes_on = flag_b && !walkable;
                if hidden_room(at) {
                    if !goes_on {
                        break;
                    }
                    ground = Some((walkable, at));
                } else {
                    ground = Some((walkable, at));
                    if !goes_on {
                        break;
                    }
                }
            }
            Met::Other => return Picked::Nothing,
            Met::Object(id) => match verdict(id) {
                Verdict::Skip => {}
                Verdict::Take => return Picked::Object(id),
                Verdict::Stop => return Picked::Nothing,
            },
        }
    }
    ground.map_or(Picked::Nothing, |(walkable, at)| Picked::Ground { walkable, at })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #256: the pick walks the ray's hits nearest first (0x0070EAA0).
    #[test]
    fn the_pick_walks_the_hits_nearest_first() {
        let ground = |walkable| Met::Ground { walkable, at: [0.0; 3] };
        let seen = |_: [f32; 3]| false;
        let take = |_: u32| Verdict::Take;
        let walk = Picked::Ground {
            walkable: true,
            at: [0.0; 3],
        };
        let exit_then_floor = [(3.0, Met::Object(7)), (5.0, ground(true))];
        // An exit with nothing drawn, met before the floor.
        assert_eq!(pick(&exit_then_floor, true, seen, take), Picked::Object(7));
        // The floor first: what is behind it is not reached.
        assert_eq!(
            pick(&[(3.0, ground(true)), (5.0, Met::Object(7))], true, seen, take),
            walk
        );
        // An object passed over (a placeable not interactive, or its rooms not in view): the ground behind it.
        assert_eq!(pick(&exit_then_floor, true, seen, |_| Verdict::Skip), walk);
        // With flag B, unwalkable ground does not end the walk: the object behind it is picked; with none, that
        // ground, which no move takes. Without B (the close camera), any ground ends it.
        let wall_then_exit = [(3.0, ground(false)), (5.0, Met::Object(7))];
        assert_eq!(pick(&wall_then_exit, true, seen, take), Picked::Object(7));
        assert_eq!(
            pick(&wall_then_exit, false, seen, take),
            Picked::Ground {
                walkable: false,
                at: [0.0; 3]
            }
        );
        assert_eq!(
            pick(&[(3.0, ground(false))], true, seen, take),
            Picked::Ground {
                walkable: false,
                at: [0.0; 3]
            }
        );
        // Walkable ground in a room never seen ends the walk with nothing; unwalkable ground there, with B, is kept.
        assert_eq!(
            pick(&[(3.0, ground(true)), (5.0, Met::Object(7))], true, |_| true, take),
            Picked::Nothing
        );
        assert_eq!(
            pick(&[(3.0, ground(false))], true, |_| true, take),
            Picked::Ground {
                walkable: false,
                at: [0.0; 3]
            }
        );
        // A hit of neither kind ends it with nothing; so does an object with no id, or one refused.
        assert_eq!(
            pick(&[(3.0, Met::Other), (5.0, ground(true))], true, seen, take),
            Picked::Nothing
        );
        assert_eq!(pick(&exit_then_floor, true, seen, |_| Verdict::Stop), Picked::Nothing);
        assert_eq!(pick(&[], true, seen, take), Picked::Nothing);
    }

    /// World::ClassifyHit (0x00648B70): Items 0x1, Creatures 0x2, Placeables 0x4 or the selection group with an owner
    /// is the object, kind 2, with the owner's id.
    #[test]
    fn classify_hit_0x00648b70_an_object_group_with_an_owner_is_that_object() {
        let at = [0.0; 3];
        for groups in [0x1, 0x2, 0x4, SELECTION] {
            assert_eq!(classify(groups, Some(7), at), Met::Object(7), "groups {groups:#x}");
        }
        // An object's group with static geometry too: the object test comes first.
        assert_eq!(classify(0x4 | 0x20, Some(7), at), Met::Object(7));
    }

    /// An object's group with no owner (+0x28 is -1) gets no kind, even with the ground's groups beside it: that branch
    /// writes nothing (0x00648BAF).
    #[test]
    fn classify_hit_0x00648b70_an_object_group_with_no_owner_is_neither_not_the_ground() {
        let at = [0.0; 3];
        for groups in [0x1, 0x2, 0x4, SELECTION, 0x4 | 0x20, 0x1 | 0x8] {
            assert_eq!(classify(groups, None, at), Met::Other, "groups {groups:#x}");
        }
    }

    /// With no object's group, static geometry 0x20 or a trigger's 0x8 is the ground, kind 1, at the point met; that
    /// branch writes the kind alone (0x00648BA1), so the hit's +0x28 makes no difference to it.
    #[test]
    fn classify_hit_0x00648b70_static_geometry_or_a_trigger_is_the_ground() {
        let at = [1.0, 2.0, 3.0];
        for groups in [0x20, 0x8, 0x28] {
            assert_eq!(
                classify(groups, None, at),
                Met::Ground { walkable: true, at },
                "groups {groups:#x}"
            );
            assert_eq!(
                classify(groups, Some(7), at),
                Met::Ground { walkable: true, at },
                "groups {groups:#x}"
            );
        }
    }

    /// With neither an object's group nor the ground's, the hit gets no kind (0x00648B9B).
    #[test]
    fn classify_hit_0x00648b70_any_other_group_is_neither() {
        let at = [0.0; 3];
        for groups in [0, 0x10, 0x200, 0x1000, 0x8000_0000] {
            assert_eq!(classify(groups, None, at), Met::Other, "groups {groups:#x}");
            assert_eq!(classify(groups, Some(7), at), Met::Other, "groups {groups:#x}");
        }
    }

    /// Bits outside the six the classifier tests do not change the kind: Nonwalkable, 0x1000 and the high bits.
    #[test]
    fn classify_hit_0x00648b70_other_bits_do_not_change_the_kind() {
        let at = [0.0; 3];
        let extra = NONWALKABLE | 0x1000 | 0x8200_0000;
        assert_eq!(classify(0x4 | extra, Some(7), at), Met::Object(7));
        assert_eq!(classify(0x4 | extra, None, at), Met::Other);
        assert!(matches!(classify(0x20 | extra, None, at), Met::Ground { .. }));
        assert_eq!(classify(extra, Some(7), at), Met::Other);
        // Walkability is Raycast's (0x0064992B), not the kind's: the ground stays the ground either way.
        assert_eq!(classify(0x20, None, at), Met::Ground { walkable: true, at });
        assert_eq!(
            classify(0x20 | NONWALKABLE, None, at),
            Met::Ground { walkable: false, at }
        );
    }
}
