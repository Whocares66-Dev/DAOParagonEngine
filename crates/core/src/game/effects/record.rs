//! What an effect is: its record, the list a holder keeps of them, and how one is made.
//!
//! An effect is a record put on an object, an item or an area to say "this is on you now". The record carries who it is
//! (its id, its type, who made it and for which ability), how long it lasts (its duration type, and for a temporary one
//! its duration and the time elapsed of it, both in milliseconds), what it shows (its animation and that animation's
//! priority, and the flags it lays on its holder), and two sets of arguments: the script's, which the scripts read and
//! write by index, and the engine's, which the engine's own rules keep on it. Every other mechanism of the area reads and
//! writes this record; none keeps anything of an effect elsewhere.
//!
//! How one is made, in order:
//! 1. its id is the next of the game's one counter, which a save keeps ([`effect_counter`], [`restore_effect_counter`]);
//! 2. a type above the engine's own reads its row of effects.gda: its animation, priority and flags
//!    ([`Functions::new_effect`]);
//! 3. a script's apply prepares it: its duration type made one the scripts may give, a temporary one's seconds made whole
//!    milliseconds, its creator and ability set ([`prepare`]).
//!
//! In the exe: `CGameEffect` (0x7C bytes, its constructor 0x00A652A0 with `ReadEffectRow` 0x00A650C0, `Prepare`
//! 0x0065C760, `SetCreatorFromObjectId` 0x0079F410), its two `CDataArrays` (the base class and +0x54), `EffectList`
//! (0x00A64880) and the counter `s_nextEffectId` (0x00C1CF10).

use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::world::World;

use super::visuals::Visual;

/// The type byte of an effect's handle (ENGINE_STRUCTURE_3, 0x10 up).
pub const EFFECT: u8 = 0x13;

/// script.ldf's `EFFECT_DURATION_TYPE_INSTANT`, `_TEMPORARY` and `_DEATH`.
pub const DURATION_INSTANT: i32 = 1;
pub const DURATION_TEMPORARY: i32 = 2;
pub const DURATION_DEATH: i32 = 6;
/// script.ldf's `EFFECT_DURATION_TYPE_PERMANENT` and `_EQUIPPED`: what `Prepare` makes a duration type the scripts may
/// not give, and the kind (with DEATH and INNATE) the removals leave be.
pub(crate) const DURATION_PERMANENT: i32 = 3;
pub(crate) const DURATION_EQUIPPED: i32 = 4;
/// An effect of what the object is: a creature's crust effect, creature_core's on spawn.
pub const DURATION_INNATE: i32 = 5;

/// The last of the engine's native effect types (1 to 11: VISUAL_EFFECT 4, AOE 5, CAMERA_SHAKE 6, DEATH 7, PARALYZE 8,
/// MOVEMENT_RATE 9, ALPHA 10, MOVEMENT_RATE_DEBUFF 11), which read no row of effects.gda and raise no APPLY_EFFECT event.
pub(crate) const LAST_NATIVE: i32 = 11;

/// effects.gda's number among the m2da tables.
pub(crate) const TABLE_EFFECTS: i32 = 136;

/// script.ldf's `EFFECT_FLAG_*`: what an effect disables in its holder (`GetEffectsFlags`; effects.gda's `Flags`).
pub const FLAG_DISABLE_COMBAT: i32 = 4;
pub const FLAG_DISABLE_TALENTS: i32 = 8;
pub const FLAG_DISABLE_SPELLS: i32 = 16;
pub const FLAG_DISABLE_SKILLS: i32 = 32;
pub const FLAG_DISABLE_ITEMS: i32 = 64;
pub const FLAG_DISABLE_INPUT: i32 = 128;

/// The `EFFECT_TYPE_*` the engine's own constructors make (effect_constants_h.nss; the exe's ScriptCommand::EFFECT*
/// give the same numbers).
pub const TYPE_VISUAL_EFFECT: i32 = 4;
pub(crate) const TYPE_AOE: i32 = 5;
pub(crate) const TYPE_DEATH: i32 = 7;
/// script.ldf's `EFFECT_TYPE_UPKEEP` (0x3F8, as the effects manager tests it).
pub(crate) const TYPE_UPKEEP: i32 = 1016;
pub(crate) const TYPE_MODIFY_PROPERTY: i32 = 1012;
pub(crate) const TYPE_DAMAGE: i32 = 1013;
pub(crate) const TYPE_IMPACT: i32 = 1024;
pub(crate) const TYPE_DECREASE_PROPERTY: i32 = 1058;

