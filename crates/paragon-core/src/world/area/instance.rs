//! Object fields from templates, area instances and saved overlays.

use crate::math::{TOLERANCE, Vec2};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// An instance's own fields in an `.are`, those the engine reads over its template's (`instance_state`).
#[derive(Clone, Copy, Debug, Default)]
pub struct InstanceValues {
    pub treasure_category: Option<i32>,
    pub is_selectable: Option<bool>,
    /// A creature's Trackable (+0xB94), the int as the file has it.
    pub trackable: Option<i32>,
    pub team: Option<i32>,
    pub rank: Option<i32>,
}

/// The byte fields `CCCreature::ReadFields` (0x006C06F0) reads of a creature's template (`.utc`) which the typed view
/// of the template does not carry: none where the template lacks the field, which then keeps the creature's own value
/// (each is read with the current value as the default, `CResGFF::ReadFieldBYTE` 0x00A36E90).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CreatureTemplateBytes {
    /// NoPermDeath (the string 0x00B1071C, read at 0x006C0A0E).
    pub no_perm_death: Option<u8>,
    /// IsSelectable (the string 0x00B10700, read at 0x006C0A63).
    pub is_selectable: Option<u8>,
}

/// A creature template's byte fields as script states (`CCCreature::ReadFields` 0x006C06F0), to be set with the
/// template's others: NoPermDeath widened as it is into +0xBD8 (`MOVZX EDX, AL` at 0x006C0A13, the store at
/// 0x006C0A26), the state `no_perm_death` the decay reads (`CanCorpseDecay` 0x006A3AD0); IsSelectable as whether it is
/// not 0 (`TEST AL, AL` and `SETNZ AL`, 0x006C0A68) through `CCObject::SetObjectInteractive` (0x0069BA70, the call at
/// 0x006C0A70), the state `interactive`. A field the template lacks gives no state.
///
/// The exe reads three more fields the same way, each with the creature's own value as its default: StealthMode, a byte
/// given to `SetStealthEnabled` (0x006A2400, the read at 0x006C0B08 and the call at 0x006C0B13); StealthRadius, a float
/// stored at +0x7F4 (0x006C0B2F, 0x006C0B36); and Trackable, an int stored at +0xB94 (0x006C0AB5, 0x006C0AC0). They
/// have no state here because no template of the install changes them (DAOLib dev/COMBAT.md, "Templates and monsters":
/// of 7,235 readable .utc files only `aluviandarkstar.utc` has StealthMode, and it is 0, the creature's own value; none
/// has StealthRadius or Trackable). An `.are` instance's Trackable is `instance_state`'s.
pub fn creature_template_state(f: &CreatureTemplateBytes) -> Vec<(&'static str, i32)> {
    let cap = usize::from(f.no_perm_death.is_some()) + usize::from(f.is_selectable.is_some());
    if cap == 0 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(cap);
    if let Some(v) = f.no_perm_death {
        out.push(("creature.profile.no_permanent_death", i32::from(v)));
    }
    if let Some(v) = f.is_selectable {
        out.push(("interaction.interactive", i32::from(v != 0)));
    }
    out
}

/// A template's conversation as its load keeps it: a creature's DialogResRef (`CCCreature::ReadFields` 0x006C06F0, read
/// at 0x006C0B69) and a placeable's Conversation (`CCObject::ReadFields` 0x0069AAD0), each copied in lower case
/// (`CResRef::CopyLowered` 0x00A2A090, the calls at 0x006C0B87 and 0x0069B21F) into the object's dialog (+0x3D8), which
/// HasConversation asks ([`Dialog::is_set`](crate::world::state::object::Dialog::is_set)). `dialog` is empty for a
/// template without the field or with an empty one, which on an object just made are the same: no dialog.
pub fn load_template_dialog(o: &mut crate::world::state::object::Object, dialog: &str) {
    if dialog.is_empty() {
        return;
    }
    o.dialog.conversation = dialog.to_ascii_lowercase();
}

/// What `CCObject::ReadFields` (0x0069AAD0) reads of an `.are` instance besides its template's fields: none where the
/// instance lacks the field, which then keeps the object's own value (each is read with the current value as the
/// default).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InstanceReactions {
    /// LastHostileActor (+0x3B4).
    pub last_hostile_actor: Option<u32>,
    /// GroupOverridden (+0x3B8).
    pub group_overridden: Option<i32>,
    /// GroupForceHsti (+0x3BC).
    pub group_force_hostile: Option<i32>,
    /// EventListeners (+0x298): each record's event type and the ids listening, in the file's order.
    pub listeners: Vec<(i32, Vec<u32>)>,
    /// EventScript, where written and not empty.
    pub event_script: Option<String>,
    /// IsDestroyable (+0x2BC).
    pub is_destroyable: Option<bool>,
    /// Plot.
    pub plot: Option<bool>,
    /// Immortal.
    pub immortal: Option<u8>,
    /// The EventScripts' EnabledEvents' EventIds, in the file's order.
    pub enabled_events: Vec<i32>,
    /// GroupId.
    pub group_id: Option<u32>,
    /// AILevel.
    pub ai_level: Option<i32>,
    /// Conversation.
    pub conversation: Option<String>,
    /// The VarTable's ints, floats, and strings and resources (with their Type), in the file's order.
    pub ints: Vec<(String, i64)>,
    pub floats: Vec<(String, f32)>,
    pub texts: Vec<(String, u8, String)>,
}

