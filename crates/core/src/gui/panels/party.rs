//! The party picker's screen (#147): what it shows (`PartyPicker.*`) and when the mode controller takes its request. Moved from the
//! app's ui/party.rs (#392); the open and close rules are [`crate::game_modes::screens`].

use crate::camera::camera_rig::CameraRig;
use crate::gui::full_screen::Screen;
use crate::gui::tree::Tree;
use crate::math::{Quat, Vec3};
use crate::{gui::GameMode, world::World};

/// What the picker's screen shows: the chosen in order (the hero first), the locked, the follower under the pointer.
#[derive(Clone, Debug, Default)]
pub struct PickerView {
    pub chosen: Vec<u32>,
    pub locked: Vec<u32>,
    /// The follower under the pointer: its id, name and description.
    pub over: Option<(u32, String, String)>,
    /// Each follower's name, tag, portrait token and portrait tint, for the movie's paths.
    pub names: std::collections::HashMap<u32, (String, String, Option<String>, i32)>,
    /// The `partypicker` 2DA's tags in its ID order: the entries' order (paragon-core's `picker_offered`).
    pub order: Vec<String>,
    /// The stage's entries ([`build_entries`], the mode's +0x88): one for each creature the stage shows.
    pub entries: Vec<PickerStageEntry>,
    /// The movie's PanCameraLeft and PanCameraRight since the stage's camera last ran, in the order they came: each made on
    /// the game's one rig (the mode's +0x58 is the game-mode controller's) by the stage's camera (picker_stage.rs,
    /// [`StagePan::apply`]).
    pub pans: Vec<StagePan>,
}

/// A pan of the stage's camera the movie asked for: its handler's, made on the game's rig.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StagePan {
    /// `HandleMessage_PanCameraLeftMessage` (0x00765990, [`handle_message_pan_camera_left_message`]).
    Left,
    /// `HandleMessage_PanCameraRightMessage` (0x007659E0, [`handle_message_pan_camera_right_message`]).
    Right,
}

impl StagePan {
    /// The pan's handler on the rig.
    pub fn apply(self, rig: &mut CameraRig) -> bool {
        match self {
            Self::Left => handle_message_pan_camera_left_message(rig),
            Self::Right => handle_message_pan_camera_right_message(rig),
        }
    }
}

/// The seconds a pan of the stage's camera takes: the `FLD1` at 0x007659B0 handed to `CameraRig::SetPosition`.
pub const PICKER_PAN_SECONDS: f32 = 1.0;

/// The ease kind of a pan of the stage's camera: the `PUSH 0x3` at 0x007659B9, `SetPosition`'s curve 3
/// ([`crate::camera::camera_rig::eased`]: fast first, stopping at the end).
pub const PICKER_PAN_EASE: u32 = 3;

/// `GameModePartyPicker::HandleMessage_PanCameraLeftMessage` (0x00765990): the rig's final place (+0x70) less its
/// orientation's x axis (`Quaternion::GetXAxis` 0x004CBCE0 of +0x90, the camera's right, one metre for a unit quaternion) is
/// where the camera goes, over [`PICKER_PAN_SECONDS`] by ease [`PICKER_PAN_EASE`] (`CameraRig::SetPosition` 0x006C45F0). The
/// target is taken from the place now, so a pan under way is replaced by one from where it has come to. Always handled
/// (`MOV AL, 0x1` at 0x007659D5).
///
/// Left: the target's fourth lane. The exe's `SUBPS` (0x007659C7) takes the fourth float of `GetXAxis`'s buffer from it, a
/// stack slot that function never writes (it stores three floats); the place's own fourth lane is kept here. Nothing reads
/// it: `SetPosition`'s distance and the camera use x, y and z.
pub fn handle_message_pan_camera_left_message(rig: &mut CameraRig) -> bool {
    let right = rig.orientation.x_axis();
    let [x, y, z, w] = rig.place;
    rig.set_position(
        [x - right.x, y - right.y, z - right.z, w],
        PICKER_PAN_SECONDS,
        PICKER_PAN_EASE,
    );
    true
}

/// `GameModePartyPicker::HandleMessage_PanCameraRightMessage` (0x007659E0): the twin of
/// [`handle_message_pan_camera_left_message`], the x axis added (`ADDPS` at 0x00765A17) instead of taken away.
pub fn handle_message_pan_camera_right_message(rig: &mut CameraRig) -> bool {
    let right = rig.orientation.x_axis();
    let [x, y, z, w] = rig.place;
    rig.set_position(
        [x + right.x, y + right.y, z + right.z, w],
        PICKER_PAN_SECONDS,
        PICKER_PAN_EASE,
    );
    true
}

/// The stage camera's vertical field of view, in degrees: `s_fieldOfView` (0x00C0D710), given `SetFOV` at 0x007672F0.
pub const STAGE_FIELD_OF_VIEW: f32 = 30.0;
/// How far in front of the hero's clone the stage camera stands: `s_distanceNarrow` (0x00C0D704, loaded at 0x00767421).
pub const STAGE_DISTANCE_NARROW: f32 = 7.75;
/// The same from an aspect of [`STAGE_WIDE_ASPECT`] up: `s_distanceWide` (0x00C0D708, loaded at 0x00767450).
pub const STAGE_DISTANCE_WIDE: f32 = 7.0;
/// The aspect from which the wide distance is taken: the double 1.6 at 0x00B010F0 (the `FCOMP` at 0x00767443).
pub const STAGE_WIDE_ASPECT: f64 = 1.600000023841858;
/// The stage camera's step along the hero's right, (F.y, -F.x, 0): `s_sideOffset` (0x00C0D70C, loaded at 0x007674AD), so it
/// stands half a metre to the hero's left.
pub const STAGE_SIDE_OFFSET: f32 = -0.5;
/// The stage camera's height over the hero's clone: `s_heightOffset` (0x00C0D714, loaded at 0x0076749F).
pub const STAGE_HEIGHT_OFFSET: f32 = 2.5;
/// The height over the hero's clone the stage camera looks at: the float 0.75 at 0x00B0EB38 (loaded at 0x0076752B).
pub const STAGE_LOOK_HEIGHT: f32 = 0.75;

/// `GameModePartyPicker::SetStageCamera` (0x007672C0): the game's rig (the mode's +0x58, the game-mode controller's) set on
/// the stage at once. Its behaviours are cleared (`ClearBehaviours` 0x006C4410, so a pan asked for before the stage stood is
/// gone), its collision turned off with the pull-in cleared (`SetCollisionMode(0, true)` 0x006C2890 at 0x007672DD, so no
/// pull the explore view left draws the stage's camera toward the orbit's centre), its field of view is
/// [`STAGE_FIELD_OF_VIEW`] (`SetFOV` with no seconds), and it is placed from the hero's clone (`hero`: the place, +0x120, and
/// the orientation vector, +0x130, of the first entry whose hero byte +0x10 is set, 0x00767385). The distance is [`STAGE_DISTANCE_NARROW`], or
/// [`STAGE_DISTANCE_WIDE`] where the stage's view has an aspect (`aspect`, the virtual +0x1C at 0x00767441 of the object
/// `GetDword_0xC0` gives, none where there is none) of [`STAGE_WIDE_ASPECT`] or more. The eye is
/// `d F + P + side (F x Z) + (0, 0, height)` (0x00767515, `SetPosition` with no seconds), and the rig is turned at once
/// (`SetOrientation` 0x006C4EC0, rate 0) by the yaw and pitch of the unit vector from its place to `P + (0, 0, 0.75)`
/// (`Vector3::Normalized` 0x00451A30, `ToAngle` 0x004EE570, `Elevation` 0x004EE5A0, `Quaternion::FromYawPitchRoll` 0x004EE200,
/// roll 0).
///
/// Left: the rig's fourth lanes, left at 0; the stage with no hero entry (the origin, facing (1, 0, 0), 0x007672FE to 0x0076731A). The one caller (`Update` 0x0076C720) builds the
/// entries first (`BuildEntries` 0x0076C170), one for each creature of the party's pool, the leader's marked the hero's, so
/// the camera is never set without one.
pub fn set_stage_camera(rig: &mut CameraRig, hero: (Vec3, Vec3), aspect: Option<f32>) {
    rig.clear_behaviours();
    rig.set_collision_mode(crate::camera::CollisionMode::Off, true);
    rig.set_fov(STAGE_FIELD_OF_VIEW, 0.0, 0);
    let (place, facing) = hero;
    let distance = match aspect {
        Some(a) if f64::from(a) >= STAGE_WIDE_ASPECT => STAGE_DISTANCE_WIDE,
        _ => STAGE_DISTANCE_NARROW,
    };
    let right = Vec3::new(facing.y, -facing.x, 0.0);
    let eye = facing * distance + place + right * STAGE_SIDE_OFFSET + Vec3::new(0.0, 0.0, STAGE_HEIGHT_OFFSET);
    rig.set_position([eye.x, eye.y, eye.z, 0.0], 0.0, 0);
    let [x, y, z, _] = rig.place;
    let look = (place + Vec3::new(0.0, 0.0, STAGE_LOOK_HEIGHT) - Vec3::new(x, y, z)).normalized();
    rig.set_orientation(
        Quat::from_yaw_pitch_roll(look.to_angle(), look.elevation(), 0.0),
        0.0,
        false,
    );
}

/// The picker table's Tag column, by its hash: the 0x88578372 pushed at 0x007679BA for the row's string (slot +0x40).
pub const ENTRY_TAG_COLUMN: u32 = 0x8857_8372;
/// The picker table's AddAnimation column (0xA1A48550, pushed at 0x007679F4), read into the entry's +0x14.
pub const ENTRY_ADD_ANIMATION_COLUMN: u32 = 0xA1A4_8550;
/// The RemoveAnimation column (0xFCA8F41D, pushed at 0x00767A0F), read into the entry's +0x18.
pub const ENTRY_REMOVE_ANIMATION_COLUMN: u32 = 0xFCA8_F41D;
/// The AddSound column (0x50853E6B, pushed at 0x00767A2A), read into the entry's +0x1C.
pub const ENTRY_ADD_SOUND_COLUMN: u32 = 0x5085_3E6B;
/// The RemoveSound column (0xFD7493A7, pushed at 0x00767A45), read into the entry's +0x20.
pub const ENTRY_REMOVE_SOUND_COLUMN: u32 = 0xFD74_93A7;

/// What `GameModePartyPicker::ReadEntryRows` (0x00767830) writes into a stage entry: its AddAnimation (+0x14),
/// RemoveAnimation (+0x18), AddSound (+0x1C) and RemoveSound (+0x20).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EntryRow {
    pub add_animation: i32,
    pub remove_animation: i32,
    pub add_sound: i32,
    pub remove_sound: i32,
}

/// `GameModePartyPicker::ReadEntryRows` (0x00767830), for one entry: the row of the picker table (the module's, `GetPartyPicker`
/// 0x0062EE20, found by name) whose Tag ([`ENTRY_TAG_COLUMN`]) is the entry creature's tag (+0xB8; empty where the entry's id
/// is no creature, 0x00767990), compared as wide strings, so in its case (`std::operator==` 0x004C0DE0). The rows are walked
/// by index from 0 to the table's row count (slot +0x14; `tags`, each row's Tag string as slot +0x40 writes it, none where
/// it writes nothing) and the first equal one is taken; with none equal, row 0 (EBP left at 0, 0x00767987). The string the
/// rows are read into is one for the entry, made empty (0x0076795B): a row whose read writes nothing is compared as the
/// string the row before it left. The four columns are then read from that row by index (`int`, the table's slot +0x48 of
/// row index and column hash, none where it writes nothing). A read that writes nothing leaves the one stack slot all four
/// share ([ESP+0x14], 0x007679EF to 0x00767A4F) as the read before it left it, and the entry takes that.
///
/// The table is the one of the module's name (`table`, the world's `party_picker_table`), which `find` answers as its
/// `tags` and `int` (`GdaStore::FindTableByName` 0x004E0590 at 0x007678D5). The exe does this for every entry of the
/// picker's list (+0x8C, 0x34 each) in one call, and for none where no table has the name (0x007678DE): none here, and the
/// caller, which asks for each entry it poses, leaves the entry as it is.
///
/// Left: a first read that writes nothing. The slot is not set before it, so it holds the previous entry's last column or,
/// for the first entry, whatever the stack had; here it starts at 0. Every row of partypicker.gda has the four columns as
/// ints, and no shipped module names another table (dev/ledger_notes.csv, 0x00767830).
pub fn read_entry_rows<T, I>(
    table: &str,
    tag: Option<&str>,
    find: impl FnOnce(&str) -> Option<(T, I)>,
) -> Option<EntryRow>
where
    T: IntoIterator<Item = Option<String>>,
    I: Fn(usize, u32) -> Option<i32>,
{
    let (tags, int) = find(table)?;
    let tag = tag.unwrap_or("");
    let mut text = String::new();
    let row = tags
        .into_iter()
        .position(|read| {
            if let Some(read) = read {
                text = read;
            }
            text == tag
        })
        .unwrap_or(0);
    let mut last = 0;
    let mut read = |column| {
        if let Some(v) = int(row, column) {
            last = v;
        }
        last
    };
    Some(EntryRow {
        add_animation: read(ENTRY_ADD_ANIMATION_COLUMN),
        remove_animation: read(ENTRY_REMOVE_ANIMATION_COLUMN),
        add_sound: read(ENTRY_ADD_SOUND_COLUMN),
        remove_sound: read(ENTRY_REMOVE_SOUND_COLUMN),
    })
}

/// The picker table's ID column (0x66FBC936, pushed at 0x0076C38B), read into the entry's sort key (+0xC).
pub const STAGE_KEY_COLUMN: u32 = 0x66FB_C936;
/// The Stature column (0xF495CE71, pushed at 0x0076C39F), read into the entry's +0x28.
pub const STAGE_STATURE_COLUMN: u32 = 0xF495_CE71;
/// The BlendTree column (0x70F463FA, pushed at 0x0076C3B3), the string handed to `CCCreature::ApplyAnimationTree`.
pub const STAGE_BLEND_TREE_COLUMN: u32 = 0x70F4_63FA;
/// The VFX column (0x9512145E, pushed at 0x0076C3C7), read into the entry's effect row (+0x2C).
pub const STAGE_VFX_COLUMN: u32 = 0x9512_145E;
/// The stature an entry has where no row of the table reads one: the `MOV [ESP + 0x2C], 0x1` at 0x0076C2F6 (medium).
pub const STAGE_DEFAULT_STATURE: i32 = 1;

/// A stage entry as `GameModePartyPicker::BuildEntries` (0x0076C170) makes it (`PartyPickerEntry::PartyPickerEntry`
/// 0x00765390): the pool creature (+0x0), whether it is the party's leader (the hero byte +0x10), its sort key (+0xC), its
/// stature (+0x28), the blend tree its clone is given (`ApplyAnimationTree` at 0x0076C3FB) and its effect row (+0x2C, 0 for
/// none). Its state (+0x8, the follower state as built) is [`crate::game_modes::screens::picker_state`]'s, its slot (+0x24) its place in
/// the chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickerStageEntry {
    pub creature: u32,
    pub hero: bool,
    pub key: i32,
    pub stature: i32,
    pub blend_tree: String,
    pub vfx: i32,
}

/// One hit of the stage's ray as `World::Raycast` (0x006497A0) writes it into `PickEntryUnderCursor`'s buffer: the shape's
/// owner (the record's +0x14, none for -1) and the shape's groups (+0x24). The ray's mask is Creatures (`PUSH 0x2` at
/// 0x007676A6) with the selection group ORed in (`PUSH 0x1` at 0x007676A4), all of them object groups, so the classifier
/// (0x00648B70, [`crate::input::pick::classify`]) kinds a hit 2 exactly when its shape has an owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StageHit {
    pub owner: Option<u32>,
    pub groups: u32,
}

impl StageHit {
    /// A hit of kind 2 on a coarse selection actor (`CMP [ECX-0x14], 0x2` and `TEST [ECX], 0x20000` at 0x00767700).
    fn is_selection(&self) -> bool {
        self.owner.is_some() && self.groups & crate::input::pick::SELECTION != 0
    }
}

