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
    /// the record keeps the one already in the buffer. INFERRED (#169): taken as kind 0, neither. With it the record's
    /// object id (+0x14), which `World::Raycast` writes whatever the kind (`result.objectId = hit.objectId`): the shape's
    /// owner, none for a shape with none.
    Other(Option<u32>),
}

/// The classifier (0x00648B70): an object by its groups when the shape has an owner, else the ground, else neither.
pub fn classify(bits0: u32, owner: Option<u32>, at: [f32; 3]) -> Met {
    if bits0 & OBJECT_GROUPS != 0 {
        owner.map_or(Met::Other(None), Met::Object)
    } else if bits0 & GROUND_GROUPS != 0 {
        Met::Ground {
            walkable: bits0 & NONWALKABLE == 0,
            at,
        }
    } else {
        Met::Other(owner)
    }
}

/// One record of the ray's hits as the pick reads it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    /// How far along the ray it was met: the records come nearest first.
    pub distance: f32,
    /// Its kind (+0x10) with the kind's own fields.
    pub met: Met,
    /// The record's groups (+0x24) hold the selection group ([`SELECTION`], `TEST dword ptr [EBP + 0x14], 0x20000` at
    /// 0x0070ECC7): the hit is on a creature's coarse selection actor, not on its body.
    pub selection: bool,
}

impl Hit {
    /// The record of a shape met: the classifier's kind ([`classify`]) and whether its groups hold the selection group.
    pub fn of(distance: f32, bits0: u32, owner: Option<u32>, at: [f32; 3]) -> Self {
        Self {
            distance,
            met: classify(bits0, owner, at),
            selection: bits0 & SELECTION != 0,
        }
    }
}

/// `World::Raycast` (0x006497A0): which of the scene's hits, in the order met, are written into the caller's buffer of
/// `most` records (its second argument; both callers, `CastCursorRay` 0x0070B590 and `PickEntryUnderCursor` 0x007675B0,
/// pass 0x20). `record` gives a hit's shape owner (the scene record's +0x28, none for -1) and groups (+0x20). A hit is
/// passed over when a record already kept has its owner (0x006498B1..0x006498D4), unless `selection_volumes` (the sixth
/// argument, which also ORs [`SELECTION`] into the cast's mask, 0x00649841) is set and either hit's groups hold
/// [`SELECTION`]: a creature's coarse selection actor and its body are both kept. Hits with no owner are all kept. The
/// buffer full, the rest are dropped (0x00649948).
pub fn raycast<T>(
    met: impl IntoIterator<Item = T>,
    most: usize,
    selection_volumes: bool,
    record: impl Fn(&T) -> (Option<u32>, u32),
) -> Vec<T> {
    let mut kept: Vec<T> = Vec::new();
    for hit in met {
        let (owner, groups) = record(&hit);
        let repeats = owner.is_some_and(|owner| {
            kept.iter().any(|k| {
                let (kept_owner, kept_groups) = record(k);
                kept_owner == Some(owner)
                    && (!selection_volumes || (groups & SELECTION == 0 && kept_groups & SELECTION == 0))
            })
        });
        if repeats {
            continue;
        }
        kept.push(hit);
        if kept.len() >= most {
            break;
        }
    }
    kept
}

/// What the pick makes of an object met.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Passed over: the walk goes on to what is behind.
    Skip,
    /// Picked: its slot 0x194 answers true.
    Take,
    /// Its slot 0x194 answers false: the walk ends with nothing picked, ground included.
    Stop,
}

/// What the cursor picks: the ground with the point met (game axes), or an object.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Picked {
    Ground { walkable: bool, at: [f32; 3] },
    Object(u32),
    Nothing,
}

/// `GameModeExplore::PickUnderCursor` (0x0070EAA0, ID 16269; DAOLib dev/GUI.md "The cursor's pick") over the ray's hits,
/// nearest first:
///
/// - **Ground** (kind 1): in a room never seen (`CCArea::RoomAt`, the room's +0x100 at 0), unwalkable ground with flag
///   B is taken and the walk goes on, anything else ends the walk with no ground taken; elsewhere the ground is taken,
///   and the walk goes on only with B and the ground unwalkable. B (`flag_b`) is false with the close camera, when any
///   ground ends the walk.
/// - **Neither** (kind 0) ends the walk with that hit, which is no object and no ground: nothing.
/// - **An object** (kind 2) the caller's verdict passes over ([`Verdict::Skip`]; [`creature_verdict`] and the app's
///   `object_verdict`) is walked past. Met on a shape outside the selection group it ends the walk (0x0070ED8E): taken
///   when its slot 0x194 answers ([`Verdict::Take`]), else nothing at all, whatever was met before it.
/// - **A selection hit** (the record's groups hold 0x20000, 0x0070ECC7: a creature's coarse selection actor) takes
///   nothing on the spot. A living creature's (`alive`: its slot 0x1D0, `CCCreature::IsDead` 0x006A3660, at 0,
///   0x0070ECDE) becomes the fallback when there is none yet, or when it is the creature the last pick kept (0x0070ECE4
///   to 0x0070ECFE), and the walk goes on.
///
/// After the walk the fallback beats any ground (0x0070ED2A): it is the answer when its slot 0x194 answers, else
/// nothing (0x0070ED6E). With no fallback the last ground taken is the answer, and with neither, nothing.
///
/// `last` is the id the pick keeps between picks (+0x6E8, -1 for none): the object taken (0x0070EDC1, 0x0070ED4B), none
/// when the pick ends with nothing (0x0070ED77, 0x0070EDA5, 0x0070EDF2), and as it was when the ground is the answer
/// (0x0070EDD1 to 0x0070EDEE write nothing). A hit of neither kind leaves its record's id there (`MOV ECX, [ESI+0x14]`
/// at 0x0070EDBE, stored at 0x0070EDC1): the shape's owner, or none.
///
/// Left: the returns with the pointer over the interface (0x0070EAC1), with no area (0x0070EB0A) and with no party
/// (0x0070EBAD), which leave +0x6E8 as it was, are the caller's not to ask; an object's id naming no object (0x0070EBE2,
/// 0x0070ED62), which the exe answers as that record, does not arise, a shape leaving the scene with its object; nor
/// does a selection hit on what is no creature (0x0070EC2F), the selection group being a creature's actor's alone
/// (0x006A1730).
pub fn pick(
    hits: &[Hit],
    flag_b: bool,
    last: &mut Option<u32>,
    hidden_room: impl Fn([f32; 3]) -> bool,
    verdict: impl Fn(u32) -> Verdict,
    alive: impl Fn(u32) -> bool,
) -> Picked {
    let mut ground = None;
    let mut fallback: Option<(u32, Verdict)> = None;
    for hit in hits {
        match hit.met {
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
            Met::Other(owner) => {
                *last = owner;
                return Picked::Nothing;
            }
            Met::Object(id) => match verdict(id) {
                Verdict::Skip => {}
                judged if hit.selection => {
                    if alive(id) && (fallback.is_none() || *last == Some(id)) {
                        fallback = Some((id, judged));
                    }
                }
                Verdict::Take => {
                    *last = Some(id);
                    return Picked::Object(id);
                }
                Verdict::Stop => {
                    *last = None;
                    return Picked::Nothing;
                }
            },
        }
    }
    match (fallback, ground) {
        (Some((id, Verdict::Take)), _) => {
            *last = Some(id);
            Picked::Object(id)
        }
        (Some(_), _) | (None, None) => {
            *last = None;
            Picked::Nothing
        }
        (None, Some((walkable, at))) => Picked::Ground { walkable, at },
    }
}