/// One set of an effect's arguments, each a list read and written by index: the exe's `CDataArrays` (`SetInteger`,
/// `GetFlag` 0x00A5A280, `SetFlag` 0x00A5B890 and their kin), which a save writes whole, list by list
/// (`CDataArrays::WriteToSave` 0x00A5AA60, the flags as the save's bools). An effect has two: the script's
/// ([`EffectData::script`], the class's base) and the engine's ([`EffectData::engine`], its +0x54).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Arguments {
    pub ints: Vec<i32>,
    pub floats: Vec<f32>,
    /// The flags, each the int a save's list holds (+0xC). The engine's: the sync flags at 0 to 2, the camera and death
    /// flag at 3, the spawned-dead mark at 4, the held flag at 5.
    pub flags: Vec<i32>,
    pub objects: Vec<u32>,
    pub strings: Vec<String>,
    /// An effect applied at a location has the location's position in the script's vector 0 and its orientation in 1
    /// (here `[facing, 0, 0]`, a location keeping a facing).
    pub vectors: Vec<Vec3>,
    pub quaternions: Vec<[f32; 4]>,
}

/// One holder's effects in the order added: the exe's `EffectList` (0x14 bytes, 0x00A64880; an object's at +0x158, an
/// area's behind its holder at +0xCC). An effect stays listed after it is refused or ended, invalid (+0x48), until its
/// holder's update drops it (`AgeEffect` 0x007A0B10), so a reader chooses what it walks: [`Self::valid`], as the exe's
/// walks with the matcher `InvalidWordIs` 0 (0x006953E0) and its collections with includeInvalid 0
/// (`CollectMatchingEffects` 0x00A64950) do, or [`Self::with_invalid`], every effect listed, for the few of the exe's
/// readers that ask no validity. The list itself is the effects code's alone.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EffectList {
    pub(crate) list: Vec<EffectData>,
}

impl EffectList {
    /// The holder's valid effects, in list order: what the scripts' queries, the flags and every rule that asks whether
    /// an effect is on the holder see.
    pub fn valid(&self) -> impl Iterator<Item = &EffectData> {
        self.list.iter().filter(|e| !e.invalid)
    }

    /// [`Self::valid`], to change them in place.
    pub fn valid_mut(&mut self) -> impl Iterator<Item = &mut EffectData> {
        self.list.iter_mut().filter(|e| !e.invalid)
    }

    /// The holder's valid effect of an id (`EffectMatcher::IdIs` 0x006517B0 with `InvalidWordIs` 0): an ended twin of the
    /// id still listed is passed over.
    pub fn valid_of(&self, id: i32) -> Option<&EffectData> {
        self.valid().find(|e| e.id == id)
    }

    /// [`Self::valid_of`], to change it in place.
    pub fn valid_of_mut(&mut self, id: i32) -> Option<&mut EffectData> {
        self.valid_mut().find(|e| e.id == id)
    }

    /// Every effect listed, the invalid ones too (refused, or ended and waiting for the holder's update): for a reader
    /// that asks no validity in the exe, and for looking at the list itself.
    pub fn with_invalid(&self) -> &[EffectData] {
        &self.list
    }

    /// The list itself, to be written: a load's fill (`EffectList::ReadFromSave` 0x00A64B10), a tool's.
    pub fn with_invalid_mut(&mut self) -> &mut Vec<EffectData> {
        &mut self.list
    }
}

impl From<Vec<EffectData>> for EffectList {
    fn from(list: Vec<EffectData>) -> Self {
        Self { list }
    }
}

impl FromIterator<EffectData> for EffectList {
    fn from_iter<I: IntoIterator<Item = EffectData>>(effects: I) -> Self {
        Self {
            list: effects.into_iter().collect(),
        }
    }
}

/// A test sets up and looks at the list itself.
#[cfg(test)]
impl std::ops::Deref for EffectList {
    type Target = Vec<EffectData>;
    fn deref(&self) -> &Vec<EffectData> {
        &self.list
    }
}

#[cfg(test)]
impl std::ops::DerefMut for EffectList {
    fn deref_mut(&mut self) -> &mut Vec<EffectData> {
        &mut self.list
    }
}

#[cfg(test)]
impl<'a> IntoIterator for &'a EffectList {
    type Item = &'a EffectData;
    type IntoIter = std::slice::Iter<'a, EffectData>;
    fn into_iter(self) -> Self::IntoIter {
        self.list.iter()
    }
}

#[cfg(test)]
impl PartialEq<Vec<EffectData>> for EffectList {
    fn eq(&self, other: &Vec<EffectData>) -> bool {
        &self.list == other
    }
}