/// `GameModePartyPicker::PickEntryUnderCursor` (0x007675B0): the entry whose clone the pointer's ray through the stage's
/// camera meets, `hits` nearest the camera first (`_qsort` with `World::CompareHitsByCameraDistance` 0x0070B1A0), each
/// owner the entry's creature its clone stands for (the entry's +0x4, the clone, read by `Attribute::Get` at 0x007677CB).
///
/// The walk (0x00767700..0x00767724): the first hit that is not a selection actor's ends it and names the creature, its
/// owner (none for an ownerless shape); selection hits before it are passed over, the first of them kept. A creature's body
/// is so taken over any selection volume in front of it; with no body met (or an ownerless one), the first selection hit
/// is (0x0076772D..0x0076774F). Then the first entry with that creature (0x00767760..0x007677DC); none for no creature
/// or one no entry has.
pub fn pick_entry_under_cursor(hits: &[StageHit], entries: &[PickerStageEntry]) -> Option<usize> {
    let mut first_selection = None;
    let mut ended = None;
    for hit in hits {
        if !hit.is_selection() {
            ended = hit.owner;
            break;
        }
        first_selection = first_selection.or(hit.owner);
    }
    let creature = ended.or(first_selection)?;
    entries.iter().position(|e| e.creature == creature)
}

/// What `BuildEntries` (0x0076C170) leaves on the mode: its entries (+0x88, in the pool's order), the four slots (+0x124) in
/// order and the locked list (+0x190).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BuiltEntries {
    pub entries: Vec<PickerStageEntry>,
    pub chosen: Vec<u32>,
    pub locked: Vec<u32>,
}

/// `GameModePartyPicker::BuildEntries` (0x0076C170): nothing where no table has the module's picker table's name (`table`,
/// the world's `party_picker_table`, `CCModule::GetPartyPicker` 0x0062EE20, `GdaStore::FindTableByName` 0x004E0590, the `JZ`
/// at 0x0076C235). Else an entry for each creature of the party's pool in its order but a summoned one
/// ([`crate::game_modes::screens::picker_pool`], the `IsSummonedCreature` byte +0x610 at 0x0076C2A9), the leader's marked the hero's
/// (`GetPartyLeader` +0x1E8 compared at 0x0076C2DC). Its key starts at [`crate::game::party::picker_stage::STAGE_NO_ROW_KEY`], its stature at
/// [`STAGE_DEFAULT_STATURE`], its blend tree empty and its effect row 0; the table's rows are walked by index (`find`'s tags,
/// each row's Tag string as slot +0x40 writes it, none where it writes nothing) and the first whose Tag is the creature's
/// (+0xB8) as a wide string, so in its case (`std::operator==` 0x004C0DE0), gives the four (the ints by slot +0x48, the
/// blend tree by slot +0x40, `find`'s `int` and `text` of row index and column hash). Each row's Tag is read into a string
/// made empty for it (0x0076C326), so a row whose read writes nothing is compared as the empty string; a read that writes
/// nothing leaves its field as it was. The slots and the locks are then [`crate::game_modes::screens::picker_start`]'s (0x0076C479 to
/// 0x0076C5DE).
///
/// Left: the clone each entry is given (`CreateStageClone` 0x007662A0 at 0x0076C3E9, [`create_stage_clone`]) and its blend
/// tree (`ApplyAnimationTree` 0x006B5B30), which the host makes from the entry; and `RefreshCreatureAttributes` (0x0071E300
/// at 0x0076C2BC), whose mirror Paragon reads from the properties as it asks ([`crate::world::properties::refresh_creature_attribute`]).
pub fn build_entries<I, S>(
    world: &World,
    table: &str,
    find: impl FnOnce(&str) -> Option<(Vec<Option<String>>, I, S)>,
) -> Option<BuiltEntries>
where
    I: Fn(usize, u32) -> Option<i32>,
    S: Fn(usize, u32) -> Option<String>,
{
    let (tags, int, text) = find(table)?;
    let leader = crate::game::party::membership::leader(world.party_state());
    let entries = crate::game_modes::screens::picker_pool(world)
        .into_iter()
        .map(|creature| {
            let tag = world.get(creature).map_or("", |c| c.tag.as_str());
            let mut entry = PickerStageEntry {
                creature,
                hero: creature == leader,
                key: crate::game::party::picker_stage::STAGE_NO_ROW_KEY,
                stature: STAGE_DEFAULT_STATURE,
                blend_tree: String::new(),
                vfx: 0,
            };
            if let Some(row) = tags.iter().position(|t| t.as_deref().unwrap_or("") == tag) {
                if let Some(key) = int(row, STAGE_KEY_COLUMN) {
                    entry.key = key;
                }
                if let Some(stature) = int(row, STAGE_STATURE_COLUMN) {
                    entry.stature = stature;
                }
                if let Some(tree) = text(row, STAGE_BLEND_TREE_COLUMN) {
                    entry.blend_tree = tree;
                }
                if let Some(vfx) = int(row, STAGE_VFX_COLUMN) {
                    entry.vfx = vfx;
                }
            }
            entry
        })
        .collect();
    let (chosen, locked) = crate::game_modes::screens::picker_start(world);
    Some(BuiltEntries {
        entries,
        chosen,
        locked,
    })
}

/// A mark of the stage area (a waypoint of `SharedCharacterStage`'s object list): its tag (+0xB8), its place (+0x120) and its
/// orientation vector (+0x130).
#[derive(Clone, Debug, PartialEq)]
pub struct StageMark {
    pub tag: String,
    pub place: Vec3,
    pub facing: Vec3,
}

/// The stage's marks as `GameModePartyPicker::GatherStageMarks` (0x0076CC90) files them: by the start of the tag, in any case
/// (`EqualsNoCase(text, n)` 0x004C0B60 on the first n characters), `char_tall` to +0x108, else `char_med` to +0xF8, else
/// `char_short` to +0xE8, else any other `char_` to the named list +0x118.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StageMarks {
    pub short: Vec<StageMark>,
    pub med: Vec<StageMark>,
    pub tall: Vec<StageMark>,
    pub named: Vec<StageMark>,
}

/// The tag starts that file a stage mark (the wide strings at 0x00B1D464, 0x00B1D450, 0x00B1D438 and 0x00B1D42C).
const MARK_TALL: &str = "char_tall";
const MARK_MED: &str = "char_med";
const MARK_SHORT: &str = "char_short";
const MARK_NAMED: &str = "char_";

fn starts_no_case(tag: &str, start: &str) -> bool {
    tag.get(..start.len()).is_some_and(|s| s.eq_ignore_ascii_case(start))
}

impl StageMarks {
    /// The filing of `GatherStageMarks` (0x0076CC90): each mark in the stage's order, to the first list its tag's start
    /// names; a mark of none is left out. Then the three stature lists, short, medium and tall, are each put in the order
    /// of their marks' tags (`std::_Sort` 0x0076AD50 by its `Pred`, the tags' own `<`, at 0x0076CE91, 0x0076CED3 and
    /// 0x0076CF15), so the figures take the marks by tag whatever order the stage's file lists them in; the named list
    /// keeps the stage's order. Two marks of one tag keep the stage's order (the sort of a list this short is an
    /// insertion sort). The shipped stage (char_stage.are) has named marks only.
    pub fn gather(marks: impl IntoIterator<Item = StageMark>) -> Self {
        let mut lists = Self::default();
        for mark in marks {
            let list = if starts_no_case(&mark.tag, MARK_TALL) {
                &mut lists.tall
            } else if starts_no_case(&mark.tag, MARK_MED) {
                &mut lists.med
            } else if starts_no_case(&mark.tag, MARK_SHORT) {
                &mut lists.short
            } else if starts_no_case(&mark.tag, MARK_NAMED) {
                &mut lists.named
            } else {
                continue;
            };
            list.push(mark);
        }
        for list in [&mut lists.short, &mut lists.med, &mut lists.tall] {
            // The tags are wide strings in the exe: their order is their UTF-16 units'.
            list.sort_by(|a, b| a.tag.encode_utf16().cmp(b.tag.encode_utf16()));
        }
        lists
    }
}

/// The appearance slot `CreateStageClone` empties in the clone's copy of the source's appearance: the `PUSH 0x5` at
/// 0x007663AE (`CAppearance::SetSlotBaseItem` 0x00747D10 with 0xFFFF, no base item) and at 0x007663BE (`SetSlotVariation`
/// 0x00747D50 with 0xFF, no variation). Slot 5 is the head's ([`crate::animation::character::slot_of_inventory_slot`]): the
/// clone wears no helmet.
pub const STAGE_CLONE_BARE_SLOT: u8 = 5;

/// The look-at slot the stage's look target is put in on each clone: the `PUSH 0x2` at 0x0076646B, handed to
/// `CCCreature::SetLookAtTarget` (0x0069EAA0) at 0x00766478. Slot 2 is the player-select slot, tried within the globals'
/// player-select distance ([`crate::animation::look_at::Globals::slot_limits`]).
pub const STAGE_CLONE_LOOK_SLOT: usize = 2;

/// The levels of detail a stage clone's model never loads: the `PUSH 0xE` at 0x00766358 handed to
/// `CCObject::SetUnavailableLevels` (0x00695220), bits 1 to 3, so the clone is drawn at its level 0 whatever its distance.
pub const STAGE_CLONE_UNAVAILABLE_LEVELS: u32 = 0xE;

/// What `GameModePartyPicker::CreateStageClone` (0x007662A0) makes of a pool creature: the stage's own figure of it.
#[derive(Clone, Debug, PartialEq)]
pub struct StageClone<T> {
    /// What the clone wears: the source's items but the one drawn in [`STAGE_CLONE_BARE_SLOT`].
    pub wears: Vec<T>,
    /// The visual effects rows the clone is given of the source's (`GUI::CopyEquipmentToPaperCreature` 0x007B8950).
    pub effects: Vec<i64>,
}

/// A stage clone's look-at candidates ([`crate::animation::look_at::pick`]'s four slots) as `CreateStageClone` leaves
/// them: the mode's look target (the object at the mode's +0xE0, which `GameModePartyPicker::Update` 0x0076C720 keeps at
/// its camera rig's place, the `SetPosition` at 0x0076CC08) in slot [`STAGE_CLONE_LOOK_SLOT`] (`SetLookAtTarget` at
/// 0x00766478), the others empty: nothing gives a clone an attack target or a conversation's partner.
pub fn stage_clone_look_slots(look_target: Option<Vec3>) -> [Option<Vec3>; 4] {
    let mut slots = [None; 4];
    slots[STAGE_CLONE_LOOK_SLOT] = look_target;
    slots
}

/// `GameModePartyPicker::CreateStageClone` (0x007662A0): the figure the picker's stage shows for a pool creature, a creature
/// of its own made from the source's appearance (`CAppearance::CopyFrom` 0x0074A610 at 0x0076638E, loaded by
/// `CCCreature::LoadAppearance` 0x006C1E00 with the source's player byte +0x7D4 set for the load, so the hero's clone has
/// the hero's own head), not the source's model.
///
/// - `worn` is what the source wears, each item's inventory slot given by `inventory_slot`. The item drawn in appearance
///   slot [`STAGE_CLONE_BARE_SLOT`] is taken off the copy (0x007663A9 to 0x007663C4), so the clone is bare-headed with the
///   hair its helmet hides; every other item stays, the weapons too.
/// - `held` is the source's visual effects' rows where the source has a model, none where it has not (the tests at
///   0x007664B7 and 0x007664BB skip `CopyEquipmentToPaperCreature` 0x007B8950 unless both the source and the clone have
///   one; the clone's is made by the load above). The clone is given those `shown` marks for the paperdoll
///   ([`crate::game::effects::paperdoll::paperdoll_effect_rows`]; `appearance` is the clone's appearance type, the source's, 0x0076633E).
///
/// The clone's look-at is enabled (`LookAt::Enable` 0x006CAB00 at 0x0076645C) and aimed at the mode's look target
/// ([`stage_clone_look_slots`]); the entry's update runs it (`PartyPickerEntry::Update` 0x00765880, `UpdateLookAt`).
/// The clone's name and sound set are the source's (0x00766420, 0x00766488): the host asks the source for both. Its model
/// loads level 0 alone ([`STAGE_CLONE_UNAVAILABLE_LEVELS`]) and its fade is reset to opaque (`CCObject::ResetFade`
/// 0x006951D0), as a figure just drawn is.
///
/// Left: the coarse selection actor (`CreateCoarseSelectionActor` 0x006A1730 at 0x0076644E): the host casts the stage's
/// pick ([`pick_entry_under_cursor`]) at a selection capsule of its own over each clone. And the arm at 0x007664F9 for a source or a
/// clone with no model, which copies the source's name into a string it then destroys. The clone's virtual calls
/// (`CCCreature`'s vtable 0x00B10484): `SetModelLodLevel` 0x0069F180 with band 0 (slot +0x144 at 0x0076636D), the level
/// the host draws it at; `SetHealth` 0x006AB5B0 with 1 (+0x12C at 0x0076643A) and `SetCurrentHealth` 0x006A7DD0 with 1, 1
/// (+0x124 at 0x0076644A), a health of 1 for a creature with stats, where the host's clone is no object of the world and
/// its look-at runs as a live owner's; and `CCObject::AddToScene` 0x00696F00 with the stage's scene (the mode's +0x84,
/// slot +0x104 at 0x0076649E), where the host draws it.
pub fn create_stage_clone<T>(
    worn: Vec<T>,
    inventory_slot: impl Fn(&T) -> i32,
    held: Option<&[i64]>,
    shown: impl Fn(i64) -> bool,
    appearance: i32,
) -> StageClone<T> {
    use crate::animation::character::slot_of_inventory_slot;
    StageClone {
        wears: worn
            .into_iter()
            .filter(|item| slot_of_inventory_slot(inventory_slot(item)) != STAGE_CLONE_BARE_SLOT)
            .collect(),
        effects: held.map_or_else(Vec::new, |held| {
            crate::game::effects::paperdoll::paperdoll_effect_rows(held, shown, appearance)
        }),
    }
}

/// A stage entry as `SortAndPlaceEntries` (0x0076AE90) reads it: its creature (+0x0), its sort key (the `partypicker` row's
/// ID, [`crate::game::party::picker_stage::STAGE_NO_ROW_KEY`] for none), the creature's tag (+0xB8; empty where the id is no creature) and its stature
/// (+0x28: 0 short, 2 tall, anything else medium).
#[derive(Clone, Debug, PartialEq)]
pub struct StageEntry {
    pub creature: u32,
    pub key: i32,
    pub tag: String,
    pub stature: i64,
}

/// The stature of an entry that takes the short marks (`SUB EAX, 0x0` at 0x0076B145) and of one that takes the tall (`SUB EAX,
/// 0x2` at 0x0076B14E); any other takes the medium.
const STATURE_SHORT: i64 = 0;
const STATURE_TALL: i64 = 2;

/// `GameModePartyPicker::SortAndPlaceEntries` (0x0076AE90): the entries sorted by key ([`crate::game::party::picker_stage::order_stage_entries`], the sort
/// at 0x0076AEF2), then each in that order given its place and orientation vector (`CCObject::SetPosition` 0x00695540 and
/// `SetOrientation` 0x00694CE0), answered in the entries' new order. A mark of the named list whose tag less its first five
/// characters (`Right(len - 5)` 0x004C31A0, the `char_`) is the creature's tag in any case (0x0076B05C) is the entry's, and
/// stays free for another; else the next unused mark of its stature's list (each list its own count, 0x0076B293,
/// 0x0076B1F5, 0x0076B157); else the origin and the zero vector (0x0076AF26 to 0x0076AF46).
pub fn sort_and_place_entries(entries: &mut [StageEntry], marks: &StageMarks) -> Vec<(Vec3, Vec3)> {
    // `order_stage_entries` keeps entries of one key in their order, as the exe's sort does for a pool's few.
    // Sorted by place in the list, keyed: the order the entries' places take.
    let mut keyed: Vec<(u32, i32)> = entries.iter().enumerate().map(|(i, e)| (i as u32, e.key)).collect();
    crate::game::party::picker_stage::order_stage_entries(&mut keyed);
    let sorted: Vec<StageEntry> = keyed.iter().map(|&(i, _)| entries[i as usize].clone()).collect();
    entries.clone_from_slice(&sorted);
    let (mut short, mut med, mut tall) = (0, 0, 0);
    entries
        .iter()
        .map(|entry| {
            let named = marks.named.iter().find(|m| {
                let right: String = m.tag.chars().skip(5).collect();
                right.eq_ignore_ascii_case(&entry.tag)
            });
            let mark = named.or_else(|| {
                let (list, next) = match entry.stature {
                    STATURE_SHORT => (&marks.short, &mut short),
                    STATURE_TALL => (&marks.tall, &mut tall),
                    _ => (&marks.med, &mut med),
                };
                let mark = list.get(*next)?;
                *next += 1;
                Some(mark)
            });
            mark.map_or((Vec3::ZERO, Vec3::ZERO), |m| (m.place, m.facing))
        })
        .collect()
}

