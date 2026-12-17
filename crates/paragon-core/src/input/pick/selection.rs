use super::raycast::{Hit, Met};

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

/// `GameModeExplore::PickUnderCursor` (0x0070EAA0, ID 16269; DAOLib dev/GUI.md "The cursor's pick") over the ray's
/// hits, nearest first:
///
/// - **Ground** (kind 1): in a room never seen (`CCArea::RoomAt`, the room's +0x100 at 0), unwalkable ground with flag
///   B is taken and the walk goes on, anything else ends the walk with no ground taken; elsewhere the ground is taken,
///   and the walk goes on only with B and the ground unwalkable. B (`flag_b`) is false with the close camera, when any
///   ground ends the walk.
/// - **Neither** (kind 0) ends the walk with that hit, which is no object and no ground: nothing.
/// - **An object** (kind 2) the caller's verdict passes over ([`Verdict::Skip`]; [`super::creature_verdict`] and the app's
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
/// (0x0070EBAD), which leave +0x6E8 as it was, are the caller's not to ask; an object's id naming no object
/// (0x0070EBE2, 0x0070ED62), which the exe answers as that record, does not arise, a shape leaving the scene with its
/// object; nor does a selection hit on what is no creature (0x0070EC2F), the selection group being a creature's actor's
/// alone (0x006A1730).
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
                if !hidden_room(at) || goes_on {
                    ground = Some((walkable, at));
                }
                if !goes_on {
                    break;
                }
            }
            Met::Other { owner, .. } => {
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