impl World {
    /// The instance block of `CCObject::ReadFields` (0x0069AAD0), in its order, each field read with the object's
    /// current value as the default (so one the instance lacks leaves the template's):
    /// - EventScript, only where written and not empty (`CResRef::GetLength` at 0x0069ADD4): the object's script
    ///   (+0x26C, 0x0069AE13);
    /// - IsDestroyable (+0x2BC, 0x0069AE67), Plot (+0x2C4, 0x0069AE8C) and Immortal (+0x2C0, read at 0x0069AE92);
    /// - the EventScripts' EnabledEvents: each EventId inserted in the object's switched-off set (+0x28C, CALL
    ///   0x00600F00 at 0x0069AF5F, the set `SetEventEnabled` 0x00698C00 puts a type in to switch it off), added to what
    ///   the template has;
    /// - the EventListeners appended to the object's list (0x0069B0B1 loops over the records, each pushed with its
    ///   ids);
    /// - LastHostileActor, GroupOverridden and GroupForceHsti (the reads from 0x0069B0CB on), each byte into its own
    ///   word (+0x3B8 and +0x3BC, [`crate::world::state::standing::Allegiance::reaction_set`] and `reaction_value`);
    /// - GroupId (+0x3C0, 0x0069B13C);
    /// - AILevel, only where written: the object's slot 0x150 (`CCObject::SetAILevel` 0x00699FC0, CALL at 0x0069B18B),
    ///   which stores the value as given in +0x2B0 and does not go through `AIMaster::SetAILevel`'s range check or
    ///   level lists, then the lock (+0x2B4 = 1 at 0x0069B18D) against later changes;
    /// - Conversation, lowered (`CResRef::CopyLowered`, CALL 0x00A2A090 at 0x0069B21F): the object's dialog;
    /// - the VarTable over the object's variables (`ScriptVariableTable::ReadFromGff3` 0x00704240, each with its changed
    ///   byte: [`super::set_vars`] with [`super::INSTANCE_VARS_CHANGED`]), whatever the object's class: a waypoint's
    ///   (`CCWayPoint::Load` 0x007C4520 calls this block with flags 2) as a creature's.
    ///
    /// TeamId and InteractRadius, read between them, are a creature's `instance_state`'s and a placeable's class's
    /// reader's. An object with no standing (a waypoint, a trigger, a store, an area) takes the rest all the same.
    ///
    /// An area takes its file's EventScripts block by this too (`CCArea::ReadFromSave` 0x006882C0 reads its
    /// EnabledEvents and EventListeners as this block does, nothing else of it).
    pub fn read_instance_reactions(&mut self, object: u32, r: &InstanceReactions) {
        let Some(entity) = self.entity_of(object) else {
            return;
        };
        let Some(mut s) = self
            .ecs_mut()
            .get_mut::<crate::world::state::script_variables::ScriptState>(entity)
        else {
            return;
        };
        if let Some(script) = r.event_script.as_ref().filter(|s| !s.is_empty()) {
            s.script.clear();
            s.script.push_str(script);
        }
        super::set_vars(
            &mut s.locals,
            &r.ints,
            &r.floats,
            &r.texts,
            super::INSTANCE_VARS_CHANGED,
        );
        s.disabled_events.extend(r.enabled_events.iter().copied());
        if let Some(mut o) = self
            .ecs_mut()
            .get_mut::<crate::world::state::standing::Standing>(entity)
        {
            if let Some(destroyable) = r.is_destroyable {
                o.removal.destroyable = destroyable;
            }
            if let Some(plot) = r.plot {
                o.protection.plot = plot;
            }
            if let Some(immortal) = r.immortal {
                o.protection.immortal = i32::from(immortal);
            }
            let side = &mut o.allegiance;
            if let Some(actor) = r.last_hostile_actor {
                side.last_hostile_actor = Some(actor);
            }
            if let Some(set) = r.group_overridden {
                side.reaction_set = set;
            }
            if let Some(value) = r.group_force_hostile {
                side.reaction_value = value;
            }
            if let Some(group) = r.group_id {
                side.group = group as i32;
            }
        }
        // Each EventListeners entry is appended as its own record (0x0069AAD0), but `FindEventListener` (0x00697350)
        // answers the first of a type, for the delivery and every later registration: a record of a type the object
        // already holds is never read.
        if let Some(s) = self.script_state_mut(object) {
            for (kind, ids) in &r.listeners {
                s.event_listeners.entry(*kind).or_insert_with(|| ids.clone());
            }
        }
        if let Some(level) = r.ai_level {
            crate::ai::ai_level::ccobject_set_ai_level(self, object, level); // CALL [EDX + 0x150] at 0x0069B18B
            if let Some(mut o) = self
                .ecs_mut()
                .get_mut::<crate::world::state::activity::Activity>(entity)
            {
                o.ai_level.lock = true;
            }
        }
        if let Some(dialog) = r.conversation.as_ref()
            && let Some(mut o) = self.ecs_mut().get_mut::<crate::world::state::object::Object>(entity)
        {
            // An empty one is no conversation: HasConversation answers the resref's being set (`Dialog::is_set`).
            if dialog.is_empty() {
                o.dialog.conversation.clear();
            } else {
                o.dialog.conversation = dialog.to_lowercase();
            }
        }
    }
}