impl PickerView {
    /// A path below `PartyPicker`.
    pub fn get(&self, rest: &[&str]) -> Option<String> {
        match rest {
            ["SelectedPartyMember", n, tail @ ..] => {
                let id = *self.chosen.get(n.parse::<usize>().ok()?)?;
                let (name, tag, portrait, tint) = self.names.get(&id)?;
                match tail {
                    [] | ["ID"] => Some(id.to_string()),
                    ["Name"] => Some(name.clone()),
                    ["Tag"] => Some(tag.clone()),
                    ["Portrait"] => portrait.clone(),
                    ["PortraitProperties", "PortraitTint"] => Some(tint.to_string()),
                    _ => None,
                }
            }
            ["SelectedPartyMember"] => Some(self.chosen.iter().map(u32::to_string).collect::<Vec<_>>().join(",")),
            ["LockedPartyMembers", n] => self.locked.get(n.parse::<usize>().ok()?).map(u32::to_string),
            ["LockedPartyMembers"] => Some(self.locked.len().to_string()),
            ["MouseOverName"] => Some(self.over.as_ref().map_or_else(String::new, |o| o.1.clone())),
            ["MouseOverDescription"] => Some(self.over.as_ref().map_or_else(String::new, |o| o.2.clone())),
            _ => None,
        }
    }
}

/// The picker's messages, each its handler's (ClearPartyPickerMessage's 0x00767230 among them). True where it was one; what
/// the host's log is told goes to `log`.
pub fn message(message: &str, t: &mut Tree, world: &mut World, log: &mut Vec<String>) -> bool {
    let (name, args) = message.split_once(' ').unwrap_or((message, ""));
    let name = name.strip_prefix("GameModeController.").unwrap_or(name);
    // The HUD's Change Party button (navbar's PartyPickerButton, enabled while `Party.PartyPickerGUIStatus` is 2) sends
    // `GameModeController.ShowPartyPicker` (the string is in the install's navbar.gfx): the engine's ShowPartyPickerMessage (messages.csv;
    // the explore mode's and GameModeGUI's handler 0x007183A0), the same message ShowPartyPickerGUI sends (0x006635E0), so the
    // same request. The handler tests no status.
    if matches!(name, "ShowPartyPicker" | "ShowPartyPickerMessage") {
        world.set_game_mode(GameMode::PartyPicker, false); // CALL 0x007183B1
        return true;
    }
    let status = world.interface().party_picker;
    let Some(picker) = t.picker.as_mut() else {
        return false;
    };
    match name {
        "UnselectPartyMember" | "UnselectPartyMemberMessage" => {
            if let Ok(slot) = args.trim().parse::<usize>()
                && !crate::game_modes::screens::handle_message_unselect_party_member_message(
                    world,
                    &mut picker.chosen,
                    &picker.locked,
                    status,
                    slot,
                )
            {
                // Nothing deselected: the Click (0x00767100).
                t.gui_sounds.push(crate::game_modes::screens::PICKER_CLICK);
            }
        }
        "ClearPartyPicker" | "ClearPartyPickerMessage" => {
            // A Click for each slot that deselected nothing (0x00767284).
            let clicks = crate::game_modes::screens::picker_clear(world, &mut picker.chosen, &picker.locked, status);
            t.gui_sounds
                .extend(std::iter::repeat_n(crate::game_modes::screens::PICKER_CLICK, clicks));
        }
        // Always handled (`MOV AL, 0x1` at 0x007659D5 and 0x00765A25), made on the game's rig by the stage's camera.
        "PanCameraLeft" | "PanCameraLeftMessage" => {
            picker.pans.push(StagePan::Left);
            return true;
        }
        "PanCameraRight" | "PanCameraRightMessage" => {
            picker.pans.push(StagePan::Right);
            return true;
        }
        "SelectPartyMemberUnderCursorMessage" => {
            // The message comes as text with no pointer (the remote's or a script's), over no interface; the entry under
            // the cursor is the one the update last picked (+0x9C).
            if let Some(o) = picker.over.as_ref().map(|o| o.0)
                && crate::game_modes::screens::handle_message_select_party_member_under_cursor_message(
                    world,
                    &mut picker.chosen,
                    &t.picker_phase,
                    status,
                    false,
                    Some(o),
                )
            {
                log.push(format!("party picker: {o} toggled, chosen {:?}", picker.chosen));
            }
        }
        "SubmitPartyChanges" | "SubmitPartyChangesMessage" => {
            // Ignored while the mode opens (+0xA0, 0x0076708C) or leaves (+0xA1; 0x00767060).
            if t.picker_phase.opening || t.picker_phase.closing {
                return true;
            }
            // The states and events (DROPPED, ADDED, CLOSED, queued in the engine's order), then the exit.
            let picker = t.picker.as_ref().unwrap();
            let offered = crate::game_modes::screens::picker_offered(world, &picker.order);
            crate::game_modes::screens::picker_submit(world, &offered, &picker.chosen);
            handle_message_exit_party_picker_message(t);
        }
        // Escape raises no event at all (DAOLib PARTY.md:403).
        "ExitPartyPickerMessage" => handle_message_exit_party_picker_message(t),
        _ => return false,
    }
    true
}

/// `HandleMessage_ExitPartyPickerMessage` (0x00765960): the cover scene 0x22 shown ([`gui_fade_to_black_loading_on_show`]), the
/// closing flag set (+0xA1, 0x00765981) and its wait begun (+0xD4 = 0, 0x0076597B); the rest of the phase as it was. The mode
/// finishes in the host's closing step. No test of the state: a second exit begins the wait again, the cover already up and its
/// byte as it was.
pub fn handle_message_exit_party_picker_message(t: &mut Tree) {
    gui_fade_to_black_loading_on_show(t);
    t.picker_phase.waited = 0.0;
    t.picker_phase.closing = true;
}

/// The cover scene 0x22 shown (`ShowScene` 0x0060AEB0) and its `GUIFadeToBlackLoading::OnShow` 0x007281C0: its fade-complete
/// byte (+0xC0) cleared as it comes up (0x007281C0), then the scene's own show (`GUIScene::OnShow` 0x00A55820). `ShowScene`
/// shows a scene only where it is not up already (+0xBC, 0x0060AFA3): a cover already up is left, its byte as it was.
/// The picker's enter (CALL at 0x0076D156) and exit (0x00765975) call the GUI system's slot 0x34, `ShowScene`, not
/// `ShowAndPushScene` (0x00610CE0): the cover is on no full-screen stack, so it asks for no GUI mode (#508).
pub fn gui_fade_to_black_loading_on_show(t: &mut Tree) {
    if t.up(Screen::FadeToBlackLoading) {
        return;
    }
    t.full_screens.show(Screen::FadeToBlackLoading);
    t.fade_complete = false;
}

/// The cover's message: `GUIFadeToBlackLoading.FadeComplete` (the movie's fscommand, load_fade.gfx's string; the message
/// `FadeCompleteMessage`, handler 0x007281B0) sets the scene's byte at +0xC0. The movie is the sender: the string is in the install's
/// load_fade.gfx.
pub fn fade_message(message: &str, t: &mut Tree) -> bool {
    let name = message.split_once(' ').map_or(message, |(n, _)| n);
    let name = name.strip_prefix("GUIFadeToBlackLoading.").unwrap_or(name);
    if matches!(name, "FadeComplete" | "FadeCompleteMessage") {
        t.fade_complete = true;
        return true;
    }
    false
}

/// The pause the scene's show finds, which it lifts (`GUIPartyPicker::OnShow` 0x0072B5B0); its `Close` (0x0072B550) puts it back.
pub fn kept_pause_lifted(world: &mut World) -> bool {
    let kept = world.paused();
    world.set_paused(false); // 0x0072B5E6
    kept
}