/// One effect (`CGameEffect`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EffectData {
    /// Which effect this is (`GetEffectID`, `RemoveEffect`, +0x20): given when it is made, from one counter for the game
    /// ([`effect_counter`]), 0 for a type-0 effect; a copy keeps it, so every copy of one effect, applied or not, has the
    /// same id (effect_access.md).
    pub id: i32,
    /// Its `EFFECT_TYPE_*` (+0x24).
    pub kind: i32,
    /// Who made it (+0x40) and for which ability (+0x44).
    pub creator: u32,
    pub ability: i32,
    /// Its `EFFECT_DURATION_TYPE_*` (+0x28).
    pub duration_type: i32,
    /// How long a temporary effect lasts, in milliseconds (+0x2C): `Prepare` makes a script's seconds whole milliseconds
    /// (0x0065C78F), the apply adds a clip's length (0x007A1203) and the visual's fit sets it (0x0079FA70); written to a
    /// save and read back as it is.
    pub duration_ms: i32,
    /// The milliseconds of its duration that have elapsed (+0x30): 0 when it is made, added to by its holder's updates
    /// while it is temporary ([`super::age`]), written to a save and read back as it is, kept by a copy.
    pub elapsed_ms: i32,
    /// The flags it lays on its holder (+0x3C; effects.gda's `Flags`, or the paralysis's own).
    pub flags: i32,
    /// Its animation (+0x34).
    pub animation: i32,
    /// Its animation priority (+0x38): read from effects.gda's `Priority` column for a type of 12 and up
    /// (`CGameEffect::ReadEffectRow` 0x00A650C0, `JL` at 0x00A650E2 skipping the native types), set by the paralysis
    /// handler (998, 0x007A05D0) and the death handler (999, 0x007A1326), read back as a save has it (0x40EC into +0x38,
    /// 0x00A656F0); [`super::animation::animation_priority`] answers from it.
    pub priority: i32,
    /// The script's arguments (the class's base `CDataArrays`): what the scripts' `GetEffect*`/`SetEffect*` read and write.
    pub script: Arguments,
    /// The engine's arguments (`SetEffectEngine*`; the `CDataArrays` at +0x54).
    pub engine: Arguments,
    /// Its invalid word (+0x48): set by `SetIsCurrentEffectValid(FALSE)`, by a refusal and by its removal, as its
    /// REMOVE_EFFECT begins; every query passes over an invalid one.
    pub invalid: bool,
    /// The effect was invalid (+0x48 not 0) when `EffectList::AddEffect` (0x00A64900) listed it, so it did not become the
    /// list's top (`JNZ` at 0x00A6492B): [`super::animation::top_animation_effect`] passes over it until the top is found
    /// again ([`super::animation::remove_effect`], `EffectList::RemoveEffect` 0x00A64840 of the top).
    pub top_skipped: bool,
    /// The visual it shows now ([`Visual`]): made, or none.
    pub visual: Visual,
    /// Whether its holder's update has started it (+0x50): clear on a new effect and after a load (the byte is not
    /// saved), cleared again where its visual is made (0x007A00A0), set by the holder's first update of it unless its
    /// visual is made and has not begun ([`super::visuals::start`]). An effect not started counts no time and, instant, is
    /// not dropped.
    pub started: bool,
}

/// The effect counter a save keeps (`SavegameEffectStartingID` 16626, in the game's state: the id the next effect made
/// takes).
pub fn effect_counter(world: &World) -> i32 {
    following(world.effect_events.last_id)
}

/// The effect counter put back from a save (DAOLib dev/SAVES.md, load step 5: 1 when the save has none): the next effect
/// made takes `next`, so it does not number from 1 beside the restored effects under their saved ids.
pub fn restore_effect_counter(world: &mut World, next: i32) {
    world.effect_events.last_id = next.max(1).wrapping_sub(1);
}

/// The id after `last` (`s_nextEffectId`, 0x00C1CF10): the next number, which is never -1 or 0 (1 where it would be).
fn following(last: i32) -> i32 {
    match last.wrapping_add(1) {
        -1 | 0 => 1,
        n => n,
    }
}

impl Functions<'_> {
    /// A new effect of a type (`CGameEffect::CGameEffect` 0x00A652A0): its id the next of the game's (0 for type 0), and,
    /// for a type above the engine's own, its row of effects.gda read (`ReadEffectRow` 0x00A650C0, the CALL at
    /// 0x00A6533E; `JL` at 0x00A650E2 skips the native types, 0 to 11): `Priority` into +0x38 (0x00A650F5), `Animation`
    /// into +0x34 and `Flags` into +0x3C, a cell the row lacks left at 0. A native type keeps the constructor's 0s and its
    /// handler sets what it sets (the paralysis's 0xFF and 998, the death's animation and 999), so `GetEffectsFlags` and
    /// the engine's own refusals see the row's of a scripted effect only, the scripts' EffectStun as the native paralysis.
    pub(crate) fn new_effect(&mut self, kind: i32, creator: u32) -> EffectData {
        let id = if kind == 0 {
            0
        } else {
            let running = &mut self.world.effect_events;
            running.last_id = following(running.last_id);
            running.last_id
        };
        let row = |column: &str| {
            self.data
                .and_then(|d| d.m2da_int(TABLE_EFFECTS, column, kind, ""))
                .unwrap_or(0)
        };
        let (flags, animation, priority) = if kind <= LAST_NATIVE {
            (0, 0, 0)
        } else {
            (row("Flags"), row("Animation"), row("Priority"))
        };
        EffectData {
            id,
            kind,
            creator,
            flags,
            animation,
            priority,
            ..EffectData::default()
        }
    }
}

