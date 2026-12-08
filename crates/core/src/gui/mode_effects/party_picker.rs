//! Party picker cover transitions and entry descriptions.

// The party picker's opening and closing (`GameModePartyPicker::Update` 0x0076C720), per frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PartyPickerPhase {
    /// The mode is opening (+0xA0): the entries are not yet built.
    pub opening: bool,
    /// The mode is closing (+0xA1).
    pub closing: bool,
    /// The mode is finished (+0x98, `IsFinished` 0x0076AAB0): the controller leaves it.
    pub finished: bool,
    /// The seconds waited for the cover scene (+0xD4).
    pub waited: f32,
}

/// What the picker's update asks of the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickerStep {
    /// Waiting for the cover.
    Wait,
    /// Opened: the module gets PARTYPICKER_INIT (104), the entries are built, sorted, placed and posed, the stage
    /// camera set, scene 0x1B shown and 0x22 hidden.
    Open,
    /// Closed: scene 0x1B hidden; the mode is finished.
    Close,
    /// Open: the entry under the cursor, the entries, the camera, the area, are updated.
    Run,
}

/// The seconds the picker waits for the cover scene (0x00B1D0E4).
pub const PICKER_COVER_WAIT: f32 = 2.0;

impl PartyPickerPhase {
    /// A picker just entered: opening.
    pub fn entered() -> Self {
        Self {
            opening: true,
            ..Self::default()
        }
    }

    /// Whether the update runs the open picker (`GameModePartyPicker::Update` 0x0076C720: neither +0xA0, 0x0076C771,
    /// nor +0xA1, 0x0076C8AE): only then is the entry under the cursor picked and its name and description written, the
    /// entries updated (`PartyPickerEntry::Update` 0x00765880: the clones' look-at and effects), the camera's blends
    /// run (slot +0x58) and the stage's area updated (`CCArea::Update` 0x0068AF30: the clones' animation). While the
    /// mode opens or closes the update only waits: the stage stands as the last run left it, the entry under the cursor
    /// (+0x9C) and its texts too.
    pub fn runs(&self) -> bool {
        !self.opening && !self.closing
    }

    /// One frame: `cover_ready` is whether scene 0x22 is absent, or has bit 0 of its flags (+0xA0), or +0xC0 set. The
    /// wait ends then, or after [`PICKER_COVER_WAIT`] seconds.
    ///
    /// Left: the first two tests (0x0076C79B, 0x0076C7A4 and their twins 0x0076C8D4, 0x0076C8DD). Scene 0x22 is there
    /// in both waits (the enter 0x0076CF40 and the exit 0x00765960 show it before either flag is set), and its +0xA0 is
    /// the `b` its constructor is given, 4 for load_fade (paragon-gui's `scene_b`), bit 0 clear: the host hands the
    /// cover's byte (+0xC0, `Tree::fade_complete`) alone.
    pub fn update(&mut self, dt: f32, cover_ready: bool) -> PickerStep {
        if self.opening || self.closing {
            self.waited += dt;
            if !(cover_ready || self.waited >= PICKER_COVER_WAIT) {
                return PickerStep::Wait;
            }
            if self.opening {
                self.opening = false;
                return PickerStep::Open;
            }
            self.closing = false;
            self.finished = true;
            return PickerStep::Close;
        }
        PickerStep::Run
    }

    /// The description of the entry under the cursor (`GameModePartyPicker::Update` 0x0076C720, 0x0076C9E1 to
    /// 0x0076CADB): string 0x4F7B7's text (`label`, "Level"), a space (0x00AF0CA4), the creature's level
    /// (`CCCreature::GetLevel` 0x00630460, `ECString::FromLong`), a space and its class's name (`CCCreatureStats`
    /// +0x7C).
    pub fn mouse_over_description(label: &str, level: i32, class: &str) -> String {
        format!("{label} {level} {class}")
    }

    /// [`Self::mouse_over_description`] of `creature`, its parts read as the update reads them: the level its
    /// `GetLevel` gives (the total of [`crate::game::creature_update::LEVEL`] truncated), the class's name (the Classes
    /// row of its class, [`crate::game::abilities::gate::CURRENT_CLASS`], by its NameStrRef: `Stats.ClassName`) and
    /// [`PICKER_LEVEL_LABEL`]'s text, each empty where the tables or the talk table have none.
    pub fn entry_description(
        world: &crate::world::World,
        data: &dyn crate::world::game::Data,
        creature: u32,
    ) -> String {
        use crate::world::properties::PropertyValue::Total;
        let level = world.property(creature, crate::game::creature_update::LEVEL, Total) as i32;
        let class = world.property(creature, crate::game::abilities::gate::CURRENT_CLASS, Total) as i32;
        let class = crate::tables::cla_data::name_str_ref(data, class)
            .and_then(|name| data.string(name))
            .unwrap_or_default();
        let label = data.string(PICKER_LEVEL_LABEL).unwrap_or_default();
        Self::mouse_over_description(&label, level, &class)
    }
}

/// The talk table's string the picker's description begins with, "Level" (`GameModePartyPicker::Update` 0x0076C720,
/// 0x0076C9E2).
pub const PICKER_LEVEL_LABEL: i32 = 0x4F7B7;