/// The stage made current while the picker is up and the area played made current again at its close: the frame-effect side
/// of `CCArea::ActivateSavingPrevious` 0x00707040 (the controlled creature's area kept at +0x6E8, then `SetSceneActive`
/// 0x0067C3B0 with true, whose `SetCurrentFrameEffects` 0x0067B1B0 puts the stage's list and curve in force) and of
/// `RestorePreviousActive` 0x00707020 (`SetSceneActive` on the kept area, so its list and curve again). `current` is what the
/// frame has in force (the app's: the area's frame effects and its colour grade), `previous` the area kept, some while the
/// stage is current. The stage is made current once per opening: the area kept is the one played, never the stage itself.
/// `stage` is none until the stage's set is made (its layout read): nothing is made current before.
///
/// The rest of 0x00707040: the stage's byte +0x45C (the store at 0x0070707C, and `SetSceneActive`'s own at 0x0067C3DB) is
/// [`crate::world::area_list::ModuleLists::stage_area`], which the host sets while the stage is switched to.
///
/// Left, both of the stage's rooms, which the host does not keep (its stage is a set drawn beside the area played, with no
/// room darkness and no room of its own in the area's rules):
/// - `SetFocusObject` (0x0067F5C0, the CALL at 0x0070708B) of the room at the origin (`RoomAt` 0x0067B3A0 of (0, 0, 0)): the
///   scene's focus room (`ISceneInstance::SetFocusObject` 0x00537F70) and `SelectFrameBufferEffects` (0x0067E350), which
///   takes that room's own list (`CRoom` +0x260) where it has entries and eases to it over 2 s, and otherwise the stage's
///   list (+0x5F4): the one `SetSceneActive` put in force the call before, so nothing is eased (the compare at 0x0067E381)
///   and the list in force is the one given here. No area's rooms' own lists are read yet (0x0067F5C0 has no port).
/// - The loop over the stage's rooms (+0x658, 0x00707090 to 0x007070D9): each `CRoom::SetSeen` (0x005D2210, slot +0x58)
///   in view and not at once, so each room's darkness fades from the level it had (1 from the constructor, 0x005D36DF) to
///   none over [`crate::world::rooms::FADE_SECONDS`]. The set is drawn at no darkness, where that fade ends; the fade is not run.
pub fn make_stage_current<T: Clone>(up: bool, stage: Option<&T>, previous: &mut Option<T>, current: &mut T) {
    match (up, previous.take(), stage) {
        (true, None, Some(stage)) => *previous = Some(std::mem::replace(current, stage.clone())),
        (false, Some(kept), _) => *current = kept,
        (_, kept, _) => *previous = kept,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixture: stage entries for the creatures given, in that order.
    fn stage_entries(creatures: &[u32]) -> Vec<PickerStageEntry> {
        creatures
            .iter()
            .map(|&creature| PickerStageEntry {
                creature,
                hero: false,
                key: 0,
                stature: 0,
                blend_tree: String::new(),
                vfx: 0,
            })
            .collect()
    }

    /// Fixture: a hit on a creature's coarse selection actor.
    fn selection(owner: u32) -> StageHit {
        StageHit {
            owner: Some(owner),
            groups: crate::input::pick::SELECTION,
        }
    }

    /// Fixture: a hit on a creature's body (the Creatures group, 0x2).
    fn body(owner: u32) -> StageHit {
        StageHit {
            owner: Some(owner),
            groups: 0x2,
        }
    }

    /// Fixture: a hit on a Creatures shape with no owner (id -1).
    const OWNERLESS: StageHit = StageHit {
        owner: None,
        groups: 0x2,
    };

    /// 0x007676C7: a ray that meets nothing picks nothing.
    #[test]
    fn pick_entry_under_cursor_0x007675b0_no_hits_pick_nothing() {
        assert_eq!(pick_entry_under_cursor(&[], &stage_entries(&[7, 8])), None);
    }

    /// 0x00767700..0x00767726: the nearest hit that is not a selection actor's names the creature, over another's
    /// selection actor in front of it.
    #[test]
    fn pick_entry_under_cursor_0x007675b0_a_body_beats_a_selection_volume_in_front() {
        let entries = stage_entries(&[7, 8]);
        assert_eq!(pick_entry_under_cursor(&[selection(7), body(8)], &entries), Some(1));
        // The walk ends at the first body: one behind it does not count.
        assert_eq!(pick_entry_under_cursor(&[body(8), body(7)], &entries), Some(1));
    }

    /// 0x00767713..0x00767718, 0x0076773A: with only selection hits, the nearest one's creature.
    #[test]
    fn pick_entry_under_cursor_0x007675b0_the_first_selection_hit_is_kept() {
        let entries = stage_entries(&[7, 8]);
        assert_eq!(
            pick_entry_under_cursor(&[selection(8), selection(7)], &entries),
            Some(1)
        );
        assert_eq!(
            pick_entry_under_cursor(&[selection(7), selection(8)], &entries),
            Some(0)
        );
    }

    /// 0x00767726, 0x00767734..0x00767747: an ownerless hit ends the walk, and the first selection hit before it is taken.
    #[test]
    fn pick_entry_under_cursor_0x007675b0_an_ownerless_hit_falls_back_to_the_selection_before_it() {
        let entries = stage_entries(&[7, 8]);
        assert_eq!(
            pick_entry_under_cursor(&[selection(8), selection(7), OWNERLESS, body(7)], &entries),
            Some(1)
        );
    }

    /// 0x0076774B..0x0076774F: an ownerless hit with no selection hit before it picks nothing, whatever is behind it.
    #[test]
    fn pick_entry_under_cursor_0x007675b0_an_ownerless_hit_first_picks_nothing() {
        let entries = stage_entries(&[7, 8]);
        assert_eq!(
            pick_entry_under_cursor(&[OWNERLESS, selection(7), body(8)], &entries),
            None
        );
    }

    /// 0x00767760..0x007677DC: the first entry, in the entries' order, with the creature named.
    #[test]
    fn pick_entry_under_cursor_0x007675b0_the_first_matching_entry_is_picked() {
        let entries = stage_entries(&[5, 7, 7]);
        assert_eq!(pick_entry_under_cursor(&[body(7)], &entries), Some(1));
    }

    /// 0x00767789: a creature no entry has picks nothing.
    #[test]
    fn pick_entry_under_cursor_0x007675b0_a_creature_with_no_entry_picks_nothing() {
        assert_eq!(
            pick_entry_under_cursor(&[body(9), selection(7)], &stage_entries(&[7, 8])),
            None
        );
    }

    /// 0x00767766: with no entries, a creature met picks nothing.
    #[test]
    fn pick_entry_under_cursor_0x007675b0_no_entries_pick_nothing() {
        assert_eq!(pick_entry_under_cursor(&[body(7)], &[]), None);
    }

    /// Fixture: the inventory slots of a creature in full kit, in the order it wears them: main hand, off hand, chest,
    /// head, boots, gloves, cloak.
    const KIT: [i32; 7] = [0, 1, 4, 5, 6, 7, 8];
    /// Fixture: the inventory's head slot, which the appearance draws in [`STAGE_CLONE_BARE_SLOT`].
    const HEAD: i32 = 5;
    /// Fixture: a visual effects row the table marks for the paperdoll, and one it does not.
    const SHOWN_ROW: i64 = 1087;
    const UNSHOWN_ROW: i64 = 3006;
    /// Fixture: an appearance that is not the fire crust's.
    const PLAIN_APPEARANCE: i32 = 1;

    fn clone_of(worn: &[i32], held: Option<&[i64]>, appearance: i32) -> StageClone<i32> {
        create_stage_clone(worn.to_vec(), |slot| *slot, held, |row| row == SHOWN_ROW, appearance)
    }

    /// `CreateStageClone` (0x007662A0) empties appearance slot 5 of the clone's copy of the appearance (0x007663B4,
    /// 0x007663C4): the item of the inventory's head slot is not on the clone.
    #[test]
    fn create_stage_clone_takes_the_helmet_off() {
        assert_eq!(
            crate::animation::character::slot_of_inventory_slot(HEAD),
            STAGE_CLONE_BARE_SLOT
        );
        let clone = clone_of(&KIT, None, PLAIN_APPEARANCE);
        assert!(!clone.wears.contains(&HEAD));
        assert!(clone_of(&[HEAD], None, PLAIN_APPEARANCE).wears.is_empty());
    }

    /// Only slot 5 is written between the copy (0x0076638E) and the load (0x007663EC): the weapons, the chest, the
    /// boots, the gloves and the cloak stay, in the source's order, and a bare-headed source's clone wears all it wears.
    #[test]
    fn create_stage_clone_keeps_every_other_item_in_order() {
        assert_eq!(clone_of(&KIT, None, PLAIN_APPEARANCE).wears, vec![0, 1, 4, 6, 7, 8]);
        assert_eq!(clone_of(&[8, 0, 4], None, PLAIN_APPEARANCE).wears, vec![8, 0, 4]);
    }

    /// A source with a model has `CopyEquipmentToPaperCreature` (0x007B8950) run on the clone (0x007664E0): the clone is
    /// given the source's effects the table marks for the paperdoll, in the source's order.
    #[test]
    fn create_stage_clone_gives_the_sources_paperdoll_effects() {
        let held = [UNSHOWN_ROW, SHOWN_ROW, UNSHOWN_ROW, SHOWN_ROW];
        let clone = clone_of(&KIT, Some(&held), PLAIN_APPEARANCE);
        assert_eq!(clone.effects, vec![SHOWN_ROW, SHOWN_ROW]);
        assert!(clone_of(&KIT, Some(&[]), PLAIN_APPEARANCE).effects.is_empty());
    }

    /// A source with no model skips the copy (the tests at 0x007664B7 and 0x007664BB): no effects, whatever it holds
    /// would have given, and the clone is dressed all the same.
    #[test]
    fn create_stage_clone_gives_no_effects_of_a_source_with_no_model() {
        let clone = clone_of(&KIT, None, crate::game::effects::paperdoll::FIRE_CRUST_APPEARANCE);
        assert!(clone.effects.is_empty());
        assert_eq!(clone.wears, vec![0, 1, 4, 6, 7, 8]);
    }

    /// The copy reads the clone's appearance type, the source's (0x0076633E): the fire crust's appearance keeps the
    /// source's row 10 unmarked, another appearance does not; what the clone wears has no say.
    #[test]
    fn create_stage_clone_chooses_the_effects_by_the_appearance() {
        let held = [crate::game::effects::paperdoll::FIRE_CRUST_ROW, SHOWN_ROW];
        assert_eq!(
            clone_of(
                &KIT,
                Some(&held),
                crate::game::effects::paperdoll::FIRE_CRUST_APPEARANCE
            )
            .effects,
            vec![crate::game::effects::paperdoll::FIRE_CRUST_ROW, SHOWN_ROW]
        );
        assert_eq!(clone_of(&KIT, Some(&held), PLAIN_APPEARANCE).effects, vec![SHOWN_ROW]);
        assert_eq!(clone_of(&[], Some(&held), PLAIN_APPEARANCE).effects, vec![SHOWN_ROW]);
    }

    /// `GameModePartyPicker::Update` 0x0076C720 writes the movie's two mouse-over texts from the entry under the cursor: the
    /// creature's name (0x0076C9C4) and the description (0x0076CAC3), string 0x4F7B7's text, the level and the class.
    #[test]
    fn update_0x0076c720_an_entry_under_the_cursor_gives_its_name_and_description() {
        let description = crate::gui::mode_effects::PartyPickerPhase::mouse_over_description("Level", 9, "Rogue");
        let view = PickerView {
            over: Some((40, "Leliana".to_owned(), description)),
            ..PickerView::default()
        };
        assert_eq!(view.get(&["MouseOverName"]).as_deref(), Some("Leliana"));
        assert_eq!(view.get(&["MouseOverDescription"]).as_deref(), Some("Level 9 Rogue"));
    }

    /// The cursor off every entry: both texts are the empty string (0x00ADEF14 assigned at 0x0076C94B and 0x0076C96D), not
    /// absent.
    #[test]
    fn update_0x0076c720_no_entry_under_the_cursor_empties_both_texts() {
        let mut view = PickerView {
            over: Some((40, "Leliana".to_owned(), "Level 9 Rogue".to_owned())),
            ..PickerView::default()
        };
        view.over = None;
        assert_eq!(view.get(&["MouseOverName"]).as_deref(), Some(""));
        assert_eq!(view.get(&["MouseOverDescription"]).as_deref(), Some(""));
    }

    /// The mode's look target goes in look-at slot 2 (`PUSH 0x2` at 0x0076646B, `SetLookAtTarget` at 0x00766478) and no
    /// other slot is given anything; with no target every slot is empty.
    #[test]
    fn stage_clone_look_slots_puts_the_target_in_slot_two_alone() {
        let camera = Vec3::new(1.0, 8.0, 2.5);
        assert_eq!(STAGE_CLONE_LOOK_SLOT, 2);
        assert_eq!(stage_clone_look_slots(Some(camera)), [None, None, Some(camera), None]);
        assert_eq!(stage_clone_look_slots(None), [None; 4]);
    }

    /// The clone's look-at update (`LookAt::Update` 0x006CAD80, from `PartyPickerEntry::Update` 0x00765880) tries the
    /// slots `CreateStageClone` left: the camera in slot 2 is aimed at while it is in front of the clone and within the
    /// player-select distance, and not from behind or from further.
    #[test]
    fn a_stage_clones_look_slots_aim_it_at_a_camera_in_front_and_near() {
        use crate::animation::look_at::{Globals, pick};
        let limits = Globals::shipped().slot_limits();
        let eye = Vec3::new(0.0, 0.0, 1.6);
        let forward = Vec3::new(0.0, 1.0, 0.0);
        let camera = Vec3::new(-0.5, 7.75, 2.5);
        assert_eq!(
            pick(eye, forward, stage_clone_look_slots(Some(camera)), limits),
            Some(camera)
        );
        let behind = Vec3::new(-0.5, -7.75, 2.5);
        assert_eq!(pick(eye, forward, stage_clone_look_slots(Some(behind)), limits), None);
        let far = Vec3::new(0.0, 30.0, 1.6);
        assert_eq!(pick(eye, forward, stage_clone_look_slots(Some(far)), limits), None);
        assert_eq!(pick(eye, forward, stage_clone_look_slots(None), limits), None);
    }

    /// `GameModePartyPicker::Leave` (0x0076BEC0) calls `CCArea::RestorePreviousActive` (0x00707020, CALL at 0x0076C064): the
    /// area kept when the stage was made current is current again and no longer kept; a second close changes nothing.
    #[test]
    fn game_mode_party_picker_leave_0x0076bec0_makes_the_area_played_current_again() {
        let (mut previous, mut current) = (None, "camp");
        make_stage_current(true, Some(&"stage"), &mut previous, &mut current);
        assert_eq!((previous, current), (Some("camp"), "stage"));
        make_stage_current(false, Some(&"stage"), &mut previous, &mut current);
        assert_eq!((previous, current), (None, "camp"));
        make_stage_current(false, Some(&"stage"), &mut previous, &mut current);
        assert_eq!((previous, current), (None, "camp"));
    }

    /// `GUIPartyPicker::OnShow` 0x0072B5B0 keeps the pause and lifts it; `Close` 0x0072B550 puts it back.
    #[test]
    fn the_pickers_scene_lifts_the_pause_and_gives_it_back() {
        let mut world = World::default();
        world.set_paused(true);
        let kept = kept_pause_lifted(&mut world);
        assert!(kept);
        assert!(!world.paused());
        world.set_paused(kept);
        assert!(world.paused());
    }

    /// `HandleMessage_ExitPartyPickerMessage` (0x00765960): the cover scene shown and its byte cleared, the closing begun;
    /// a second exit begins the wait again, but the cover is already up, so `ShowScene` 0x0060AEB0 skips its OnShow
    /// (0x0060AFA3) and a byte already set stays set: no second cover, the close not held back.
    #[test]
    fn exit_party_picker_0x00765960_shows_the_cover_and_begins_the_close() {
        let mut t = Tree {
            fade_complete: true,
            ..Default::default()
        };
        handle_message_exit_party_picker_message(&mut t);
        assert!(t.up(Screen::FadeToBlackLoading));
        assert!(!t.fade_complete);
        assert!(t.picker_phase.closing && !t.picker_phase.opening);
        t.fade_complete = true;
        handle_message_exit_party_picker_message(&mut t);
        assert!(t.fade_complete, "the cover is up: its OnShow is not run again");
        assert!(t.picker_phase.closing);
        assert!(t.up(Screen::FadeToBlackLoading));
        assert!(
            !t.full_screens.ids().contains(&Screen::FadeToBlackLoading),
            "shown by `ShowScene`, on no stack"
        );
    }

    /// 0x0076597B: the exit sets the cover wait (+0xD4) back to 0, so time already waited, as on a second exit, is dropped: the
    /// close waits a full `PICKER_COVER_WAIT` from the exit.
    #[test]
    fn the_exit_begins_the_cover_wait_again() {
        use crate::gui::mode_effects::{PICKER_COVER_WAIT, PickerStep};
        let mut t = Tree::default();
        handle_message_exit_party_picker_message(&mut t);
        assert_eq!(t.picker_phase.update(PICKER_COVER_WAIT * 0.75, false), PickerStep::Wait);
        handle_message_exit_party_picker_message(&mut t);
        assert_eq!(t.picker_phase.waited, 0.0);
        assert_eq!(t.picker_phase.update(PICKER_COVER_WAIT * 0.5, false), PickerStep::Wait);
        assert_eq!(t.picker_phase.update(PICKER_COVER_WAIT * 0.5, false), PickerStep::Close);
    }

    /// 0x00765977-0x00765981: the exit writes only the wait (+0xD4) and the closing flag (+0xA1); the opening (+0xA0) and
    /// finished (+0x98) flags stay as they were.
    #[test]
    fn the_exit_leaves_the_opening_and_finished_flags() {
        for (opening, finished) in [(true, false), (false, true), (true, true)] {
            let mut t = Tree::default();
            t.picker_phase.opening = opening;
            t.picker_phase.finished = finished;
            handle_message_exit_party_picker_message(&mut t);
            assert!(t.picker_phase.closing);
            assert_eq!(t.picker_phase.opening, opening);
            assert_eq!(t.picker_phase.finished, finished);
        }
    }

    /// Exit / Escape (0x00765960) raises no event: no PARTYPICKER_CLOSED, no member added or dropped (DAOLib PARTY.md:403).
    #[test]
    fn the_exit_raises_no_event() {
        let mut world = World::default();
        let mut t = Tree {
            picker: Some(PickerView::default()),
            ..Default::default()
        };
        let mut log = Vec::new();
        assert!(message(
            "GameModeController.ExitPartyPickerMessage",
            &mut t,
            &mut world,
            &mut log
        ));
        assert!(t.picker_phase.closing);
        assert!(world.take_due_for_test().is_empty());
    }

    /// 0x007281C0: the cover shown while it is not up clears its byte (+0xC0), set by an earlier FadeComplete.
    #[test]
    fn on_show_0x007281c0_clears_the_byte_as_the_cover_comes_up() {
        let mut t = Tree {
            fade_complete: true,
            ..Default::default()
        };
        gui_fade_to_black_loading_on_show(&mut t);
        assert!(t.up(Screen::FadeToBlackLoading));
        assert!(!t.fade_complete);
    }

    /// 0x0060AFA3: `ShowScene` skips a scene already up (+0xBC), so the cover's OnShow is not run: its byte stays as it was,
    /// set or not, and the cover is up once.
    #[test]
    fn a_cover_already_up_keeps_its_byte() {
        for byte in [true, false] {
            let mut t = Tree::default();
            gui_fade_to_black_loading_on_show(&mut t);
            t.fade_complete = byte;
            gui_fade_to_black_loading_on_show(&mut t);
            assert_eq!(t.fade_complete, byte);
            assert!(t.up(Screen::FadeToBlackLoading));
            assert!(
                !t.full_screens.ids().contains(&Screen::FadeToBlackLoading),
                "shown by `ShowScene`, on no stack"
            );
        }
    }

    /// `GameModePartyPicker::Enter` 0x0076CF40 shows the cover again after an earlier one was hidden (the opening's end,
    /// 0x0076C720): it is not up, so its OnShow runs and the byte the last FadeComplete set is cleared before the wait.
    #[test]
    fn a_cover_shown_again_after_it_was_hidden_clears_its_byte() {
        let mut t = Tree::default();
        gui_fade_to_black_loading_on_show(&mut t);
        assert!(fade_message("GUIFadeToBlackLoading.FadeComplete", &mut t));
        t.full_screens.close(Screen::FadeToBlackLoading);
        gui_fade_to_black_loading_on_show(&mut t);
        assert!(t.up(Screen::FadeToBlackLoading));
        assert!(!t.fade_complete);
    }

    /// While the party picker opens and closes, its cover (scene 0x22, shown by `GameModePartyPicker::Enter`
    /// 0x0076CF40 and the exit 0x00765960 through `ShowScene`, slot 0x34, and closed by the update 0x0076C720 and the
    /// leave 0x0076BEC0 through `CloseScene`) shall stand on no full-screen stack, so the screens ask for no GUI mode:
    /// once the picker has finished (+0x98, `IsFinished` 0x0076AAB0), the controller's update (`TakeRequest`
    /// 0x00640C60) shall take the base request, explore, and no GUI mode (#508).
    #[test]
    fn the_pickers_cover_asks_no_gui_mode_and_the_finished_picker_returns_to_explore() {
        use crate::game_modes::game_mode_controller::NoHost;
        use crate::gui::full_screen::GuiModeFollow;
        let mut world = World::default();
        world.set_game_mode(GameMode::Explore, true);
        world.update_game_mode(&mut NoHost);
        world.set_game_mode(GameMode::PartyPicker, false);
        world.update_game_mode(&mut NoHost);
        assert_eq!(world.game_mode_controller().mode(), GameMode::PartyPicker);
        let mut t = Tree {
            front_end: crate::gui::tree::IN_GAME,
            ..Default::default()
        };
        let mut follow = GuiModeFollow::default();
        // The enter: the cover up, the opening's wait.
        gui_fade_to_black_loading_on_show(&mut t);
        t.picker_phase = crate::gui::mode_effects::PartyPickerPhase::entered();
        t.follow_gui_mode(&mut world, &mut follow);
        assert!(t.up(Screen::FadeToBlackLoading));
        assert!(!t.any_screen(), "the cover is on no stack");
        // The opening's end: the cover closed, the picker's scene up.
        t.full_screens.close(Screen::FadeToBlackLoading);
        t.full_screens.show_only(Screen::PartyPicker);
        t.follow_gui_mode(&mut world, &mut follow);
        // The exit, then the close: the cover up over the picker, then both closed and the mode finished.
        handle_message_exit_party_picker_message(&mut t);
        t.follow_gui_mode(&mut world, &mut follow);
        t.full_screens.close(Screen::FadeToBlackLoading);
        t.full_screens.hide_and_unstack(Screen::PartyPicker);
        t.follow_gui_mode(&mut world, &mut follow);
        world.finish_party_picker();
        world.update_game_mode(&mut NoHost);
        assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
    }

    /// `GameModePartyPicker::Enter` 0x0076CF40 shows the cover (CALL 0x0076D156) and sets the opening (+0xA0, 0x0076D160) with
    /// the wait at 0 (0x0076D15A); it hides nothing, so the opening waits on the cover's own byte: not ready, Wait; once the
    /// cover's FadeComplete has come, Open.
    #[test]
    fn game_mode_party_picker_enter_0x0076cf40_puts_the_cover_up_and_waits_on_it() {
        use crate::gui::mode_effects::{PartyPickerPhase, PickerStep};
        let mut t = Tree::default();
        gui_fade_to_black_loading_on_show(&mut t);
        t.picker_phase = PartyPickerPhase::entered();
        assert!(t.up(Screen::FadeToBlackLoading));
        assert_eq!(t.picker_phase.update(0.5, t.fade_complete), PickerStep::Wait);
        assert!(t.up(Screen::FadeToBlackLoading));
        assert!(fade_message("GUIFadeToBlackLoading.FadeComplete", &mut t));
        assert_eq!(t.picker_phase.update(0.25, t.fade_complete), PickerStep::Open);
    }

    /// `GameModePartyPicker::Enter` 0x0076CF40: the entry under the cursor (+0x9C) is cleared (0x0076D028) and every chosen
    /// slot (+0x124) set to -1 (0x0076D0B1): a picker made anew holds no choice and nothing under the pointer.
    #[test]
    fn game_mode_party_picker_enter_0x0076cf40_starts_with_no_choice_and_nothing_under_the_pointer() {
        let view = PickerView::default();
        assert!(view.chosen.is_empty());
        assert!(view.over.is_none());
    }

    /// `FadeCompleteMessage`'s handler (0x007281B0) sets the cover's byte; another of the cover's messages is not taken.
    #[test]
    fn fade_complete_0x007281b0_sets_the_covers_byte() {
        let mut t = Tree::default();
        assert!(!fade_message("GUIFadeToBlackLoading.Other", &mut t));
        assert!(!t.fade_complete);
        assert!(fade_message("GUIFadeToBlackLoading.FadeComplete", &mut t));
        assert!(t.fade_complete);
    }

    /// 0x007281B2: the handler only sets the byte, never toggles or clears it, and touches nothing else of the scene: a
    /// second FadeComplete leaves it set, no screen is shown and the picker's phase stays as it was.
    #[test]
    fn a_second_fade_complete_leaves_the_byte_set_and_nothing_else_changed() {
        let mut t = Tree::default();
        t.picker_phase.closing = true;
        assert!(fade_message("GUIFadeToBlackLoading.FadeCompleteMessage", &mut t));
        assert!(fade_message("GUIFadeToBlackLoading.FadeComplete", &mut t));
        assert!(t.fade_complete);
        assert!(t.picker_phase.closing && !t.picker_phase.opening);
        assert!(t.full_screens.is_empty());
    }

    /// The exit (0x00765960) shows the cover, whose OnShow 0x007281C0 clears the byte; only the cover's FadeComplete after
    /// it (0x007281B0) sets it again, which is what the close waits for.
    #[test]
    fn the_byte_the_exit_clears_is_set_again_by_the_covers_fade_complete() {
        let mut t = Tree {
            fade_complete: true,
            ..Default::default()
        };
        handle_message_exit_party_picker_message(&mut t);
        assert!(!t.fade_complete);
        assert!(fade_message("GUIFadeToBlackLoading.FadeComplete", &mut t));
        assert!(t.fade_complete);
    }

    /// `SubmitPartyChanges` is ignored while the mode opens (+0xA0, 0x0076708C) or leaves (+0xA1, 0x00767060): the message
    /// is taken and nothing is done.
    #[test]
    fn submit_party_changes_is_ignored_while_the_mode_opens_or_leaves() {
        for (opening, closing) in [(true, false), (false, true)] {
            let mut world = World::default();
            let mut t = Tree {
                picker: Some(PickerView::default()),
                ..Default::default()
            };
            t.picker_phase.opening = opening;
            t.picker_phase.closing = closing;
            let mut log = Vec::new();
            assert!(message(
                "GameModeController.SubmitPartyChanges",
                &mut t,
                &mut world,
                &mut log
            ));
            assert!(!t.up(Screen::FadeToBlackLoading), "no exit");
            assert_eq!(t.picker_phase.closing, closing);
            assert_eq!(t.picker_phase.opening, opening);
            assert!(world.take_due_for_test().is_empty(), "no party changes");
        }
    }

    fn submit(t: &mut Tree, world: &mut World) -> bool {
        message("GameModeController.SubmitPartyChanges", t, world, &mut Vec::new())
    }

    /// 0x00767097 then 0x007670BC: Submit applies the changes (ApplyPartyChanges 0x00766C10, PARTYPICKER_CLOSED among them)
    /// and then exits: the events are queued and the cover is up with the closing begun.
    #[test]
    fn submit_applies_the_changes_then_exits() {
        let mut world = World::default();
        let mut t = Tree {
            picker: Some(PickerView::default()),
            ..Default::default()
        };
        assert!(submit(&mut t, &mut world));
        let events: Vec<i32> = world.take_due_for_test().iter().map(|(_, e)| e.kind).collect();
        assert!(events.contains(&crate::game_modes::screens::PARTYPICKER_CLOSED));
        assert!(t.up(Screen::FadeToBlackLoading));
        assert!(t.picker_phase.closing);
        assert_eq!(t.picker_phase.waited, 0.0);
    }

    /// Submit's exit is Escape's (0x00765960): the closing it sets makes a second Submit ignored (0x00767095), so the
    /// changes are applied once.
    #[test]
    fn a_second_submit_after_the_exit_applies_nothing() {
        let mut world = World::default();
        let mut t = Tree {
            picker: Some(PickerView::default()),
            ..Default::default()
        };
        assert!(submit(&mut t, &mut world));
        let first = world.take_due_for_test().len();
        assert!(first > 0);
        assert!(submit(&mut t, &mut world));
        assert!(world.take_due_for_test().is_empty());
        assert!(t.up(Screen::FadeToBlackLoading));
        assert!(
            !t.full_screens.ids().contains(&Screen::FadeToBlackLoading),
            "shown by `ShowScene`, on no stack"
        );
    }

    /// A picker whose chosen are the hero and one ACTIVE follower (slot 1), with the status given.
    fn unselect_scene(status: i32) -> (World, Tree, u32) {
        let mut world = World::default();
        let area = world.module();
        let follower = world.add(
            crate::world::state::object::ObjectType::Creature,
            "morrigan",
            "morrigan",
            area,
            Vec3::ZERO,
        );
        crate::game::party::membership::set_follower_state(
            &mut world,
            follower,
            crate::game::party::membership::ACTIVE,
        );
        world.interface_mut().party_picker = status;
        let t = Tree {
            picker: Some(PickerView {
                chosen: vec![world.hero(), follower],
                locked: vec![world.hero()],
                ..Default::default()
            }),
            ..Default::default()
        };
        (world, t, follower)
    }

    fn unselect(t: &mut Tree, world: &mut World, slot: usize) -> bool {
        message(
            &format!("GameModeController.UnselectPartyMemberMessage {slot}"),
            t,
            world,
            &mut Vec::new(),
        )
    }

    /// 0x007671D0 then 0x00767214: a deselect plays no Click, and the message is handled.
    #[test]
    fn unselect_party_member_0x00767100_deselect_plays_no_click() {
        let (mut world, mut t, _) = unselect_scene(crate::game_modes::screens::PP_GUI_STATUS_USE);
        assert!(unselect(&mut t, &mut world, 1));
        assert!(t.gui_sounds.is_empty());
        assert_eq!(t.picker.as_ref().unwrap().chosen, [world.hero()]);
    }

    /// 0x007671DA to 0x007671FE: where nothing is deselected (the status not USE, a free slot, the leader's) the Click
    /// (`PlayGUISound(0x40, "Click")`) plays, and the message is still handled (`MOV AL, 0x1` at 0x00767214).
    #[test]
    fn unselect_party_member_0x00767100_clicks_where_nothing_is_deselected_and_is_handled() {
        for (status, slot) in [
            (1, 1),
            (crate::game_modes::screens::PP_GUI_STATUS_USE, 2),
            (crate::game_modes::screens::PP_GUI_STATUS_USE, 0),
        ] {
            let (mut world, mut t, follower) = unselect_scene(status);
            assert!(unselect(&mut t, &mut world, slot));
            assert_eq!(t.gui_sounds, [crate::game_modes::screens::PICKER_CLICK]);
            assert_eq!(t.picker.as_ref().unwrap().chosen, [world.hero(), follower]);
        }
    }

    /// 0x007672A2: Remove All is always handled, and each of its four unselects that deselects nothing plays the Click:
    /// while the status is not USE all four, while it is USE the three slots but the follower's.
    #[test]
    fn clear_party_picker_0x00767230_is_handled_and_clicks_per_slot_left_alone() {
        for (status, clicks, left) in [(1, 4, 2), (crate::game_modes::screens::PP_GUI_STATUS_USE, 3, 1)] {
            let (mut world, mut t, _) = unselect_scene(status);
            assert!(message(
                "GameModeController.ClearPartyPickerMessage",
                &mut t,
                &mut world,
                &mut Vec::new()
            ));
            assert_eq!(t.gui_sounds, vec![crate::game_modes::screens::PICKER_CLICK; clicks]);
            assert_eq!(t.picker.as_ref().unwrap().chosen.len(), left);
        }
    }

    /// The picker's own messages are taken only while its view is up; `ShowPartyPicker` always is, its handler (0x007183A0)
    /// filing the mode's request with no test of a status.
    #[test]
    fn show_party_picker_0x007183a0_is_taken_with_no_picker_up() {
        let mut world = World::default();
        let mut t = Tree::default();
        let mut log = Vec::new();
        assert!(!message(
            "GameModeController.ClearPartyPicker",
            &mut t,
            &mut world,
            &mut log
        ));
        assert!(message(
            "GameModeController.ShowPartyPicker",
            &mut t,
            &mut world,
            &mut log
        ));
    }

    use crate::camera::camera_rig::{Data, POSITION_BLEND, POSITION_KEY};
    use crate::math::Quat;

    /// A rig standing at `place`, turned `orientation`, with a field of view of 30, nothing blending.
    fn rig_at(place: [f32; 4], orientation: Quat) -> CameraRig {
        let mut rig = CameraRig::default();
        rig.set_position(place, 0.0, 0);
        rig.set_orientation(orientation, 0.0, true);
        rig.set_fov(30.0, 0.0, 0);
        rig
    }

    fn run_out(rig: &mut CameraRig) {
        for _ in 0..30 {
            rig.update_blends(0.1);
        }
    }

    fn pan_target(rig: &CameraRig) -> [f32; 4] {
        match rig.find_behaviour(POSITION_BLEND, POSITION_KEY).map(|b| b.data) {
            Some(Data::Position { target, .. }) => target,
            other => panic!("no position blend: {other:?}"),
        }
    }

    /// 0x007659AB-0x007659C7: the target is the final place (+0x70) less `GetXAxis` of the orientation (+0x90); unturned, that
    /// is one metre down x, and the camera ends there.
    #[test]
    fn pan_left_0x00765990_goes_to_the_place_less_the_x_axis() {
        let mut rig = rig_at([1.0, 2.0, 3.0, 0.0], Quat::IDENTITY);
        handle_message_pan_camera_left_message(&mut rig);
        assert_eq!(pan_target(&rig), [0.0, 2.0, 3.0, 0.0]);
        run_out(&mut rig);
        assert_eq!(rig.place, [0.0, 2.0, 3.0, 0.0]);
    }

    /// `SetPosition` (0x007659CF) with 1.0 seconds (`FLD1` 0x007659B0) and ease 3 (`PUSH 3` 0x007659B9): a blend, not a jump;
    /// half way through its second the ease has covered more than half the way (2 (table(0.75) - 0.5), about 0.71), and it
    /// ends on the target after the second.
    #[test]
    fn pan_left_0x00765990_blends_over_a_second_by_ease_3() {
        let mut rig = rig_at([0.0; 4], Quat::IDENTITY);
        handle_message_pan_camera_left_message(&mut rig);
        let Some(Data::Position {
            duration, ease, start, ..
        }) = rig.find_behaviour(POSITION_BLEND, POSITION_KEY).map(|b| b.data)
        else {
            panic!("no position blend")
        };
        assert_eq!((duration, ease, start), (PICKER_PAN_SECONDS, PICKER_PAN_EASE, [0.0; 4]));
        assert_eq!(rig.place, [0.0; 4], "nothing moves before the rig updates");
        for _ in 0..5 {
            rig.update_blends(0.1);
        }
        let travelled = -rig.place[0];
        assert!(travelled > 0.65 && travelled < 0.76, "{travelled}");
        assert!(rig.is_position_blending());
        for _ in 0..6 {
            rig.update_blends(0.1);
        }
        assert_eq!(rig.place, [-1.0, 0.0, 0.0, 0.0]);
        assert!(!rig.is_position_blending());
    }

    /// The target is taken from the final place when the message comes: a second pan half way through the first goes one
    /// metre on from where the camera has come to, and replaces the first blend (one position blend in the list).
    #[test]
    fn pan_left_0x00765990_during_a_pan_goes_on_from_where_the_camera_is() {
        let mut rig = rig_at([0.0; 4], Quat::IDENTITY);
        handle_message_pan_camera_left_message(&mut rig);
        for _ in 0..5 {
            rig.update_blends(0.1);
        }
        let midway = rig.place;
        assert!(midway[0] > -1.0 && midway[0] < 0.0, "{midway:?}");
        handle_message_pan_camera_left_message(&mut rig);
        assert_eq!(pan_target(&rig), [midway[0] - 1.0, 0.0, 0.0, 0.0]);
        let blends = rig.behaviours().iter().filter(|b| b.kind == POSITION_BLEND).count();
        assert_eq!(blends, 1);
        run_out(&mut rig);
        assert_eq!(rig.place, [midway[0] - 1.0, 0.0, 0.0, 0.0]);
    }

    /// The axis is the orientation's (`GetXAxis` 0x004CBCE0), not the world's: turned a quarter about z, the camera's right is
    /// +y, so the left pan goes down y and leaves x.
    #[test]
    fn pan_left_0x00765990_follows_the_cameras_own_right() {
        let turned = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let mut rig = rig_at([5.0, 5.0, 1.0, 0.0], turned);
        handle_message_pan_camera_left_message(&mut rig);
        let right = turned.x_axis();
        assert!((right.y - 1.0).abs() < 1e-6 && right.x.abs() < 1e-6, "{right:?}");
        assert_eq!(pan_target(&rig), [5.0 - right.x, 5.0 - right.y, 1.0 - right.z, 0.0]);
    }

    /// Only the place is set (`SetPosition` alone, 0x007659CF): the orientation and the field of view stay through the pan.
    #[test]
    fn pan_left_0x00765990_moves_only_the_place() {
        let turned = Quat::from_rotation_z(0.3);
        let mut rig = rig_at([0.0; 4], turned);
        let (orientation, fov) = (rig.orientation, rig.fov);
        handle_message_pan_camera_left_message(&mut rig);
        run_out(&mut rig);
        assert_eq!((rig.orientation, rig.fov), (orientation, fov));
        assert_ne!(rig.place, [0.0; 4]);
    }

    /// `MOV AL, 0x1` (0x007659D5): handled, whatever the rig; the movie's message is kept for the game's one rig, on which
    /// it pans the camera.
    #[test]
    fn pan_left_0x00765990_is_always_handled_on_the_games_rig() {
        assert!(handle_message_pan_camera_left_message(&mut CameraRig::default()));
        let mut world = World::default();
        let mut t = Tree {
            picker: Some(PickerView::default()),
            ..Default::default()
        };
        let mut log = Vec::new();
        assert!(message(
            "GameModeController.PanCameraLeftMessage",
            &mut t,
            &mut world,
            &mut log
        ));
        let pans = std::mem::take(&mut t.picker.as_mut().unwrap().pans);
        assert_eq!(pans, [StagePan::Left]);
        let mut rig = rig_at([2.0, 0.0, 0.0, 0.0], Quat::IDENTITY);
        assert!(pans[0].apply(&mut rig));
        assert_eq!(pan_target(&rig), [1.0, 0.0, 0.0, 0.0]);
    }

    /// The right twin (0x007659E0, `ADDPS` at 0x00765A17) adds the axis: the two pans go opposite ways, the same length and
    /// time, so a right after a left that ran out brings the camera back.
    #[test]
    fn pan_left_0x00765990_and_its_right_twin_go_opposite_ways() {
        let mut rig = rig_at([3.0, 4.0, 5.0, 0.0], Quat::IDENTITY);
        handle_message_pan_camera_left_message(&mut rig);
        assert_eq!(pan_target(&rig), [2.0, 4.0, 5.0, 0.0]);
        run_out(&mut rig);
        assert!(handle_message_pan_camera_right_message(&mut rig));
        assert_eq!(pan_target(&rig), [3.0, 4.0, 5.0, 0.0]);
        run_out(&mut rig);
        assert_eq!(rig.place, [3.0, 4.0, 5.0, 0.0]);
    }

    /// 0x007659ED-0x00765A17: the target is the final place (+0x70) plus `GetXAxis` of the orientation (+0x90), the camera's
    /// own right: unturned, one metre up x; turned a quarter about z, one metre up y with x left.
    #[test]
    fn pan_right_0x007659e0_goes_to_the_place_plus_the_cameras_x_axis() {
        let mut rig = rig_at([1.0, 2.0, 3.0, 0.0], Quat::IDENTITY);
        handle_message_pan_camera_right_message(&mut rig);
        assert_eq!(pan_target(&rig), [2.0, 2.0, 3.0, 0.0]);
        run_out(&mut rig);
        assert_eq!(rig.place, [2.0, 2.0, 3.0, 0.0]);

        let turned = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let mut rig = rig_at([5.0, 5.0, 1.0, 0.0], turned);
        handle_message_pan_camera_right_message(&mut rig);
        let right = turned.x_axis();
        assert!((right.y - 1.0).abs() < 1e-6 && right.x.abs() < 1e-6, "{right:?}");
        assert_eq!(pan_target(&rig), [5.0 + right.x, 5.0 + right.y, 1.0 + right.z, 0.0]);
    }

    /// `SetPosition` (0x00765A1F) with 1.0 seconds (`FLD1` 0x00765A00) and ease 3 (`PUSH 0x3` 0x00765A09): nothing moves at
    /// the call, half way the ease has covered more than half, and after the second the camera is on the target, the
    /// orientation and field of view untouched.
    #[test]
    fn pan_right_0x007659e0_blends_over_a_second_by_ease_3() {
        let turned = Quat::from_rotation_z(0.3);
        let mut rig = rig_at([0.0; 4], Quat::IDENTITY);
        handle_message_pan_camera_right_message(&mut rig);
        let Some(Data::Position {
            duration, ease, start, ..
        }) = rig.find_behaviour(POSITION_BLEND, POSITION_KEY).map(|b| b.data)
        else {
            panic!("no position blend")
        };
        assert_eq!((duration, ease, start), (PICKER_PAN_SECONDS, PICKER_PAN_EASE, [0.0; 4]));
        assert_eq!(rig.place, [0.0; 4], "nothing moves before the rig updates");
        for _ in 0..5 {
            rig.update_blends(0.1);
        }
        let travelled = rig.place[0];
        assert!(travelled > 0.65 && travelled < 0.76, "{travelled}");
        assert!(rig.is_position_blending());
        for _ in 0..6 {
            rig.update_blends(0.1);
        }
        assert_eq!(rig.place, [1.0, 0.0, 0.0, 0.0]);
        assert!(!rig.is_position_blending());

        let mut rig = rig_at([0.0; 4], turned);
        let (orientation, fov) = (rig.orientation, rig.fov);
        handle_message_pan_camera_right_message(&mut rig);
        run_out(&mut rig);
        assert_eq!((rig.orientation, rig.fov), (orientation, fov));
    }

    /// The target is read from the place at the call: a second right pan half way through the first goes one metre on
    /// from where the camera has come to, and replaces the first blend.
    #[test]
    fn pan_right_0x007659e0_during_a_pan_goes_on_from_where_the_camera_is() {
        let mut rig = rig_at([0.0; 4], Quat::IDENTITY);
        handle_message_pan_camera_right_message(&mut rig);
        for _ in 0..5 {
            rig.update_blends(0.1);
        }
        let midway = rig.place;
        assert!(midway[0] > 0.0 && midway[0] < 1.0, "{midway:?}");
        handle_message_pan_camera_right_message(&mut rig);
        assert_eq!(pan_target(&rig), [midway[0] + 1.0, 0.0, 0.0, 0.0]);
        let blends = rig.behaviours().iter().filter(|b| b.kind == POSITION_BLEND).count();
        assert_eq!(blends, 1);
        run_out(&mut rig);
        assert_eq!(rig.place, [midway[0] + 1.0, 0.0, 0.0, 0.0]);
    }

    /// `MOV AL, 0x1` (0x00765A25): handled, whatever the rig; the movie's message is kept for the game's one rig, on which
    /// it pans the camera.
    #[test]
    fn pan_right_0x007659e0_is_always_handled_on_the_games_rig() {
        assert!(handle_message_pan_camera_right_message(&mut CameraRig::default()));
        let mut world = World::default();
        let mut t = Tree {
            picker: Some(PickerView::default()),
            ..Default::default()
        };
        let mut log = Vec::new();
        assert!(message(
            "GameModeController.PanCameraRightMessage",
            &mut t,
            &mut world,
            &mut log
        ));
        let pans = std::mem::take(&mut t.picker.as_mut().unwrap().pans);
        assert_eq!(pans, [StagePan::Right]);
        let mut rig = rig_at([2.0, 0.0, 0.0, 0.0], Quat::IDENTITY);
        assert!(pans[0].apply(&mut rig));
        assert_eq!(pan_target(&rig), [3.0, 0.0, 0.0, 0.0]);
    }

    fn close(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-5
    }

    /// The forward axis the stage's view reads (the rig's orientation's y axis) for a rig set by 0x007672C0.
    fn forward(rig: &CameraRig) -> Vec3 {
        rig.orientation.y_axis()
    }

    /// `ClearBehaviours` (0x006C4410 at 0x007672D1) first: a pan under way and a look-at asked for before the stage stood are
    /// gone, and nothing is left blending (the place, the turn and the field of view are each set at once).
    #[test]
    fn set_stage_camera_0x007672c0_clears_the_rigs_behaviours() {
        let mut rig = rig_at([0.0; 4], Quat::IDENTITY);
        handle_message_pan_camera_left_message(&mut rig);
        rig.start_look_at(7, [0.0; 4], None);
        assert!(!rig.behaviours().is_empty());
        set_stage_camera(&mut rig, (Vec3::new(1.0, 2.0, 0.0), Vec3::Y), None);
        assert!(rig.behaviours().is_empty(), "{:?}", rig.behaviours());
        assert!(!rig.is_position_blending());
    }

    /// `SetCollisionMode(0, true)` (0x006C2890 at 0x007672DD): the game's rig, which the explore view left in its close
    /// collision with a pull, stands on the stage with no collision and no pull, so its update places the camera where the
    /// stage put it.
    #[test]
    fn set_stage_camera_0x007672c0_clears_the_pull_in() {
        let mut rig = CameraRig::default();
        rig.set_collision_mode(crate::camera::CollisionMode::Close, false);
        set_stage_camera(&mut rig, (Vec3::new(1.0, 2.0, 0.0), Vec3::Y), None);
        assert_eq!(rig.collision_mode(), crate::camera::CollisionMode::Off);
        assert_eq!(rig.pull_in(), 0.0);
        let placed = rig.place;
        rig.update_blends(0.1);
        assert_eq!(rig.place, placed);
    }

    /// `SetFOV(s_fieldOfView, 0, 0)` at 0x007672F9: 30 degrees at once, no field of view blend.
    #[test]
    fn set_stage_camera_0x007672c0_sets_the_field_of_view_at_once() {
        let mut rig = CameraRig::default();
        rig.set_fov(60.0, 0.0, 0);
        rig.set_fov(45.0, 2.0, 1);
        set_stage_camera(&mut rig, (Vec3::ZERO, Vec3::Y), None);
        assert_eq!(rig.fov, STAGE_FIELD_OF_VIEW);
        assert!(!rig.has_behaviour(
            crate::camera::camera_rig::SCALAR_BLEND,
            crate::camera::camera_rig::FOV_KEY
        ));
    }

    /// 0x0076745A to 0x00767515: the eye is d F + P + side (F.y, -F.x, 0) + (0, 0, height), placed at once (no position
    /// blend): a hero at (10, 20, 1) facing +y stands the camera 7.75 m in front of it, half a metre to its left (-x) and
    /// 2.5 m up.
    #[test]
    fn set_stage_camera_0x007672c0_places_the_eye_from_the_heros_clone() {
        let mut rig = rig_at([100.0, 100.0, 100.0, 0.0], Quat::IDENTITY);
        let p = Vec3::new(10.0, 20.0, 1.0);
        set_stage_camera(&mut rig, (p, Vec3::Y), None);
        let eye = Vec3::Y * STAGE_DISTANCE_NARROW
            + p
            + Vec3::new(1.0, 0.0, 0.0) * STAGE_SIDE_OFFSET
            + Vec3::new(0.0, 0.0, STAGE_HEIGHT_OFFSET);
        assert_eq!(rig.place, [eye.x, eye.y, eye.z, 0.0]);
        assert!(close(eye, Vec3::new(9.5, 27.75, 3.5)), "{eye:?}");
        assert!(rig.find_behaviour(POSITION_BLEND, POSITION_KEY).is_none());
    }

    /// The hero's clone's orientation vector (+0x130, 0x007673CF) is used as it stands: its z counts in the step along it
    /// (0x007674EE) but not in the side step, which is (F.y, -F.x, 0) (0x00767471 to 0x0076748D). A hero at the origin
    /// tilted to (0, 0.8, 0.6) stands the camera at (-0.4, 6.2, 7.15).
    #[test]
    fn set_stage_camera_0x007672c0_takes_the_heros_orientation_vector_as_it_stands() {
        let mut rig = CameraRig::default();
        set_stage_camera(&mut rig, (Vec3::ZERO, Vec3::new(0.0, 0.8, 0.6)), None);
        let [x, y, z, _] = rig.place;
        assert!(close(Vec3::new(x, y, z), Vec3::new(-0.4, 6.2, 7.15)), "{:?}", rig.place);
    }

    /// The aspect (0x00767441) compared with 1.6 (0x00767443): from 1.6 up the wide distance, below it and with no view the
    /// narrow one.
    #[test]
    fn set_stage_camera_0x007672c0_takes_the_wide_distance_from_an_aspect_of_1_6() {
        let at = |aspect| {
            let mut rig = CameraRig::default();
            set_stage_camera(&mut rig, (Vec3::ZERO, Vec3::Y), aspect);
            rig.place[1]
        };
        assert_eq!(at(None), STAGE_DISTANCE_NARROW);
        assert_eq!(at(Some(4.0 / 3.0)), STAGE_DISTANCE_NARROW);
        assert_eq!(at(Some(1.6)), STAGE_DISTANCE_WIDE);
        assert_eq!(at(Some(16.0 / 9.0)), STAGE_DISTANCE_WIDE);
        assert_eq!(at(Some(1.59)), STAGE_DISTANCE_NARROW);
    }

    /// 0x0076751A to 0x0076759D: turned at once (rate 0, no rotation blend left) so the camera's forward axis is the unit
    /// vector from the eye to 0.75 m over the hero, whatever way the hero faces.
    #[test]
    fn set_stage_camera_0x007672c0_looks_at_the_hero_three_quarters_up() {
        for facing in [Vec3::Y, Vec3::X, Vec3::new(-0.6, 0.8, 0.0)] {
            let mut rig = rig_at([0.0; 4], Quat::from_rotation_z(1.0));
            let p = Vec3::new(3.0, -4.0, 2.0);
            set_stage_camera(&mut rig, (p, facing), None);
            let [x, y, z, _] = rig.place;
            let look = (p + Vec3::new(0.0, 0.0, STAGE_LOOK_HEIGHT) - Vec3::new(x, y, z)).normalized();
            assert!(close(forward(&rig), look), "{facing:?}: {:?} {look:?}", forward(&rig));
            assert!(!rig.has_behaviour(crate::camera::camera_rig::ROTATION_BLEND, POSITION_KEY));
        }
    }

    /// The look is taken from the rig's place after `SetPosition` (+0x70 read at 0x00767523), not where the camera stood:
    /// two rigs far apart before the call end turned the same way.
    #[test]
    fn set_stage_camera_0x007672c0_looks_from_the_new_place() {
        let hero = (Vec3::new(1.0, 1.0, 0.0), Vec3::Y);
        let mut near = rig_at([1.0, 9.0, 3.0, 0.0], Quat::IDENTITY);
        let mut far = rig_at([-500.0, 300.0, -40.0, 0.0], Quat::IDENTITY);
        set_stage_camera(&mut near, hero, None);
        set_stage_camera(&mut far, hero, None);
        assert!(close(forward(&near), forward(&far)));
        // Looking back at the hero (-y) and down.
        assert!(forward(&near).y < 0.0 && forward(&near).z < 0.0, "{:?}", forward(&near));
    }

    /// Set again over a rig a pan has moved, the stage gives the same place, turn and field of view: the placement is the
    /// hero's alone.
    #[test]
    fn set_stage_camera_0x007672c0_again_after_a_pan_gives_the_same_camera() {
        let hero = (Vec3::new(2.0, 3.0, 0.5), Vec3::new(0.0, -1.0, 0.0));
        let mut rig = CameraRig::default();
        set_stage_camera(&mut rig, hero, Some(1.6));
        let first = rig.clone();
        handle_message_pan_camera_right_message(&mut rig);
        for _ in 0..30 {
            rig.update_blends(0.1);
        }
        assert_ne!(rig.place, first.place);
        set_stage_camera(&mut rig, hero, Some(1.6));
        assert_eq!(rig.place, first.place);
        assert_eq!(rig.fov, first.fov);
        assert!(close(forward(&rig), forward(&first)));
    }

    /// A picker table of the tests: each row's Tag and its AddAnimation, RemoveAnimation, AddSound and RemoveSound (none for a
    /// cell that is not there).
    type Rows = Vec<(Option<&'static str>, [Option<i32>; 4])>;

    /// The entry's values read from the table `name` of `tables`, none where none of them has the name.
    fn read_named(table: &str, tag: Option<&str>, tables: &[(&str, &Rows)]) -> Option<EntryRow> {
        let columns = [
            ENTRY_ADD_ANIMATION_COLUMN,
            ENTRY_REMOVE_ANIMATION_COLUMN,
            ENTRY_ADD_SOUND_COLUMN,
            ENTRY_REMOVE_SOUND_COLUMN,
        ];
        read_entry_rows(table, tag, |name| {
            let rows: &Rows = tables.iter().find(|t| t.0 == name)?.1;
            let tags: Vec<Option<String>> = rows.iter().map(|r| r.0.map(str::to_owned)).collect();
            Some((tags, move |row: usize, column: u32| {
                let at = columns.iter().position(|&c| c == column)?;
                rows.get(row)?.1[at]
            }))
        })
    }

    fn read(tag: Option<&str>, rows: &Rows) -> EntryRow {
        read_named("the_table", tag, &[("the_table", rows)]).unwrap()
    }

    /// 0x007678A0 and 0x007678D5: the table is the one the module names, `partypicker` (g_partyPickerName 0x00C35E1C, the
    /// world's default) until a script names another, and found by that name.
    #[test]
    fn read_entry_rows_0x00767830_reads_the_table_the_module_names() {
        let stock = picker_rows();
        let other: Rows = vec![(Some("alistair"), [Some(21), Some(22), Some(23), Some(24)])];
        let tables = [
            (crate::world::area::DEFAULT_PARTY_PICKER_NAME, &stock),
            ("my_table", &other),
        ];
        let mut world = World::default();
        assert_eq!(
            read_named(&world.interface().party_picker_table, Some("alistair"), &tables),
            Some(entry([673, 675, 47, 54]))
        );
        world.interface_mut().party_picker_table = "my_table".into();
        assert_eq!(
            read_named(&world.interface().party_picker_table, Some("alistair"), &tables),
            Some(entry([21, 22, 23, 24]))
        );
    }

    /// The JZ at 0x007678DE: no table of the module's name, and no entry is written, whatever its tag.
    #[test]
    fn read_entry_rows_0x00767830_writes_nothing_where_no_table_has_the_name() {
        let stock = picker_rows();
        let tables = [("partypicker", &stock)];
        assert_eq!(read_named("no_such_table", Some("alistair"), &tables), None);
        assert_eq!(read_named("no_such_table", None, &tables), None);
        assert_eq!(read_named("", Some("player"), &tables), None);
    }

    fn entry(v: [i32; 4]) -> EntryRow {
        EntryRow {
            add_animation: v[0],
            remove_animation: v[1],
            add_sound: v[2],
            remove_sound: v[3],
        }
    }

    fn picker_rows() -> Rows {
        vec![
            (Some("player"), [Some(1), Some(1), Some(0), Some(0)]),
            (Some("alistair"), [Some(673), Some(675), Some(47), Some(54)]),
            (Some("morrigan"), [Some(10), Some(11), Some(12), Some(13)]),
            (Some("alistair"), [Some(90), Some(91), Some(92), Some(93)]),
        ]
    }

    /// 0x007679B0 to 0x007679E8: the rows walked by index, the first whose Tag is the creature's taken (the second
    /// `alistair` row is never reached).
    #[test]
    fn read_entry_rows_0x00767830_takes_the_first_row_with_the_creatures_tag() {
        let rows = picker_rows();
        assert_eq!(read(Some("alistair"), &rows), entry([673, 675, 47, 54]));
        assert_eq!(read(Some("morrigan"), &rows), entry([10, 11, 12, 13]));
    }

    /// `std::operator==` (0x004C0DE0 at 0x007679CD) compares the wide strings exactly: a tag differing only in case is no
    /// match, and the entry falls to row 0.
    #[test]
    fn read_entry_rows_0x00767830_matches_the_tag_in_its_case() {
        let rows = picker_rows();
        assert_eq!(read(Some("Alistair"), &rows), entry([1, 1, 0, 0]));
        assert_eq!(read(Some("MORRIGAN"), &rows), entry([1, 1, 0, 0]));
    }

    /// EBP zeroed at 0x00767987 and set only on a match (0x007679E8): no row with the tag, row 0's values.
    #[test]
    fn read_entry_rows_0x00767830_falls_to_row_0_where_no_tag_matches() {
        let rows = picker_rows();
        assert_eq!(read(Some("leliana"), &rows), entry([1, 1, 0, 0]));
        // A row without a Tag string is no match either.
        let rows: Rows = vec![
            (Some("player"), [Some(5), Some(6), Some(7), Some(8)]),
            (None, [Some(1), Some(2), Some(3), Some(4)]),
        ];
        assert_eq!(read(Some("dog"), &rows), entry([5, 6, 7, 8]));
    }

    /// No creature for the entry's id (the JZ at 0x00767990): the tag stays the empty string `L""` (0x00767971), which
    /// matches a row whose Tag is empty, else row 0.
    #[test]
    fn read_entry_rows_0x00767830_matches_no_creature_with_the_empty_tag() {
        let rows: Rows = vec![
            (Some("player"), [Some(1), Some(1), Some(0), Some(0)]),
            (Some(""), [Some(20), Some(21), Some(22), Some(23)]),
        ];
        assert_eq!(read(None, &rows), entry([20, 21, 22, 23]));
        assert_eq!(read(None, &picker_rows()), entry([1, 1, 0, 0]));
    }

    /// 0x007679EF to 0x00767A57: each column into its own field, the hashes the exe pushes, AddAnimation +0x14,
    /// RemoveAnimation +0x18, AddSound +0x1C, RemoveSound +0x20.
    #[test]
    fn read_entry_rows_0x00767830_reads_each_column_into_its_field() {
        assert_eq!(
            (
                ENTRY_TAG_COLUMN,
                ENTRY_ADD_ANIMATION_COLUMN,
                ENTRY_REMOVE_ANIMATION_COLUMN,
                ENTRY_ADD_SOUND_COLUMN,
                ENTRY_REMOVE_SOUND_COLUMN
            ),
            (0x88578372, 0xA1A48550, 0xFCA8F41D, 0x50853E6B, 0xFD7493A7)
        );
        let rows: Rows = vec![(Some("x"), [Some(101), Some(202), Some(303), Some(404)])];
        let got = read(Some("x"), &rows);
        assert_eq!(
            (got.add_animation, got.remove_animation, got.add_sound, got.remove_sound),
            (101, 202, 303, 404)
        );
    }

    /// The four reads share one slot ([ESP+0x14]): a failed read writes nothing, so its field takes the value the read before
    /// it left.
    #[test]
    fn read_entry_rows_0x00767830_a_failed_read_keeps_the_last_value() {
        let rows: Rows = vec![(Some("x"), [Some(673), None, Some(47), None])];
        assert_eq!(read(Some("x"), &rows), entry([673, 673, 47, 47]));
    }

    /// The rows' Tags are read into one string, made empty for the entry (0x0076795B): a row whose read writes nothing is
    /// compared as the string the row before it left, so before any string is written it equals the empty tag of an entry
    /// with no creature, and after one it equals nothing the walk has not already refused.
    #[test]
    fn read_entry_rows_0x00767830_a_row_without_a_tag_is_compared_as_the_string_before_it() {
        let rows: Rows = vec![
            (Some("player"), [Some(1), Some(2), Some(3), Some(4)]),
            (None, [Some(5), Some(6), Some(7), Some(8)]),
            (Some(""), [Some(9), Some(10), Some(11), Some(12)]),
        ];
        // "player" is still in the string at row 1: no match there for the empty tag, which row 2 has.
        assert_eq!(read(None, &rows), entry([9, 10, 11, 12]));
        // Nor does the stale "player" match again: the walk stopped at row 0.
        assert_eq!(read(Some("player"), &rows), entry([1, 2, 3, 4]));
        let rows: Rows = vec![
            (Some("player"), [Some(1), Some(2), Some(3), Some(4)]),
            (None, [Some(5), Some(6), Some(7), Some(8)]),
        ];
        assert_eq!(read(None, &rows), entry([1, 2, 3, 4]));
        // Nothing written yet: the string is the empty one, the tag of an entry with no creature.
        let rows: Rows = vec![
            (None, [Some(1), Some(2), Some(3), Some(4)]),
            (None, [Some(5), Some(6), Some(7), Some(8)]),
        ];
        assert_eq!(read(None, &rows), entry([1, 2, 3, 4]));
        let rows: Rows = vec![
            (Some("player"), [Some(1), Some(2), Some(3), Some(4)]),
            (None, [Some(5), Some(6), Some(7), Some(8)]),
        ];
        assert_eq!(read(Some("dog"), &rows), entry([1, 2, 3, 4]));
        let rows: Rows = vec![
            (None, [Some(1), Some(2), Some(3), Some(4)]),
            (None, [Some(5), Some(6), Some(7), Some(8)]),
            (Some("dog"), [Some(9), Some(10), Some(11), Some(12)]),
        ];
        assert_eq!(read(Some("dog"), &rows), entry([9, 10, 11, 12]));
    }

    /// The loop 0x007678F0 to 0x00767A8A: every entry of the list is given its own row's values, each by its own creature's
    /// tag, whatever the entries before it took.
    #[test]
    fn read_entry_rows_0x00767830_gives_each_entry_its_own_row() {
        let rows = picker_rows();
        let entries = [
            Some("morrigan"),
            Some("player"),
            None,
            Some("alistair"),
            Some("morrigan"),
        ];
        let got: Vec<EntryRow> = entries.iter().map(|&tag| read(tag, &rows)).collect();
        assert_eq!(
            got,
            [
                entry([10, 11, 12, 13]),
                entry([1, 1, 0, 0]),
                entry([1, 1, 0, 0]),
                entry([673, 675, 47, 54]),
                entry([10, 11, 12, 13]),
            ]
        );
    }

    fn mark(tag: &str, x: f32) -> StageMark {
        StageMark {
            tag: tag.into(),
            place: Vec3::new(x, 0.0, 0.0),
            facing: Vec3::new(0.0, x, 0.0),
        }
    }

    fn stage_entry(creature: u32, key: i32, tag: &str, stature: i64) -> StageEntry {
        StageEntry {
            creature,
            key,
            tag: tag.into(),
            stature,
        }
    }

    /// The place of each answer, by its x (the marks of the tests are put at x and face y = x).
    fn xs(placed: &[(Vec3, Vec3)]) -> Vec<f32> {
        placed.iter().map(|p| p.0.x).collect()
    }

    /// The sort at 0x0076AEF2 by key first, entries of one key in their order; the places are answered in that order.
    #[test]
    fn sort_and_place_entries_0x0076ae90_sorts_by_key_then_places() {
        let marks = StageMarks {
            med: vec![
                mark("char_med_1", 1.0),
                mark("char_med_2", 2.0),
                mark("char_med_3", 3.0),
            ],
            ..Default::default()
        };
        let mut entries = vec![
            stage_entry(10, crate::game::party::picker_stage::STAGE_NO_ROW_KEY, "x", 1),
            stage_entry(11, 5, "y", 1),
            stage_entry(12, 0, "z", 1),
        ];
        let placed = sort_and_place_entries(&mut entries, &marks);
        assert_eq!(entries.iter().map(|e| e.creature).collect::<Vec<_>>(), [12, 11, 10]);
        assert_eq!(xs(&placed), [1.0, 2.0, 3.0]);
        let mut same = vec![stage_entry(1, 4, "a", 1), stage_entry(2, 4, "b", 1)];
        sort_and_place_entries(&mut same, &marks);
        assert_eq!(same.iter().map(|e| e.creature).collect::<Vec<_>>(), [1, 2]);
    }

    /// 0x0076B028 to 0x0076B0EC: a named mark whose tag past its first five characters is the creature's, in any case, gives
    /// its place and orientation vector; the first such mark wins over a stature mark and a later named one.
    #[test]
    fn sort_and_place_entries_0x0076ae90_puts_a_creature_on_its_named_mark() {
        let marks = StageMarks {
            med: vec![mark("char_med", 1.0)],
            named: vec![
                mark("char_morrigan", 7.0),
                mark("CHAR_Alistair", 8.0),
                mark("char_alistair", 9.0),
            ],
            ..Default::default()
        };
        let mut entries = vec![stage_entry(1, 0, "alistair", 1)];
        let placed = sort_and_place_entries(&mut entries, &marks);
        assert_eq!(placed, [(Vec3::new(8.0, 0.0, 0.0), Vec3::new(0.0, 8.0, 0.0))]);
    }

    /// The named match jumps past the counters (0x0076B0FE): two entries of one tag share the mark, and the stature list is
    /// still whole for the next entry.
    #[test]
    fn sort_and_place_entries_0x0076ae90_a_named_mark_is_not_used_up() {
        let marks = StageMarks {
            med: vec![mark("char_med_a", 1.0), mark("char_med_b", 2.0)],
            named: vec![mark("char_dog", 5.0)],
            ..Default::default()
        };
        let mut entries = vec![
            stage_entry(1, 0, "dog", 1),
            stage_entry(2, 1, "dog", 1),
            stage_entry(3, 2, "wynne", 1),
        ];
        let placed = sort_and_place_entries(&mut entries, &marks);
        assert_eq!(xs(&placed), [5.0, 5.0, 1.0]);
    }

    /// 0x0076B145 to 0x0076B315: stature 0 the short list, 2 the tall, any other the medium, each list its own count.
    #[test]
    fn sort_and_place_entries_0x0076ae90_takes_the_next_mark_of_the_statures_list() {
        let marks = StageMarks {
            short: vec![mark("char_short_1", 1.0), mark("char_short_2", 2.0)],
            med: vec![mark("char_med_1", 11.0), mark("char_med_2", 12.0)],
            tall: vec![mark("char_tall_1", 21.0)],
            named: Vec::new(),
        };
        let mut entries = vec![
            stage_entry(1, 0, "a", 0),
            stage_entry(2, 1, "b", 2),
            stage_entry(3, 2, "c", 1),
            stage_entry(4, 3, "d", 0),
            stage_entry(5, 4, "e", 7),
        ];
        let placed = sort_and_place_entries(&mut entries, &marks);
        assert_eq!(xs(&placed), [1.0, 21.0, 11.0, 2.0, 12.0]);
    }

    /// Each entry starts at the origin and the zero vector (0x0076AF26 to 0x0076AF46): a stature list run out leaves it
    /// there, whatever the other lists hold.
    #[test]
    fn sort_and_place_entries_0x0076ae90_a_list_run_out_leaves_the_origin() {
        let marks = StageMarks {
            short: vec![mark("char_short", 1.0)],
            med: vec![mark("char_med", 2.0)],
            ..Default::default()
        };
        let mut entries = vec![
            stage_entry(1, 0, "a", 2),
            stage_entry(2, 1, "b", 0),
            stage_entry(3, 2, "c", 0),
        ];
        let placed = sort_and_place_entries(&mut entries, &marks);
        assert_eq!(placed[0], (Vec3::ZERO, Vec3::ZERO));
        assert_eq!(placed[1].0.x, 1.0);
        assert_eq!(placed[2], (Vec3::ZERO, Vec3::ZERO));
    }

    /// No creature (0x0076AFA3): the tag stays empty, which only a named mark of five characters matches; else the stature's.
    #[test]
    fn sort_and_place_entries_0x0076ae90_no_creature_has_the_empty_tag() {
        let lists = |named| StageMarks {
            med: vec![mark("char_med", 2.0)],
            named,
            ..Default::default()
        };
        let mut entries = vec![stage_entry(1, 0, "", 1)];
        let placed = sort_and_place_entries(&mut entries, &lists(vec![mark("char_x", 4.0), mark("char_", 3.0)]));
        assert_eq!(xs(&placed), [3.0]);
        let placed = sort_and_place_entries(&mut entries, &lists(vec![mark("char_x", 4.0)]));
        assert_eq!(xs(&placed), [2.0]);
    }

    /// `GatherStageMarks` (0x0076CC90): by the tag's start in any case, tall, then medium, then short, then any other `char_`
    /// named; a mark of none is in no list.
    #[test]
    fn gather_stage_marks_0x0076cc90_files_marks_by_their_tags_start() {
        let marks = StageMarks::gather([
            mark("char_tall_01", 1.0),
            mark("CHAR_MED", 2.0),
            mark("char_short2", 3.0),
            mark("char_player", 4.0),
            mark("Char_Medium", 5.0),
            mark("stage_light", 6.0),
            mark("char", 7.0),
        ]);
        assert_eq!(
            xs(&marks.tall.iter().map(|m| (m.place, m.facing)).collect::<Vec<_>>()),
            [1.0]
        );
        assert_eq!(
            xs(&marks.med.iter().map(|m| (m.place, m.facing)).collect::<Vec<_>>()),
            [2.0, 5.0]
        );
        assert_eq!(
            xs(&marks.short.iter().map(|m| (m.place, m.facing)).collect::<Vec<_>>()),
            [3.0]
        );
        assert_eq!(
            xs(&marks.named.iter().map(|m| (m.place, m.facing)).collect::<Vec<_>>()),
            [4.0]
        );
    }

    /// When the stage's marks are gathered, the picker shall put each stature list's marks in the order of their tags,
    /// so the figures stand on them by tag whatever order the stage lists them in, and shall leave the named marks in
    /// the stage's order. [GameModePartyPicker::GatherStageMarks 0x0076CC90: the sorts at 0x0076CE91, 0x0076CED3,
    /// 0x0076CF15]
    #[test]
    fn the_stature_marks_are_taken_by_tag_and_the_named_marks_in_the_stages_order() {
        let marks = StageMarks::gather([
            mark("char_med_3", 3.0),
            mark("char_med_1", 1.0),
            mark("char_med_2", 2.0),
            mark("char_zevran", 9.0),
            mark("char_alistair", 8.0),
        ]);
        let xs_of = |list: &[StageMark]| xs(&list.iter().map(|m| (m.place, m.facing)).collect::<Vec<_>>());
        assert_eq!(xs_of(&marks.med), [1.0, 2.0, 3.0]);
        assert_eq!(xs_of(&marks.named), [9.0, 8.0]);
    }

    /// The two together, as the stage runs them: `char_player` is the hero's mark (its tag past `char_`), and the followers
    /// without a mark of their own fill their stature's list.
    #[test]
    fn sort_and_place_entries_0x0076ae90_over_gathered_marks() {
        let marks = StageMarks::gather([
            mark("char_med_01", 1.0),
            mark("char_player", 9.0),
            mark("char_med_02", 2.0),
        ]);
        let mut entries = vec![
            stage_entry(1, crate::game::party::picker_stage::STAGE_NO_ROW_KEY, "leliana", 1),
            stage_entry(2, 0, "player", 1),
            stage_entry(3, 3, "sten", 1),
        ];
        let placed = sort_and_place_entries(&mut entries, &marks);
        assert_eq!(entries.iter().map(|e| e.creature).collect::<Vec<_>>(), [2, 3, 1]);
        assert_eq!(xs(&placed), [9.0, 1.0, 2.0]);
    }

    /// What the frame has in force in the tests: the frame effects by name, and the colour curve, none for the default's.
    type Frame = (Vec<&'static str>, Option<&'static str>);

    /// `CCArea::ActivateSavingPrevious` 0x00707040 makes the stage current through `SetSceneActive` 0x0067C3B0, whose
    /// `SetCurrentFrameEffects` 0x0067B1B0 puts the stage's own list (+0x5F4) and curve in force, the default curve where the
    /// stage has none (+0x6CC 0); `RestorePreviousActive` 0x00707020 makes the area kept at +0x6E8 current again, its list and
    /// curve with it.
    #[test]
    fn the_stage_is_current_while_the_picker_is_up_and_the_area_played_again_at_its_close() {
        let stage: Frame = (vec!["da_bloom", "da_hsvmatrix"], None);
        let mut frame: Frame = (vec!["da_bloom"], Some("cc_camp"));
        let mut previous = None;

        make_stage_current(true, Some(&stage), &mut previous, &mut frame);
        assert_eq!(frame.0, ["da_bloom", "da_hsvmatrix"]);
        assert_eq!(frame.1, None, "the stage has no curve: the default's");

        // Every frame the picker stays up: the area kept is still the one played, not the stage.
        make_stage_current(true, Some(&stage), &mut previous, &mut frame);
        assert_eq!(previous.as_ref().and_then(|p| p.1), Some("cc_camp"));

        make_stage_current(false, Some(&stage), &mut previous, &mut frame);
        assert_eq!(frame.0, ["da_bloom"]);
        assert_eq!(frame.1, Some("cc_camp"));
        assert!(previous.is_none());
    }

    /// 0x0067B1B7-0x0067B1BD: the area made current puts its own list (+0x5F4) in g_frameBufferEffects, the list in force
    /// before replaced, not merged: none of the area played's effects stays while the stage is current.
    #[test]
    fn the_stage_s_list_replaces_the_list_in_force() {
        let stage: Frame = (vec!["da_hsvmatrix"], Some("cc_stage"));
        let mut frame: Frame = (vec!["da_bloom", "da_fade"], Some("cc_camp"));
        let mut previous = None;
        make_stage_current(true, Some(&stage), &mut previous, &mut frame);
        assert_eq!(frame.0, ["da_hsvmatrix"]);
        assert_eq!(frame.1, Some("cc_stage"));
    }

    /// 0x0067B1CB: a stage with an empty curve name, made current over an area with one, clears the area's slot
    /// (ClearAreaColorCurve 0x00458A10): the default is drawn, not the curve of the area played.
    #[test]
    fn a_stage_without_a_curve_leaves_none_of_the_area_played_s() {
        let stage: Frame = (vec!["da_bloom"], Some(""));
        let mut frame: Frame = (vec!["da_bloom"], Some("cc_camp"));
        let mut previous = None;
        make_stage_current(true, Some(&stage), &mut previous, &mut frame);
        assert_eq!(crate::rendering::frame_effects::areas::curve_in_force(frame.1), None);
        make_stage_current(false, Some(&stage), &mut previous, &mut frame);
        assert_eq!(
            crate::rendering::frame_effects::areas::curve_in_force(frame.1),
            Some("cc_camp")
        );
    }

    /// 0x00707040 keeps the controlled creature's area at the stage's +0x6E8 (the store at 0x0070705C) before
    /// `SetSceneActive` makes the stage current: what is kept at the opening is what the frame had in force, whole.
    #[test]
    fn activate_saving_previous_0x00707040_keeps_the_area_played_at_the_opening() {
        let stage: Frame = (vec!["da_hsvmatrix"], None);
        let mut frame: Frame = (vec!["da_bloom", "da_dof"], Some("cc_camp"));
        let mut previous = None;
        make_stage_current(true, Some(&stage), &mut previous, &mut frame);
        assert_eq!(previous, Some((vec!["da_bloom", "da_dof"], Some("cc_camp"))));
    }

    /// `SetCurrentFrameEffects` 0x0067B1B0, as 0x00707040's `SetSceneActive(true)` reaches it: the stage's list (+0x5F4) and,
    /// where the stage has a curve (+0x6CC not 0), that curve (0x0067B1DA), not the default's and not the area played's.
    #[test]
    fn activate_saving_previous_0x00707040_puts_the_stages_list_and_its_own_curve_in_force() {
        let stage: Frame = (vec!["da_hsvmatrix"], Some("cc_stage"));
        let mut frame: Frame = (vec!["da_bloom"], Some("cc_camp"));
        let mut previous = None;
        make_stage_current(true, Some(&stage), &mut previous, &mut frame);
        assert_eq!(frame, stage);
    }

    /// The area kept at +0x6E8 is the one played: while the stage stays current, frame after frame, it is not replaced by the
    /// stage, the frame keeps the stage's, and the close (`RestorePreviousActive` 0x00707020) still gives the area played back.
    #[test]
    fn activate_saving_previous_0x00707040_never_keeps_the_stage_itself() {
        let stage: Frame = (vec!["da_hsvmatrix"], None);
        let played: Frame = (vec!["da_bloom"], Some("cc_camp"));
        let mut frame = played.clone();
        let mut previous = None;
        for _ in 0..3 {
            make_stage_current(true, Some(&stage), &mut previous, &mut frame);
            assert_eq!(previous.as_ref(), Some(&played));
            assert_eq!(frame, stage);
        }
        make_stage_current(false, Some(&stage), &mut previous, &mut frame);
        assert_eq!(frame, played);
        // A close with nothing kept (the stage never made current) leaves the frame alone.
        make_stage_current(false, Some(&stage), &mut previous, &mut frame);
        assert_eq!(frame, played);
        assert!(previous.is_none());
    }

    /// Until the stage's set is made there is no stage to make current: the area played stays in force, and none is kept.
    #[test]
    fn nothing_is_made_current_before_the_stage_is_read() {
        let mut frame: Frame = (vec!["da_bloom"], Some("cc_camp"));
        let mut previous = None;
        make_stage_current(true, None, &mut previous, &mut frame);
        assert!(previous.is_none());
        assert_eq!(frame.0, ["da_bloom"]);
        assert_eq!(frame.1, Some("cc_camp"));
    }

    /// A stage table of the tests: each row's Tag, its ID, Stature and VFX, and its BlendTree (none for a cell that is not
    /// there).
    type StageRows = Vec<(Option<&'static str>, [Option<i32>; 3], Option<&'static str>)>;

    /// What `build_entries` makes of `world` over the table `table` of `tables`, none where none of them has the name.
    fn built_from(world: &World, table: &str, tables: &[(&str, &StageRows)]) -> Option<BuiltEntries> {
        build_entries(world, table, |name| {
            let rows: &StageRows = tables.iter().find(|t| t.0 == name)?.1;
            let tags: Vec<Option<String>> = rows.iter().map(|r| r.0.map(str::to_owned)).collect();
            let int = move |row: usize, column: u32| {
                let at = [STAGE_KEY_COLUMN, STAGE_STATURE_COLUMN, STAGE_VFX_COLUMN]
                    .iter()
                    .position(|&c| c == column)?;
                rows.get(row)?.1[at]
            };
            let text = move |row: usize, column: u32| {
                if column != STAGE_BLEND_TREE_COLUMN {
                    return None;
                }
                rows.get(row)?.2.map(str::to_owned)
            };
            Some((tags, int, text))
        })
    }

    /// The entries over the world's own picker table, `rows`.
    fn built(world: &World, rows: &StageRows) -> BuiltEntries {
        let name = world.interface().party_picker_table.clone();
        built_from(world, &name, &[(name.as_str(), rows)]).unwrap()
    }

    fn member(world: &mut World, tag: &str, state: i32) -> u32 {
        let area = world.module();
        let o = world.add(
            crate::world::state::object::ObjectType::Creature,
            tag,
            tag,
            area,
            Vec3::ZERO,
        );
        crate::game::party::membership::set_follower_state(world, o, state);
        o
    }

    fn entry_of(built: &BuiltEntries, creature: u32) -> PickerStageEntry {
        built.entries.iter().find(|e| e.creature == creature).cloned().unwrap()
    }

    /// 0x0076C235: where no table has the module's picker table's name, nothing is built, not even the slots and the locks.
    #[test]
    fn build_entries_0x0076c170_builds_nothing_without_the_named_table() {
        let mut w = World::default();
        member(&mut w, "alistair", crate::game::party::membership::LOCKED_ACTIVE);
        let rows: StageRows = vec![(Some("alistair"), [Some(1), Some(2), Some(3)], Some("pp_alistair"))];
        assert_eq!(
            built_from(&w, &w.interface().party_picker_table.clone(), &[("other", &rows)]),
            None
        );
    }

    /// 0x0076C208 and 0x0076C22C: the table is the one the module names (`GetPartyPicker` 0x0062EE20), found by that name.
    #[test]
    fn build_entries_0x0076c170_reads_the_table_the_module_names() {
        let mut w = World::default();
        let alistair = member(&mut w, "alistair", crate::game::party::membership::ACTIVE);
        let stock: StageRows = vec![(Some("alistair"), [Some(9), None, None], None)];
        let other: StageRows = vec![(Some("alistair"), [Some(5), None, None], None)];
        let tables = [
            (crate::world::area::DEFAULT_PARTY_PICKER_NAME, &stock),
            ("my_table", &other),
        ];
        let table = w.interface().party_picker_table.clone();
        assert_eq!(entry_of(&built_from(&w, &table, &tables).unwrap(), alistair).key, 9);
        w.interface_mut().party_picker_table = "my_table".into();
        let table = w.interface().party_picker_table.clone();
        assert_eq!(entry_of(&built_from(&w, &table, &tables).unwrap(), alistair).key, 5);
    }

    /// The loop 0x0076C261 to 0x0076C473: one entry for each creature of the pool (+0x244), in the pool's order, whatever
    /// its follower state and whether or not the table has a row of it.
    #[test]
    fn build_entries_0x0076c170_makes_an_entry_for_each_pool_creature_in_order() {
        let mut w = World::default();
        let hero = w.hero();
        let a = member(&mut w, "alistair", crate::game::party::membership::ACTIVE);
        let b = member(&mut w, "leliana", crate::game::party::membership::AVAILABLE);
        let c = member(&mut w, "jowan", crate::game::party::membership::UNAVAILABLE);
        let rows: StageRows = vec![(Some("leliana"), [Some(1), None, None], None)];
        let creatures: Vec<u32> = built(&w, &rows).entries.iter().map(|e| e.creature).collect();
        assert_eq!(creatures, crate::game::party::membership::pool(&w));
        assert_eq!(creatures, [hero, a, b, c]);
    }

    /// 0x0076C2A9: a pool creature whose `IsSummonedCreature` byte is set gets no entry, and so neither a slot nor a lock.
    #[test]
    fn build_entries_0x0076c170_skips_a_summoned_creature() {
        let mut w = World::default();
        let hero = w.hero();
        let summoned = member(&mut w, "summon", crate::game::party::membership::LOCKED_ACTIVE);
        w.creature_data_mut(summoned).summon_link.is_summoned = true;
        let b = built(&w, &Vec::new());
        assert_eq!(b.entries.iter().map(|e| e.creature).collect::<Vec<_>>(), [hero]);
        assert!(!b.chosen.contains(&summoned));
        assert!(!b.locked.contains(&summoned));
    }

    /// 0x0076C2DC: the entry marked the hero's is the party leader's (`GetPartyLeader` +0x1E8), not the player's hero.
    #[test]
    fn build_entries_0x0076c170_marks_the_leaders_entry_the_heros() {
        let mut w = World::default();
        let hero = w.hero();
        let a = member(&mut w, "alistair", crate::game::party::membership::ACTIVE);
        assert!(entry_of(&built(&w, &Vec::new()), hero).hero);
        crate::game::party::membership::for_script_set_party_leader(&mut w, a);
        let b = built(&w, &Vec::new());
        assert!(entry_of(&b, a).hero);
        assert!(!entry_of(&b, hero).hero);
    }

    /// 0x0076C2EE, 0x0076C2F6, 0x0076C2FE and 0x0076C314: with no row of its tag the entry keeps key 0x7FFFFFFF, stature 1,
    /// the empty blend tree and VFX 0, not row 0's.
    #[test]
    fn build_entries_0x0076c170_an_entry_with_no_row_keeps_the_defaults() {
        let mut w = World::default();
        let a = member(&mut w, "alistair", crate::game::party::membership::ACTIVE);
        let rows: StageRows = vec![(Some("player"), [Some(0), Some(2), Some(3042)], Some("pp_player"))];
        let e = entry_of(&built(&w, &rows), a);
        assert_eq!(e.key, crate::game::party::picker_stage::STAGE_NO_ROW_KEY);
        assert_eq!(e.stature, STAGE_DEFAULT_STATURE);
        assert_eq!(e.blend_tree, "");
        assert_eq!(e.vfx, 0);
    }

    /// 0x0076C381 to 0x0076C3CF: the first row by index whose Tag is the creature's gives its ID, Stature, BlendTree and VFX;
    /// a later row of the same tag is never read.
    #[test]
    fn build_entries_0x0076c170_the_first_matching_row_gives_all_four() {
        let mut w = World::default();
        let a = member(&mut w, "morrigan", crate::game::party::membership::ACTIVE);
        let rows: StageRows = vec![
            (Some("alistair"), [Some(1), Some(0), Some(0)], Some("pp_alistair")),
            (Some("morrigan"), [Some(4), Some(2), Some(3042)], Some("pp_morrigan")),
            (Some("morrigan"), [Some(8), Some(0), Some(7)], Some("pp_other")),
        ];
        let e = entry_of(&built(&w, &rows), a);
        assert_eq!(
            (e.key, e.stature, e.blend_tree.as_str(), e.vfx),
            (4, 2, "pp_morrigan", 3042)
        );
    }

    /// `std::operator==` (0x004C0DE0 at 0x0076C355): the tags are compared as wide strings, in their case.
    #[test]
    fn build_entries_0x0076c170_matches_the_tag_in_its_case() {
        let mut w = World::default();
        let a = member(&mut w, "alistair", crate::game::party::membership::ACTIVE);
        let rows: StageRows = vec![(Some("Alistair"), [Some(3), Some(2), Some(5)], Some("pp_alistair"))];
        let e = entry_of(&built(&w, &rows), a);
        assert_eq!(e.key, crate::game::party::picker_stage::STAGE_NO_ROW_KEY);
        assert_eq!(e.blend_tree, "");
    }

    /// 0x0076C326: each row's Tag is read into a string made empty for it, so a row whose read writes nothing is the empty
    /// string: no match for a tagged creature, and a match for one with the empty tag.
    #[test]
    fn build_entries_0x0076c170_a_row_with_no_tag_is_the_empty_string() {
        let mut w = World::default();
        let a = member(&mut w, "alistair", crate::game::party::membership::ACTIVE);
        let untagged = member(&mut w, "", crate::game::party::membership::AVAILABLE);
        let rows: StageRows = vec![
            (Some("alistair"), [Some(1), None, None], None),
            (None, [Some(6), None, None], None),
            (Some("x"), [Some(2), None, None], None),
        ];
        let b = built(&w, &rows);
        assert_eq!(entry_of(&b, a).key, 1);
        assert_eq!(entry_of(&b, untagged).key, 6);
    }

    /// 0x0076C381 to 0x0076C3CF: each read writes its own field, so a read that writes nothing leaves that field's default.
    #[test]
    fn build_entries_0x0076c170_a_failed_read_keeps_the_fields_default() {
        let mut w = World::default();
        let a = member(&mut w, "alistair", crate::game::party::membership::ACTIVE);
        let rows: StageRows = vec![(Some("alistair"), [Some(4), None, None], None)];
        let e = entry_of(&built(&w, &rows), a);
        assert_eq!(
            (e.key, e.stature, e.blend_tree.as_str(), e.vfx),
            (4, STAGE_DEFAULT_STATURE, "", 0)
        );
    }

    /// The slots and locks `build_entries` leaves are `picker_start`'s (0x0076C479 to 0x0076C5DE) over the same entries.
    #[test]
    fn build_entries_0x0076c170_leaves_picker_starts_slots_and_locks() {
        let mut w = World::default();
        member(&mut w, "alistair", crate::game::party::membership::LOCKED_ACTIVE);
        member(&mut w, "morrigan", crate::game::party::membership::ACTIVE);
        member(&mut w, "leliana", crate::game::party::membership::AVAILABLE);
        let b = built(&w, &Vec::new());
        assert_eq!((b.chosen, b.locked), crate::game_modes::screens::picker_start(&w));
    }

    /// The entries feed the stage's sort and placement (`SortAndPlaceEntries` 0x0076AE90): the row's ID is the key the
    /// entries are sorted by, its Stature the mark list taken, a creature with no row last.
    #[test]
    fn build_entries_0x0076c170_keys_and_statures_order_and_place_the_stage() {
        let mut w = World::default();
        let hero = w.hero();
        let a = member(&mut w, "alistair", crate::game::party::membership::ACTIVE);
        let m = member(&mut w, "morrigan", crate::game::party::membership::AVAILABLE);
        let rows: StageRows = vec![
            (Some("alistair"), [Some(2), Some(2), None], None),
            (Some("morrigan"), [Some(1), Some(0), None], None),
        ];
        let b = built(&w, &rows);
        let mut entries: Vec<StageEntry> = b
            .entries
            .iter()
            .map(|e| StageEntry {
                creature: e.creature,
                key: e.key,
                tag: w.get(e.creature).unwrap().tag.clone(),
                stature: i64::from(e.stature),
            })
            .collect();
        let marks = StageMarks {
            short: vec![StageMark {
                tag: "char_short".into(),
                place: Vec3::new(1.0, 0.0, 0.0),
                facing: Vec3::ZERO,
            }],
            ..StageMarks::default()
        };
        let placed = sort_and_place_entries(&mut entries, &marks);
        assert_eq!(entries.iter().map(|e| e.creature).collect::<Vec<_>>(), [m, a, hero]);
        assert_eq!(placed[0].0, Vec3::new(1.0, 0.0, 0.0));
    }
}
