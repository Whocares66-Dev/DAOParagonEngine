/// The groups of a creature's coarse selection actor (0x006A1730: "CoarseSelectionActor", groups 0x20000).
pub const SELECTION: u32 = 0x2_0000;
/// The group bit of a shape that is not walkable: `ReadPHYShape` gives a shape it from its file's Nonwalkable byte
/// (`AND EAX, 0x1000000` at 0x0058A136), and `World::Raycast` (0x006497A0) writes the record's byte +0x18 as the
/// groups' byte +0x23 (bits 24 to 31) inverted and masked to its low bit, `~bit 24` (0x0064992B-0x00649933).
pub const NONWALKABLE: u32 = 0x0100_0000;
/// The groups the classifier takes for an object: Items, Creatures, Placeables and the selection group (0x00648B70).
const OBJECT_GROUPS: u32 = 0x1 | 0x2 | 0x4 | SELECTION;
/// The groups the classifier takes for the ground: static geometry (0x20) and a trigger's group (0x8).
const GROUND_GROUPS: u32 = 0x20 | 0x8;
/// The record capacity of both cursor-ray callers.
const CURSOR_RAY_CAPACITY: usize = 0x20;

/// One thing the cursor's ray met, as World::Raycast's classifier (0x00648B70) kinds it from the shape's groups.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Met {
    /// Kind 1: static geometry (0x20) or a trigger's group (0x8); walkable unless the shape is Nonwalkable (the
    /// record's byte +0x18, `~bit 24`, 0x0064992B-0x00649933).
    Ground { walkable: bool, at: [f32; 3] },
    /// Kind 2: Items, Creatures, Placeables or the selection group (0x1, 0x2, 0x4, 0x20000) on a shape with an owner.
    Object(u32),
    /// Anything else the mask meets, an object's group with no owner among them: the classifier writes no kind, and the
    /// record keeps the one already in the buffer. INFERRED (#169): taken as kind 0, neither. With it the record's
    /// object id (+0x14), which `World::Raycast` writes whatever the kind (`result.objectId = hit.objectId`): the
    /// shape's owner, none for a shape with none.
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
    let met = met.into_iter();
    // Reserve once for the usual cursor buffer. Duplicates may keep a larger caller's result small.
    let capacity = met.size_hint().0.min(most.max(1)).min(CURSOR_RAY_CAPACITY);
    let mut kept = Vec::with_capacity(capacity);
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