/// `CGameEffect::Prepare` (0x0065C760, effect_access.md), as each `Engine_Apply*` runs it: a duration type of 1 to 4 or 6
/// kept, any other made PERMANENT (3); the duration set for a TEMPORARY one alone, in whole milliseconds (seconds times
/// the double 1000.0 at 0x00AEBC00, `ftol` at 0x0065C79A: truncated toward zero, a negative one kept,
/// [`crate::ai::ai_slice::ms_of`]); the creator through `SetCreatorFromObjectId` (0x0079F410, called at 0x0065C7B4: an area
/// of effect's own creator in place of the area, [`creator_of`]); the ability as given. So a script cannot make an innate
/// effect by applying one.
pub(crate) fn prepare(world: &World, e: &mut EffectData, duration_type: i32, seconds: f32, creator: u32, ability: i32) {
    e.duration_type = if matches!(duration_type, 1..=4 | 6) {
        duration_type
    } else {
        DURATION_PERMANENT
    };
    if duration_type == DURATION_TEMPORARY {
        e.duration_ms = crate::ai::ai_slice::ms_of(seconds) as i32;
    }
    e.creator = creator_of(world, creator);
    e.ability = ability;
}

/// An effect's creator as Prepare (0x0065C760) and ApplyEffectVisualEffect (0x0079F410) store it: an area of effect
/// stands for its own creator (+0x4AC; effect_access.md), anything else as given.
pub(crate) fn creator_of(world: &World, creator: u32) -> u32 {
    world
        .get(creator)
        .and_then(|o| o.aoe.as_ref())
        .map_or(creator, |a| a.creator)
}

/// An argument list's index as the exe's `CDataArrays::Set*` takes it (effect_access.md): -1 empties the list and loses
/// the write; any other negative index asks for a resize past memory (effect_access.md:92, 0x00C2A8D4 the static dummy):
/// the exe's resize (0x005AE960 → 0x004A66D0) is asked for 2^31 entries or more, which it cannot make, and here nothing is
/// written.
pub(crate) fn put<T: Clone>(list: &mut Vec<T>, index: usize, zero: T, value: T) {
    if list.len() <= index {
        list.resize(index + 1, zero);
    }
    list[index] = value;
}

#[cfg(test)]
mod tests {
    use crate::scripting::commands::Functions;
    use crate::world::World;

    /// effects.gda (m2da 0x88) as `ReadEffectRow` (0x00A650C0) reads it: each row's Priority, Animation and Flags are its
    /// number plus 1, 2 and 3; row [`NO_ANIMATION_ROW`] has no Animation cell. Every number has a row, the natives' too.
    struct EffectRows;

    /// Fixture: the row of effects.gda with no Animation.
    const NO_ANIMATION_ROW: i32 = 1300;

    impl crate::world::game::Data for EffectRows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            if table != super::TABLE_EFFECTS {
                return None;
            }
            match column {
                "Priority" => Some(row + 1),
                "Animation" if row != NO_ANIMATION_ROW => Some(row + 2),
                "Flags" => Some(row + 3),
                _ => None,
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// A new effect of `kind` as the constructor makes it, over [`EffectRows`]: its priority, animation and flags.
    fn read_row(kind: i32) -> (i32, i32, i32) {
        let mut w = World::default();
        let mut f = Functions::new(&mut w);
        f.data = Some(&EffectRows);
        let e = f.new_effect(kind, 0);
        (e.priority, e.animation, e.flags)
    }

    /// What a new effect reads of its row of effects.gda (`ReadEffectRow` 0x00A650C0, `CMP EAX, 0xC; JL` at 0x00A650DF):
    /// (the case, the type, its priority, animation and flags).
    #[test]
    fn what_a_new_effect_reads_of_its_row() {
        let first = super::LAST_NATIVE + 1;
        for (case, kind, read) in [
            ("a negative type reads no row", -1, (0, 0, 0)),
            ("the engine's first type reads no row", 1, (0, 0, 0)),
            ("the engine's last type reads no row", super::LAST_NATIVE, (0, 0, 0)),
            (
                "the first scripted type reads its own",
                first,
                (first + 1, first + 2, first + 3),
            ),
            (
                "a cell the row lacks is left at 0, the others read",
                NO_ANIMATION_ROW,
                (NO_ANIMATION_ROW + 1, 0, NO_ANIMATION_ROW + 3),
            ),
        ] {
            assert_eq!(read_row(kind), read, "{case}");
        }
    }
}