/// A creature instance's own fields as script states, those it has alone, to be set over its template's (#275). The
/// engine loads the template, then runs the creature's field reader over the .are instance (`CCCreature::ReadFields`
/// 0x006C06F0), each field read with the current value as the default (0x00A37050), so a field the instance has
/// replaces the template's and one it lacks leaves it: TreasureCategory (+0xBD0, getter 315's), IsSelectable the
/// interactive flag (SetObjectInteractive, getter 677), TeamId (GetTeam's, 807, into both teams as
/// `CCObject::ReadFields` 0x0069AAD0 reads it), Rank (GetCreatureRank's, 183) and Trackable (+0xB94, as the int the
/// instance holds: 0x006C0AB5, the store at 0x006C0AC0), which the party's tracking and GetCreatureCanBeTracked (765)
/// read. InteractRadius is the host's (the object's own interaction radius). A placeable's instance is read by its
/// class's reader ([`crate::world::objects::placeable::saved::read_fields`]); any other kind has none of these.
pub fn instance_state(f: &InstanceValues, kind: ObjectType) -> Vec<(&'static str, i32)> {
    if kind != ObjectType::Creature {
        return Vec::new();
    }
    let cap = usize::from(f.treasure_category.is_some())
        + usize::from(f.is_selectable.is_some())
        + usize::from(f.trackable.is_some())
        + 2 * usize::from(f.team.is_some())
        + usize::from(f.rank.is_some());
    if cap == 0 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(cap);
    if let Some(v) = f.treasure_category {
        out.push(("creature.profile.treasure_category", v));
    }
    if let Some(v) = f.is_selectable {
        out.push(("interaction.interactive", i32::from(v)));
    }
    if let Some(v) = f.trackable {
        out.push(("creature.concealment.trackable", v));
    }
    if let Some(v) = f.team {
        out.push(("allegiance.team", v));
        out.push(("allegiance.original_team", v));
    }
    if let Some(v) = f.rank {
        out.push(("creature.profile.rank", v));
    }
    out
}

/// An object an area places has a template and a tag, each standing for the other where it has none: (template, tag).
pub fn names(template: &str, tag: &str) -> (String, String) {
    (
        if template.is_empty() { tag } else { template }.to_owned(),
        if tag.is_empty() { template } else { tag }.to_owned(),
    )
}

/// A template's name as the files have it: a creature made from a pool is saved under the resource's name it was
/// pooled by, `arl101cr_undead.utc` (the siege night's save; `CreatePool` takes a resource, 0x006598D0), and a script's
/// `CreateObject` strips the extension the same way (`create::create_object`). Left on, its model and template are
/// not found: a body of no model, whose commands nothing carries out (#411).
pub fn template_name(saved: &str) -> &str {
    let stem = saved.len().saturating_sub(4);
    match saved.get(stem..) {
        Some(ext) if ext.eq_ignore_ascii_case(".utc") || ext.eq_ignore_ascii_case(".utp") => &saved[..stem],
        _ => saved,
    }
}

/// Whether `b` lies within `tolerance` of `a`, the ends included, as `Math::IsWithinTolerance` (0x004EDDE0) compares on
/// the x87 stack: `b <= a + tolerance` and `b >= a - tolerance`, the sums wider than a float.
pub(crate) fn within_tolerance(a: f32, b: f32, tolerance: f32) -> bool {
    let (a, b, t) = (f64::from(a), f64::from(b), f64::from(tolerance));
    b <= a + t && b >= a - t
}

/// A restored placeable's rooms (RoomID1, RoomID2), which a save does not keep: those of the first placeable of the
/// .are's PlaceableList (struct type 9) whose X and Y the restored one's are within [`TOLERANCE`] of (Y against the
/// float at 0x00B0D94C, through `Math::IsWithinTolerance` 0x004EDDE0; X against the double at 0x00AE09B0, inline at
/// 0x0068359F: the same value), whatever its template; (-1, -1) where none is (`CCArea::ReadPlaceableList` 0x00683380,
/// its save branch, 0x0068354F-0x00683633). `file` is the .are's placeables' (X, Y) and rooms, in the list's order.
pub fn saved_placeable_rooms(at: Vec2, file: impl IntoIterator<Item = (Vec2, (i32, i32))>) -> (i32, i32) {
    file.into_iter()
        .find(|(p, _)| within_tolerance(p.x, at.x, TOLERANCE as f32) && within_tolerance(p.y, at.y, TOLERANCE as f32))
        .map_or((-1, -1), |(_, rooms)| rooms)
}