/// What `GameModeExplore::PickUnderCursor` (0x0070EAA0) makes of a creature it meets, by its body or its selection
/// actor (after the fade and +0x23C tests, the caller's):
///
/// - passed over when its slot 0x190 (`CCCreature::IsPickable` 0x006BA810, the call at 0x0070EC18) answers false;
/// - passed over when it is the creature the pick skips (`skips`: [`crate::gui::system::pick_skips`], 0x0070EC41 to
///   0x0070EC88);
/// - passed over when it is dead (slot 0x1D0 answers 1, 0x0070EC9A) with no lootable body bag
///   (`CCCreature::HasLootableBodyBag` 0x006AB100, `has_lootable_body_bag`);
/// - passed over when the aim takes the ground (`aim_target_type`, `GameModeExplore::GetAimTargetType` 0x0070ABE0: the
///   aimed ability's TargetType or a script request's mask, 0 with no aim; its ground bit, `TEST AL, 0x20` at
///   0x0070ECB4) and `GameModeExplore::ValidTarget` (0x0070D550) refuses the creature: the ray goes on to the ground
///   behind it;
/// - else as its slot 0x194 answers (`CCObject::GetObjectInteractive` 0x0069A020, the entry of the creature's vtable
///   0x00B10484: its interactive byte +0x42C): taken, or the walk ended with nothing.
pub fn creature_verdict(
    w: &crate::world::World,
    id: u32,
    skips: u32,
    aim_target_type: i32,
    has_lootable_body_bag: impl FnOnce() -> bool,
) -> Verdict {
    let aims_at_ground = aim_target_type & crate::game::combat::ability::TARGET_GROUND != 0;
    if !crate::world::creature::pickable::is_pickable(w, id)
        || id == skips
        || (w.creature_dead(id) && !has_lootable_body_bag())
        || (aims_at_ground && !crate::gui::explore_targeting::valid_target(w, id, aim_target_type))
    {
        Verdict::Skip
    } else if w.standing(id).is_some_and(crate::world::interact::interactive) {
        Verdict::Take
    } else {
        Verdict::Stop
    }
}

/// `GameModeExplore::UpdateCursor` (0x0070F270): what is under the cursor after a pick, built anew each time (+0xCC to -1,
/// +0xD0 and +0xD4 to 0 at 0x0070F287-0x0070F29B). A portrait's creature (`GUITargetedPlayer`, neither 0 nor -1:
/// [`crate::gui::system::targeted_player`]) is the object whatever the pick met (0x0070F2A7-0x0070F2C0). Otherwise an object
/// the pick took is the object (kind 2, 0x0070F2B7). Ground the pick took (kind 1, 0x0070F2C8) is kept, with
/// `GameModeExplore::CanMoveTo`'s (0x0070C840) answer for it as its walkable byte (+0xD4, 0x0070F2DB), not the record's
/// own; `can_move_to` gets the point and the record's byte. Nothing picked is nothing.
pub fn update_cursor(
    targeted_player: Option<u32>,
    picked: Picked,
    can_move_to: impl FnOnce([f32; 3], bool) -> bool,
) -> Picked {
    if let Some(id) = targeted_player {
        return Picked::Object(id);
    }
    match picked {
        Picked::Ground { walkable, at } => Picked::Ground {
            walkable: can_move_to(at, walkable),
            at,
        },
        other => other,
    }
}

/// `GameModeExplore::UpdateHighlightedObject` (0x0070D6E0), after each pick (0x00713071, right on `UpdateCursor`): where
/// the object last highlighted (+0x6F0) and the cursor object (+0xCC), each as `GetObjectById` (0x005D5BE0) finds it, are
/// not the same, the old one is given `SetHighlighted(0)` (slot 0x1AC) and +0x6F0 set to -1, then the new one
/// `SetHighlighted(1)` and +0x6F0 its id. Neither found, nothing is done: +0x6F0 keeps the id of one since gone.
pub fn update_highlighted_object(world: &mut crate::world::World, cursor: Option<u32>) {
    let old = world.interface.highlighted_object.filter(|&id| world.get(id).is_some());
    let new = cursor.filter(|&id| world.get(id).is_some());
    if old == new {
        return;
    }
    if let Some(old) = old {
        set_highlighted(world, old, false);
        world.interface.highlighted_object = None;
    }
    if let Some(new) = new {
        set_highlighted(world, new, true);
        world.interface.highlighted_object = Some(new);
    }
}

/// Slot 0x1AC: `CCObject::SetHighlighted` (0x00694E10) writes the object's byte (+0x42D); a creature's
/// (`CCCreature::SetHighlighted` 0x0069FFB0) also gives the same to its recorded body bag (+0x790) where `GetPlaceableById`
/// (0x005D5B40) finds it and it is still a body bag (+0x600, 0x0069FFD4).
fn set_highlighted(world: &mut crate::world::World, id: u32, on: bool) {
    let Some(m) = world.model_state_mut(id) else { return };
    m.highlighted = on;
    let Some(o) = world
        .get(id)
        .filter(|o| o.kind == crate::world::state::object::ObjectType::Creature)
    else {
        return;
    };
    let bag = crate::game::combat::body_bag::recorded_body_bag(o);
    let is_bag = world.get(bag).is_some_and(|b| {
        b.kind == crate::world::state::object::ObjectType::Placeable
            && b.placeable
                .as_ref()
                .map(|h| h.container.is_body_bag)
                .as_ref()
                .copied()
                .unwrap_or(0)
                != 0
    });
    if is_bag && let Some(b) = world.model_state_mut(bag) {
        b.highlighted = on;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 0x0070F287-0x0070F29B: the answer is built anew each pick, so a pick that met nothing leaves nothing, and no
    /// CanMoveTo is asked.
    #[test]
    fn update_cursor_0x0070f270_clears_what_the_last_pick_left() {
        let mut asked = false;
        assert_eq!(
            update_cursor(None, Picked::Nothing, |_, _| {
                asked = true;
                true
            }),
            Picked::Nothing
        );
        assert!(!asked);
    }

    /// 0x0070F2A7-0x0070F2C0: a portrait's creature is the object over the pick's ground or object, and CanMoveTo is not
    /// asked.
    #[test]
    fn update_cursor_0x0070f270_a_portraits_creature_stands_for_the_pick() {
        let ground = Picked::Ground {
            walkable: true,
            at: [1.0, 2.0, 3.0],
        };
        let mut asked = false;
        assert_eq!(
            update_cursor(Some(9), ground, |_, _| {
                asked = true;
                true
            }),
            Picked::Object(9)
        );
        assert!(!asked);
        assert_eq!(
            update_cursor(Some(9), Picked::Object(7), |_, _| true),
            Picked::Object(9)
        );
        assert_eq!(update_cursor(Some(9), Picked::Nothing, |_, _| true), Picked::Object(9));
    }

    /// 0x0070F2B7-0x0070F2C0: with no portrait, the object the pick took is the cursor object, and CanMoveTo is not asked.
    #[test]
    fn update_cursor_0x0070f270_takes_the_picks_object() {
        let mut asked = false;
        assert_eq!(
            update_cursor(None, Picked::Object(7), |_, _| {
                asked = true;
                false
            }),
            Picked::Object(7)
        );
        assert!(!asked);
    }

    /// 0x0070F2C0: the attribute's value is stored as the cursor object without being looked up: the rule is given no
    /// world to ask, and any id the attribute holds that is neither 0 nor -1 comes out as it went in.
    #[test]
    fn update_cursor_0x0070f270_stores_the_attributes_id_unexamined() {
        let id = 0x7FFF_FFF0;
        let portrait = crate::gui::system::targeted_player(i64::from(id));
        assert_eq!(portrait, Some(id));
        assert_eq!(
            update_cursor(portrait, Picked::Nothing, |_, _| false),
            Picked::Object(id)
        );
    }

    /// 0x0070F2A9, 0x0070F2AE: an attribute at 0 or -1 is no portrait's creature, and the pick's record decides.
    #[test]
    fn update_cursor_0x0070f270_an_attribute_of_0_or_minus_1_leaves_the_pick() {
        for value in [0, -1] {
            let portrait = crate::gui::system::targeted_player(value);
            assert_eq!(
                update_cursor(portrait, Picked::Object(7), |_, _| false),
                Picked::Object(7)
            );
            assert_eq!(update_cursor(portrait, Picked::Nothing, |_, _| false), Picked::Nothing);
        }
    }

    /// 0x0070F27B before 0x0070F2A2: the pick is made first, so its kept id (+0x6E8) is the object it took even when a
    /// portrait's creature then stands for its answer.
    #[test]
    fn update_cursor_0x0070f270_picks_before_the_portrait_stands_in() {
        let hits = [Hit {
            distance: 1.0,
            met: Met::Object(7),
            selection: false,
        }];
        let mut last = None;
        let picked = pick(&hits, false, &mut last, |_| false, |_| Verdict::Take, |_| true);
        assert_eq!(picked, Picked::Object(7));
        assert_eq!(update_cursor(Some(9), picked, |_, _| false), Picked::Object(9));
        assert_eq!(last, Some(7));
    }

    /// 0x0070F2C8-0x0070F2DB: the pick's ground is kept at its point, its walkable byte CanMoveTo's answer, which is given the
    /// point and the record's own byte: a walkable record CanMoveTo refuses is not walkable.
    #[test]
    fn update_cursor_0x0070f270_judges_the_ground_by_can_move_to() {
        let at = [1.0, 2.0, 3.0];
        let mut seen = None;
        let judged = update_cursor(None, Picked::Ground { walkable: true, at }, |p, byte| {
            seen = Some((p, byte));
            false
        });
        assert_eq!(judged, Picked::Ground { walkable: false, at });
        assert_eq!(seen, Some((at, true)));
        assert_eq!(
            update_cursor(None, Picked::Ground { walkable: false, at }, |_, byte| byte),
            Picked::Ground { walkable: false, at }
        );
        assert_eq!(
            update_cursor(None, Picked::Ground { walkable: true, at }, |_, _| true),
            Picked::Ground { walkable: true, at }
        );
    }

    /// Fixture ids: an object whose slot 0x194 answers true, one whose answers false, one passed over, a second taken
    /// one, and a dead creature (taken by its verdict, slot 0x1D0 not 0).
    const TAKEN: u32 = 7;
    const REFUSED: u32 = 8;
    const PASSED: u32 = 9;
    const OTHER_TAKEN: u32 = 10;
    const DEAD: u32 = 11;
    /// The id the pick kept before, in the tests that watch it.
    const BEFORE: u32 = 99;

    fn ground(walkable: bool) -> Hit {
        Hit {
            distance: 0.0,
            met: Met::Ground { walkable, at: [0.0; 3] },
            selection: false,
        }
    }

    /// A hit on an object's shape outside the selection group.
    fn body(id: u32) -> Hit {
        Hit {
            distance: 0.0,
            met: Met::Object(id),
            selection: false,
        }
    }

    /// A hit on a creature's selection actor.
    fn selection(id: u32) -> Hit {
        Hit::of(0.0, SELECTION, Some(id), [0.0; 3])
    }

    fn floor(walkable: bool) -> Picked {
        let at = [0.0; 3];
        Picked::Ground { walkable, at }
    }

    /// The pick's answer over `hits` with flag B, every room seen and no id kept.
    fn seen(hits: &[Hit]) -> Picked {
        walk(hits, true, false, None).0
    }

    /// The pick's answer and the id kept after, with flag B, every room seen and [`BEFORE`] kept.
    fn kept(hits: &[Hit]) -> (Picked, Option<u32>) {
        walk(hits, true, false, Some(BEFORE))
    }

    /// The pick over `hits` with every room seen (or none, `hidden`) and the fixture ids' verdicts; the id kept after.
    fn walk(hits: &[Hit], flag_b: bool, hidden: bool, before: Option<u32>) -> (Picked, Option<u32>) {
        let mut last = before;
        let picked = pick(
            hits,
            flag_b,
            &mut last,
            |_| hidden,
            |id| match id {
                REFUSED => Verdict::Stop,
                PASSED => Verdict::Skip,
                _ => Verdict::Take,
            },
            |id| id != DEAD,
        );
        (picked, last)
    }

    /// 0x0070EB82-0x0070EB9B, 0x0070ED88: ground in a seen room is taken and ends the walk, so what is behind walkable
    /// ground is not reached, with flag B or without.
    #[test]
    fn pick_under_cursor_0x0070eaa0_walkable_ground_in_a_seen_room_ends_the_walk() {
        let floor_then_exit = [ground(true), body(TAKEN)];
        for flag_b in [true, false] {
            assert_eq!(walk(&floor_then_exit, flag_b, false, None).0, floor(true));
        }
    }

    /// 0x0070EB82-0x0070EB97: with flag B unwalkable ground is taken and the walk goes on, to the object behind it or,
    /// with none, to that ground as the answer; without flag B any ground ends the walk.
    #[test]
    fn pick_under_cursor_0x0070eaa0_flag_b_walks_on_past_unwalkable_ground() {
        let wall_then_exit = [ground(false), body(TAKEN)];
        assert_eq!(seen(&wall_then_exit), Picked::Object(TAKEN));
        assert_eq!(seen(&[ground(false)]), floor(false));
        assert_eq!(walk(&wall_then_exit, false, false, None).0, floor(false));
        // The last ground taken is the answer.
        assert_eq!(seen(&[ground(false), ground(true)]), floor(true));
    }

    /// 0x0070EB5B-0x0070EB7D: ground in a room never seen ends the walk with no ground taken, unless flag B is set and
    /// it is unwalkable, when it is taken and the walk goes on.
    #[test]
    fn pick_under_cursor_0x0070eaa0_ground_in_a_room_never_seen() {
        let floor_then_exit = [ground(true), body(TAKEN)];
        let wall_then_exit = [ground(false), body(TAKEN)];
        assert_eq!(walk(&floor_then_exit, true, true, None).0, Picked::Nothing);
        assert_eq!(walk(&wall_then_exit, false, true, None).0, Picked::Nothing);
        assert_eq!(walk(&[ground(false)], true, true, None).0, floor(false));
        assert_eq!(walk(&wall_then_exit, true, true, None).0, Picked::Object(TAKEN));
    }

    /// When the cursor's ray ends on a shape of neither kind, the pick shall keep that shape's owner as the object last
    /// picked, none for a shape with no owner, and answer nothing. [PickUnderCursor 0x0070EAA0: 0x0070EDBE,
    /// 0x0070EDC1; World::Raycast 0x006497A0 writes the record's id whatever its kind]
    #[test]
    fn a_hit_of_neither_kind_leaves_its_shapes_owner_as_the_object_last_picked() {
        /// A group the classifier gives no kind (0x200), on a shape with an owner and on one with none.
        const NO_KIND: u32 = 0x200;
        let owned = Hit::of(0.0, NO_KIND, Some(TAKEN), [0.0; 3]);
        assert_eq!(kept(&[owned, body(TAKEN)]), (Picked::Nothing, Some(TAKEN)));
        let unowned = Hit::of(0.0, NO_KIND, None, [0.0; 3]);
        assert_eq!(kept(&[unowned]), (Picked::Nothing, None));
    }

    /// 0x0070EBC6 to 0x0070EDBE: a hit of neither kind ends the walk with a record that is no object and no ground,
    /// ground taken before it included.
    #[test]
    fn pick_under_cursor_0x0070eaa0_a_hit_of_neither_kind_ends_with_nothing() {
        let other = Hit::of(0.0, 0, None, [0.0; 3]);
        assert_eq!(other.met, Met::Other(None));
        assert_eq!(seen(&[other, ground(true)]), Picked::Nothing);
        assert_eq!(seen(&[ground(false), other, body(TAKEN)]), Picked::Nothing);
    }

    /// 0x0070ED0C: an object passed over is walked past, to the object or the ground behind it.
    #[test]
    fn pick_under_cursor_0x0070eaa0_an_object_passed_over_is_walked_past() {
        assert_eq!(seen(&[body(PASSED), ground(true)]), floor(true));
        assert_eq!(seen(&[body(PASSED), body(TAKEN)]), Picked::Object(TAKEN));
        assert_eq!(seen(&[selection(PASSED), ground(true)]), floor(true));
    }

    /// 0x0070ED8E-0x0070EDC1: an object met outside the selection group whose slot 0x194 answers is picked at once,
    /// and the kept id becomes its id.
    #[test]
    fn pick_under_cursor_0x0070eaa0_a_direct_hit_is_taken_and_kept() {
        let hits = [body(TAKEN), ground(true), body(OTHER_TAKEN)];
        assert_eq!(kept(&hits), (Picked::Object(TAKEN), Some(TAKEN)));
    }

    /// 0x0070ED9A-0x0070EDA5: a direct hit whose slot 0x194 answers false ends the pick with nothing, the ground and
    /// the fallback met before it included, and the kept id becomes none.
    #[test]
    fn pick_under_cursor_0x0070eaa0_a_direct_hit_refused_ends_with_nothing() {
        assert_eq!(kept(&[body(REFUSED), ground(true)]), (Picked::Nothing, None));
        let behind = [selection(TAKEN), ground(false), body(REFUSED)];
        assert_eq!(kept(&behind), (Picked::Nothing, None));
    }

    /// 0x0070ECC7-0x0070ECFE, 0x0070ED2A-0x0070ED4B: a selection hit on a living creature takes nothing on the spot;
    /// after the walk the creature beats the ground taken, and the kept id becomes its id.
    #[test]
    fn pick_under_cursor_0x0070eaa0_a_selection_hit_is_a_fallback_that_beats_the_ground() {
        let taken = (Picked::Object(TAKEN), Some(TAKEN));
        assert_eq!(kept(&[selection(TAKEN), ground(true)]), taken);
        // The ground first ends the walk: the selection hit behind it is not reached.
        assert_eq!(seen(&[ground(true), selection(TAKEN)]), floor(true));
        // With nothing behind it the fallback is still the answer.
        assert_eq!(seen(&[selection(TAKEN)]), Picked::Object(TAKEN));
    }

    /// 0x0070ED8E returns without reading the fallback: a direct hit later in the walk wins over a selection hit met
    /// before it.
    #[test]
    fn pick_under_cursor_0x0070eaa0_a_direct_hit_behind_a_selection_hit_wins() {
        let hits = [selection(TAKEN), body(OTHER_TAKEN), ground(true)];
        assert_eq!(kept(&hits), (Picked::Object(OTHER_TAKEN), Some(OTHER_TAKEN)));
    }

    /// 0x0070ECE4-0x0070ECFE: of several living creatures' selection hits the first met is the fallback, unless a
    /// later one is the creature the last pick kept, which replaces it.
    #[test]
    fn pick_under_cursor_0x0070eaa0_the_last_picks_creature_replaces_the_fallback() {
        let two = [selection(TAKEN), selection(OTHER_TAKEN), ground(true)];
        let with_last = |last: Option<u32>| walk(&two, true, false, last);
        assert_eq!(with_last(None).0, Picked::Object(TAKEN));
        assert_eq!(with_last(Some(BEFORE)).0, Picked::Object(TAKEN));
        let other = (Picked::Object(OTHER_TAKEN), Some(OTHER_TAKEN));
        assert_eq!(with_last(Some(OTHER_TAKEN)), other);
        assert_eq!(with_last(Some(TAKEN)).0, Picked::Object(TAKEN));
    }

    /// 0x0070ECE0: a selection hit on a dead creature (slot 0x1D0 not 0) is no fallback, even the last pick's.
    #[test]
    fn pick_under_cursor_0x0070eaa0_a_dead_creatures_selection_hit_is_no_fallback() {
        let dead_then_floor = [selection(DEAD), ground(true)];
        assert_eq!(walk(&dead_then_floor, true, false, Some(DEAD)).0, floor(true));
        assert_eq!(seen(&[selection(DEAD), selection(TAKEN)]), Picked::Object(TAKEN));
        // The same creature's body is a direct hit, dead or not.
        assert_eq!(seen(&[body(DEAD), ground(true)]), Picked::Object(DEAD));
    }

    /// 0x0070ED6E-0x0070ED77: a fallback whose slot 0x194 answers false gives nothing, even with ground taken, and
    /// the kept id becomes none.
    #[test]
    fn pick_under_cursor_0x0070eaa0_a_fallback_refused_gives_nothing() {
        assert_eq!(kept(&[selection(REFUSED), ground(true)]), (Picked::Nothing, None));
    }

    /// 0x0070EDD1-0x0070EDEE write nothing to +0x6E8: with the ground the answer the kept id is as it was. 0x0070EDF2:
    /// with nothing met or taken it becomes none.
    #[test]
    fn pick_under_cursor_0x0070eaa0_the_ground_leaves_the_kept_id_and_nothing_clears_it() {
        assert_eq!(kept(&[ground(true)]), (floor(true), Some(BEFORE)));
        assert_eq!(kept(&[]), (Picked::Nothing, None));
        assert_eq!(kept(&[body(PASSED)]), (Picked::Nothing, None));
        // Ground in a room never seen, not taken.
        let hidden = walk(&[ground(true)], true, true, Some(BEFORE));
        assert_eq!(hidden, (Picked::Nothing, None));
    }

    /// A record's selection flag is its groups' 0x20000 bit (0x0070ECC7), beside the classifier's kind.
    #[test]
    fn pick_under_cursor_0x0070eaa0_a_record_is_a_selection_hit_by_its_groups() {
        assert_eq!(selection(TAKEN).met, Met::Object(TAKEN));
        assert!(selection(TAKEN).selection);
        assert!(Hit::of(0.0, 0x2 | SELECTION, Some(TAKEN), [0.0; 3]).selection);
        for groups in [0x1, 0x2, 0x4, 0x20] {
            let hit = Hit::of(0.0, groups, Some(TAKEN), [0.0; 3]);
            assert!(!hit.selection, "groups {groups:#x}");
        }
    }

    use crate::game::combat::ability::TARGET_GROUND;
    use crate::gui::explore_targeting::{TARGET_HOSTILE, TARGET_SELF};
    use crate::scripting::value::OBJECT_INVALID;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// A world with its hero alive, active in the party and the one selected (so controlled), and a living creature
    /// outside the party.
    fn with_stranger() -> (World, u32, u32) {
        let mut w = World::default();
        let hero = w.hero();
        let area = w.place(hero).map_or(0, |o| o.area);
        let stranger = w.add(ObjectType::Creature, "s", "s", area, crate::math::Vec3::ZERO);
        crate::game::party::membership::set_follower_state(&mut w, hero, 1);
        w.party_state.selection.put(&[hero]);
        crate::test_support::set_health(&mut w, hero, 10.0);
        crate::test_support::set_health(&mut w, stranger, 10.0);
        (w, hero, stranger)
    }

    /// The verdict with `skips` the creature the pick skips, nothing aimed and no body bag.
    fn skipping(w: &World, id: u32, skips: u32) -> Verdict {
        creature_verdict(w, id, skips, 0, || false)
    }

    /// The verdict with no creature skipped, nothing aimed and no body bag.
    fn plain(w: &World, id: u32) -> Verdict {
        skipping(w, id, OBJECT_INVALID)
    }

    /// 0x0070EC18-0x0070EC1C: a creature whose slot 0x190 (`IsPickable` 0x006BA810) answers false is passed over: one
    /// stealthed outside the party.
    #[test]
    fn pick_under_cursor_0x0070eaa0_a_creature_not_pickable_is_passed_over() {
        let (mut w, _, stranger) = with_stranger();
        assert_eq!(plain(&w, stranger), Verdict::Take);
        crate::test_support::creature_data_mut(w.get_mut(stranger).unwrap())
            .concealment
            .stealth_mode = 1;
        assert_eq!(plain(&w, stranger), Verdict::Skip);
    }

    /// 0x0070EC41-0x0070EC88: the one selected member is passed over only while the camera is not the tactical one and
    /// nothing is aimed; any other creature is not.
    #[test]
    fn pick_under_cursor_0x0070eaa0_the_one_selected_member_is_passed_over() {
        let (w, hero, stranger) = with_stranger();
        let skips = |tactical, aiming| crate::gui::system::pick_skips(&w, tactical, aiming);
        assert_eq!(skips(false, false), hero);
        assert_eq!(skipping(&w, hero, skips(false, false)), Verdict::Skip);
        assert_eq!(skipping(&w, stranger, skips(false, false)), Verdict::Take);
        for (tactical, aiming) in [(true, false), (false, true), (true, true)] {
            assert_eq!(skips(tactical, aiming), OBJECT_INVALID);
            assert_eq!(skipping(&w, hero, skips(tactical, aiming)), Verdict::Take);
        }
    }

    /// 0x0070EC9A-0x0070ECA8: a dead creature with no lootable body bag is passed over, one with a lootable body bag
    /// is not; a living one's body bag is not asked for.
    #[test]
    fn pick_under_cursor_0x0070eaa0_a_dead_creature_needs_a_lootable_body_bag() {
        let (mut w, _, stranger) = with_stranger();
        let mut asked = false;
        let alive = creature_verdict(&w, stranger, OBJECT_INVALID, 0, || {
            asked = true;
            false
        });
        assert_eq!((alive, asked), (Verdict::Take, false));
        crate::test_support::set_health(&mut w, stranger, 0.0);
        assert!(w.creature_dead(stranger));
        assert_eq!(plain(&w, stranger), Verdict::Skip);
        let with_bag = creature_verdict(&w, stranger, OBJECT_INVALID, 0, || true);
        assert_eq!(with_bag, Verdict::Take);
    }

    /// 0x0070ECAA-0x0070ECC5: with the aim's ground bit 0x20 a creature `ValidTarget` (0x0070D550) refuses is passed
    /// over and one it takes is not; without the bit `ValidTarget` is not asked. The controlled creature needs the
    /// self bit.
    #[test]
    fn pick_under_cursor_0x0070eaa0_an_aim_at_the_ground_passes_over_an_invalid_target() {
        let (w, hero, _) = with_stranger();
        let controlled = crate::game::party::selection::controlled(&w);
        assert_eq!(controlled, hero);
        let aimed = |target_type| creature_verdict(&w, controlled, OBJECT_INVALID, target_type, || false);
        assert!(!crate::gui::explore_targeting::valid_target(
            &w,
            controlled,
            TARGET_GROUND
        ));
        assert_eq!(aimed(TARGET_GROUND), Verdict::Skip);
        assert_eq!(aimed(TARGET_GROUND | TARGET_HOSTILE), Verdict::Skip);
        assert_eq!(aimed(TARGET_GROUND | TARGET_SELF), Verdict::Take);
        assert_eq!(aimed(TARGET_HOSTILE), Verdict::Take);
        assert_eq!(aimed(0), Verdict::Take);
    }

    /// 0x0070ED8E-0x0070ED9C: a creature not passed over is taken when its interactive byte (+0x42C, slot 0x194,
    /// `GetObjectInteractive` 0x0069A020) is set, and ends the walk with nothing when it is clear. A party member is
    /// pickable whatever the byte (0x006BA82F), so it is the hero that reaches the test with it clear.
    #[test]
    fn pick_under_cursor_0x0070eaa0_a_creature_is_taken_by_its_interactive_byte() {
        let (mut w, hero, stranger) = with_stranger();
        assert!(crate::world::creature::pickable::is_pickable(&w, hero));
        assert_eq!(plain(&w, hero), Verdict::Take);
        w.standing_mut(hero).unwrap().interaction.interactive = false;
        assert!(crate::world::creature::pickable::is_pickable(&w, hero));
        assert_eq!(plain(&w, hero), Verdict::Stop);
        // Outside the party a clear byte fails slot 0x190 first: passed over.
        w.standing_mut(stranger).unwrap().interaction.interactive = false;
        assert_eq!(plain(&w, stranger), Verdict::Skip);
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
            assert_eq!(classify(groups, None, at), Met::Other(None), "groups {groups:#x}");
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
            assert_eq!(classify(groups, None, at), Met::Other(None), "groups {groups:#x}");
            assert_eq!(classify(groups, Some(7), at), Met::Other(Some(7)), "groups {groups:#x}");
        }
    }

    /// Bits outside the six the classifier tests do not change the kind: Nonwalkable, 0x1000 and the high bits.
    #[test]
    fn classify_hit_0x00648b70_other_bits_do_not_change_the_kind() {
        let at = [0.0; 3];
        let extra = NONWALKABLE | 0x1000 | 0x8200_0000;
        assert_eq!(classify(0x4 | extra, Some(7), at), Met::Object(7));
        assert_eq!(classify(0x4 | extra, None, at), Met::Other(None));
        assert!(matches!(classify(0x20 | extra, None, at), Met::Ground { .. }));
        assert_eq!(classify(extra, Some(7), at), Met::Other(Some(7)));
        // Walkability is Raycast's (0x0064992B), not the kind's: the ground stays the ground either way.
        assert_eq!(classify(0x20, None, at), Met::Ground { walkable: true, at });
        assert_eq!(
            classify(0x20 | NONWALKABLE, None, at),
            Met::Ground { walkable: false, at }
        );
    }

    /// Fixture: a creature's body shape's groups (Creatures, 0x2).
    const BODY: u32 = 0x2;
    /// Fixture: a level shape's groups (static geometry, 0x20).
    const LEVEL: u32 = 0x20;
    /// The buffer both callers hand `World::Raycast` (PUSH 0x20 at 0x0070B673).
    const BUFFER: usize = 0x20;

    /// `World::Raycast` over `(name, owner, groups)` hits: the names kept, in order.
    fn kept_names(met: &[(u32, Option<u32>, u32)], most: usize, selection_volumes: bool) -> Vec<u32> {
        raycast(met.iter().copied(), most, selection_volumes, |&(_, owner, groups)| {
            (owner, groups)
        })
        .into_iter()
        .map(|(name, _, _)| name)
        .collect()
    }

    /// 0x006498B3-0x006498C1: without the selection-volume flag a later hit of an owner already written is passed over,
    /// even when either is in the selection group; the first met is the one kept.
    #[test]
    fn raycast_0x006497a0_keeps_the_first_hit_of_each_owner() {
        let met = [(1, Some(7), BODY), (2, Some(8), BODY), (3, Some(7), BODY)];
        assert_eq!(kept_names(&met, BUFFER, false), [1, 2]);
        let with_selection = [(1, Some(7), SELECTION), (2, Some(7), BODY), (3, Some(7), SELECTION)];
        assert_eq!(kept_names(&with_selection, BUFFER, false), [1]);
    }

    /// 0x006498C7-0x006498D4: with the flag set, two hits of one owner are both kept when either's groups hold
    /// 0x20000, the new hit's or the kept one's; two of neither are still one.
    #[test]
    fn raycast_0x006497a0_a_selection_hit_is_no_repeat_with_the_flag() {
        let selection_first = [(1, Some(7), SELECTION), (2, Some(7), BODY)];
        assert_eq!(kept_names(&selection_first, BUFFER, true), [1, 2]);
        let body_first = [(1, Some(7), BODY), (2, Some(7), SELECTION | BODY)];
        assert_eq!(kept_names(&body_first, BUFFER, true), [1, 2]);
        let two_bodies = [(1, Some(7), BODY), (2, Some(7), BODY), (3, Some(7), SELECTION)];
        assert_eq!(kept_names(&two_bodies, BUFFER, true), [1, 3]);
    }

    /// 0x006498B3: a hit with no owner (+0x28 is -1) is never a repeat: every level shape is written, with the flag or
    /// without.
    #[test]
    fn raycast_0x006497a0_hits_with_no_owner_are_all_kept() {
        let met = [(1, None, LEVEL), (2, None, LEVEL), (3, None, LEVEL | NONWALKABLE)];
        for flag in [false, true] {
            assert_eq!(kept_names(&met, BUFFER, flag), [1, 2, 3]);
        }
    }

    /// 0x006498A9-0x006498DE: only records written are compared, so a hit passed over makes no later one a repeat.
    #[test]
    fn raycast_0x006497a0_compares_with_the_records_written_only() {
        // Hit 2 is passed over as a repeat of 1; with the flag hit 3 (selection) and 4 (body) are each compared with 1
        // and 3 alone: 3 is kept, 4 a repeat of 1.
        let met = [
            (1, Some(7), BODY),
            (2, Some(7), BODY),
            (3, Some(7), SELECTION),
            (4, Some(7), BODY),
        ];
        assert_eq!(kept_names(&met, BUFFER, true), [1, 3]);
    }

    /// 0x00649942-0x0064994B, 0x0064996C: at most `most` records are written, the walk ending when the buffer is full;
    /// the hits passed over take no place.
    #[test]
    fn raycast_0x006497a0_writes_at_most_its_buffer() {
        let many: Vec<(u32, Option<u32>, u32)> = (0..40).map(|i| (i, Some(i), BODY)).collect();
        let kept = kept_names(&many, BUFFER, true);
        assert_eq!(kept.len(), BUFFER);
        assert_eq!(kept, (0..32).collect::<Vec<_>>());
        let repeats = [
            (1, Some(7), BODY),
            (2, Some(7), BODY),
            (3, Some(8), BODY),
            (4, Some(9), BODY),
        ];
        assert_eq!(kept_names(&repeats, 2, false), [1, 3]);
    }

    /// 0x00649945: records are written in the order the scene reports the hits, whatever their owners.
    #[test]
    fn raycast_0x006497a0_keeps_the_scenes_order() {
        let met = [
            (1, Some(9), BODY),
            (2, None, LEVEL),
            (3, Some(4), SELECTION),
            (4, Some(1), BODY),
        ];
        assert_eq!(kept_names(&met, BUFFER, true), [1, 2, 3, 4]);
    }

    /// The pick over Raycast's records (0x0070EAA0 over 0x00648B70): with the flag a creature's selection hit and its
    /// body behind it are both written, so a dead creature (no fallback by its selection actor) is still taken by its
    /// body; without the flag the body is dropped and the pick falls to the ground behind.
    #[test]
    fn raycast_0x006497a0_the_pick_meets_both_a_creatures_selection_actor_and_its_body() {
        let met = [
            (1.0, Some(DEAD), SELECTION),
            (2.0, Some(DEAD), BODY),
            (3.0, None, LEVEL),
        ];
        let picked = |flag: bool| {
            let kept = raycast(met, BUFFER, flag, |&(_, owner, groups)| (owner, groups));
            let hits: Vec<Hit> = kept
                .iter()
                .map(|&(d, owner, groups)| Hit::of(d, groups, owner, [0.0; 3]))
                .collect();
            seen(&hits)
        };
        assert_eq!(picked(true), Picked::Object(DEAD));
        assert_eq!(picked(false), floor(true));
    }

    /// 0x00649914-0x0064993C: a record written carries its hit's kind (ClassifyHit 0x00648B70), distance (+0x24), owner
    /// (+0x28), groups (+0x20) and the walkable byte, the groups' bit 24 inverted (0x0064992B-0x00649933): a
    /// Nonwalkable level shape's record is ground not walkable, a selection actor's is a selection hit on its owner.
    #[test]
    fn raycast_0x006497a0_a_record_carries_its_hits_kind_owner_and_walkable_byte() {
        let at = [1.0, 2.0, 3.0];
        let met = [
            (1.5, Some(7), SELECTION),
            (2.5, None, LEVEL | NONWALKABLE),
            (3.5, None, LEVEL),
            (4.5, Some(7), BODY),
        ];
        let records: Vec<Hit> = raycast(met, BUFFER, true, |&(_, owner, groups)| (owner, groups))
            .into_iter()
            .map(|(distance, owner, groups)| Hit::of(distance, groups, owner, at))
            .collect();
        let ground = |walkable| Met::Ground { walkable, at };
        let record = |distance, met, selection| Hit {
            distance,
            met,
            selection,
        };
        assert_eq!(
            records,
            [
                record(1.5, Met::Object(7), true),
                record(2.5, ground(false), false),
                record(3.5, ground(true), false),
                record(4.5, Met::Object(7), false),
            ]
        );
    }

    /// A world with two creatures and a placeable, none highlighted.
    fn highlight_world() -> (World, u32, u32, u32) {
        let mut w = World::default();
        let a = w.add(ObjectType::Creature, "a", "a", 0, crate::math::Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "b", 0, crate::math::Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", 0, crate::math::Vec3::ZERO);
        (w, a, b, p)
    }

    fn lit(w: &World, id: u32) -> bool {
        w.model_state(id).is_some_and(|o| o.highlighted)
    }

    /// A creature `c` with a body bag recorded (+0x790), the bag's body-bag flag (+0x600) as given.
    fn with_bag(w: &mut World, c: u32, flag: i32) -> u32 {
        let bag = w.add(ObjectType::Placeable, "bag", "bag", 0, crate::math::Vec3::ZERO);
        crate::world::objects::placeables::set_is_body_bag(w, bag, flag);
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .corpse
            .body_bag = Some(bag);
        bag
    }

    /// 0x0070D70D-0x0070D70F: the same object last highlighted and under the cursor: nothing is called and +0x6F0 stays.
    #[test]
    fn update_highlighted_object_0x0070d6e0_the_same_object_changes_nothing() {
        let (mut w, a, _, _) = highlight_world();
        update_highlighted_object(&mut w, Some(a));
        update_highlighted_object(&mut w, Some(a));
        assert!(lit(&w, a));
        assert_eq!(w.interface.highlighted_object, Some(a));
        // A byte cleared by another hand is not set again: slot 0x1AC is not called for the same object.
        w.model_state_mut(a).unwrap().highlighted = false;
        update_highlighted_object(&mut w, Some(a));
        assert!(!lit(&w, a));
        assert_eq!(w.interface.highlighted_object, Some(a));
    }

    /// 0x0070D711-0x0070D747: from one object to another, the old one's byte (+0x42D) is cleared, the new one's set, and
    /// +0x6F0 names the new.
    #[test]
    fn update_highlighted_object_0x0070d6e0_moves_the_highlight_to_the_cursor_object() {
        let (mut w, a, b, _) = highlight_world();
        update_highlighted_object(&mut w, Some(a));
        assert!(lit(&w, a));
        assert_eq!(w.interface.highlighted_object, Some(a));
        update_highlighted_object(&mut w, Some(b));
        assert!(!lit(&w, a));
        assert!(lit(&w, b));
        assert_eq!(w.interface.highlighted_object, Some(b));
    }

    /// 0x0070D723, 0x0070D72F: the cursor on nothing: the old object's byte is cleared and +0x6F0 is -1.
    #[test]
    fn update_highlighted_object_0x0070d6e0_nothing_under_the_cursor_clears_it() {
        let (mut w, a, _, _) = highlight_world();
        update_highlighted_object(&mut w, Some(a));
        update_highlighted_object(&mut w, None);
        assert!(!lit(&w, a));
        assert_eq!(w.interface.highlighted_object, None);
    }

    /// 0x0070D713: +0x6F0 naming an object gone (`GetObjectById` null) has nothing cleared; the new object is set and named.
    #[test]
    fn update_highlighted_object_0x0070d6e0_a_gone_object_is_passed_over() {
        let (mut w, a, b, _) = highlight_world();
        update_highlighted_object(&mut w, Some(a));
        w.destroy(a);
        update_highlighted_object(&mut w, Some(b));
        assert!(lit(&w, b));
        assert_eq!(w.interface.highlighted_object, Some(b));
    }

    /// 0x0070D70D: +0x6F0 naming an object gone and nothing under the cursor are both null: nothing is done, and +0x6F0
    /// keeps the gone object's id.
    #[test]
    fn update_highlighted_object_0x0070d6e0_a_gone_object_and_nothing_keeps_its_id() {
        let (mut w, a, _, _) = highlight_world();
        update_highlighted_object(&mut w, Some(a));
        w.destroy(a);
        update_highlighted_object(&mut w, None);
        assert_eq!(w.interface.highlighted_object, Some(a));
        // A cursor id that names no object is null too.
        update_highlighted_object(&mut w, Some(a));
        assert_eq!(w.interface.highlighted_object, Some(a));
    }

    /// `CCObject::SetHighlighted` (0x00694E10) for a placeable: its own byte alone, set and cleared.
    #[test]
    fn update_highlighted_object_0x0070d6e0_a_placeable_has_its_own_byte() {
        let (mut w, a, b, p) = highlight_world();
        update_highlighted_object(&mut w, Some(p));
        assert!(lit(&w, p));
        assert!(!lit(&w, a) && !lit(&w, b));
        assert_eq!(w.interface.highlighted_object, Some(p));
        update_highlighted_object(&mut w, Some(a));
        assert!(!lit(&w, p));
        assert!(lit(&w, a));
    }

    /// `CCCreature::SetHighlighted` (0x0069FFB0): the creature's recorded bag (+0x790) that is still a body bag (+0x600) is
    /// given the same value, set with the creature and cleared with it; +0x6F0 names the creature, not the bag.
    #[test]
    fn set_highlighted_0x0069ffb0_a_creatures_body_bag_follows_it() {
        let (mut w, a, b, _) = highlight_world();
        let bag = with_bag(&mut w, a, 1);
        update_highlighted_object(&mut w, Some(a));
        assert!(lit(&w, a) && lit(&w, bag));
        assert_eq!(w.interface.highlighted_object, Some(a));
        update_highlighted_object(&mut w, Some(b));
        assert!(!lit(&w, a) && !lit(&w, bag));
    }

    /// 0x0069FFD4-0x0069FFDB: a recorded bag no longer a body bag (+0x600 clear) is left as it is, set or clear; and
    /// 0x0069FFD2: a recorded bag gone is passed over.
    #[test]
    fn set_highlighted_0x0069ffb0_a_bag_no_longer_a_body_bag_is_left() {
        let (mut w, a, b, _) = highlight_world();
        let bag = with_bag(&mut w, a, 0);
        update_highlighted_object(&mut w, Some(a));
        assert!(lit(&w, a));
        assert!(!lit(&w, bag), "not set");
        // Lit while a body bag, then no longer one: the creature's clear leaves it lit.
        update_highlighted_object(&mut w, None);
        crate::world::objects::placeables::set_is_body_bag(&mut w, bag, 1);
        update_highlighted_object(&mut w, Some(a));
        assert!(lit(&w, bag));
        crate::world::objects::placeables::set_is_body_bag(&mut w, bag, 0);
        update_highlighted_object(&mut w, Some(b));
        assert!(!lit(&w, a));
        assert!(lit(&w, bag), "not cleared");
        // A bag gone: the creature alone.
        w.destroy(bag);
        update_highlighted_object(&mut w, Some(a));
        assert!(lit(&w, a));
    }
}
