//! The floaty layer (#356): the game's `floatylayer.gfx` given what the engine gives it, the names and health bars over
//! heads, the damage numbers and floaty text, the barks' lines, the plot icons and the arrows at the screen's edge. Read in
//! the GOG exe, two readings reconciled each: the layer's update (`GUI::GUIFloatyLayer::Update` 0x0063E5B0) and where the
//! floaties come from (the six floaty classes, the script commands, the creatures' and placeables' markers, the barks).
//!
//! - **A floaty** is the layer's object with an owner, an id the movie knows and a kind (+0x28): 1 stats (a name plate with
//!   its health bar), 2 message, 3 icon, 4 action bar, 5 off-screen arrow, 6 debug text; the movie's symbol is the kind less
//!   one (`Floaty::Init`, 0x00764A40 to 0x00764C60). Ids come from one counter that only goes up (`AddFloaty` 0x0063E530,
//!   0x00C343C4). Making one queues its create (`QueueCreate` 0x007647B0); removing one queues its hide, then its destroy
//!   (`RemoveFloaty` 0x0063DD00, `ReleaseFloaty` 0x0063CDE0). [`FloatyLayer`] holds them.
//! - **Each frame** a floaty's update (slot 4) counts its lifetime down (none at -1), projects its owner's place raised by its
//!   height and 0.1 m (or the place it was fixed at), and shows it while on screen in the explore, combat or party picker
//!   mode; its stage place and distance, when they change, mark it dirty (`Floaty::Update` 0x00764820). The stats floaty
//!   then sends its flags, name, health and rank when one of the numbers changed (0x00764E40); the arrow sends its type and
//!   the place where the line from the camera crosses the view's edge (0x00765210, 0x006960C0).
//! - **The layer's pass** (0x0063E5B0) counts each owner's messages, updates every floaty not made this frame, removes the
//!   expired, and re-sends a floaty's place, scale and alpha when it is dirty or its stack offset changed: an owner's N
//!   messages stack N (the oldest) down to 1 (the newest). The scale is 1 to 5 m and two thirds from 30 m; the alpha 1. The
//!   lists are then given to the movie as its `FloatyLayer.Batch*` arrays, a group only when its first list has something,
//!   and `FloatyLayer.ProcessBatchUpdates()` once (gui.rs `drive`, [`Batch::deliver`]).
//! - **Who makes them**: the scripts' `DisplayFloatyMessage`, `ShowFloatyIcon`, `SignalDamage` and `DisplayStatusMessage`
//!   ([`requests`]); each creature's and placeable's interaction marker, every explore frame (slot 106,
//!   `CCCreature::UpdateInteractionMarker` 0x006A52C0, `CCPlaceable::UpdateInteractionMarker` 0x0074CA80); the party's
//!   arrows (`CCParty::Add` 0x00637560); the plot icons (`CCObject::UpdatePlotMarker` 0x006979A0); the barks
//!   (`CAmbientDialogManager::PlayLine` 0x006FE4A0) ([`markers`]).
//!
//! Read in the exe: the hover (+0x42D, `SetHighlighted`) is the cursor object (`UpdateHighlightedObject` 0x0070D6E0, explore
//! +0xCC), not the glow's mouse-over (+0x42F, `SetHoverObject` 0x0070C040); the object's "in the world" byte (+0x1AC) is its
//! visible byte (`CCObject::SetVisible` 0x0069A950 at 0x0069A985; `UpdatePlotMarker` 0x006979A0 tests it), its going out
//! the removal of its floaties (`~CCObject` 0x0069A1C3); a placeable's +0x638 is its BaseType, 1 for a door, which has no
//! marker (0x0074CABA); a placeable's height (+0x6C8, `GetHeight` 0x00750F80) is written by `InitFields`, `OnModelReady`,
//! `FinishLoad` and the copy (`paragon_core::get_height` says how, and where the model's box is not at hand); the area's
//! floaty point (layout +0x550) is the ChunkManager's origin (`World::layout_origin`, `paragon_core::floaty_stats::is_object_near_camera_focus`); `IsInCombat` is
//! `[[+0xC60]] == 1`, the combat word `GetCombatState` (0x0065DDD0) returns, the creature's `combat_state`; the arrow's
//! start is the explore controller's focus plus its pivot offset (0x006960C0: slots 0x30 and 0x34). Not
//! ported: the icons' and action bars' line of sight (`World::IsRayClear`, mask 0x3024) and room test, a placeable's room
//! test on a room level (`CCParty::IsObjectInMemberRoom`), the action bar (kind 4: what writes its record, +0xB64, is not
//! read).

use crate::conversation::dialogue::Talks;
use crate::render::glow::ObjectGlow;
use crate::render::render_path::PathCamera;
use crate::scripting::ScriptWorld;
use crate::ui::gui::SharedTree;
use crate::world::level::{Install, LevelRoot};
use bevy::prelude::*;
use paragon_core::cast::{ActionBarSent, SubActionProgress, wants_action_bar};
use paragon_core::{FloatyRequest, GameMode, ObjectType};
use paragon_gui::player::ExternalValue;
use std::collections::{BTreeMap, HashMap};

/// A floaty's kind (+0x28): `IsKind`'s number (0x007645D0 1, 0x007645F0 2, 0x00764620 3, 0x00764640 4, 0x00764660 5,
/// 0x007646E0 6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Stats = 1,
    Message = 2,
    Icon = 3,
    ActionBar = 4, // `IsKind` 0x00764640; `UpdateInteractionMarker` 0x006A52C0 adds it (AddFloaty call 0x006A53BA)
    Offscreen = 5,
}

impl Kind {
    /// The movie's symbol (`FloatyLayer.FLOATY_SYMBOL_*`), which each kind's `Init` queues: the kind less one.
    fn symbol(self) -> i32 {
        self as i32 - 1
    }
}

/// The message styles (FloatyMessage.as `MESSAGE_STYLE_*`).
pub(crate) const STYLE_HIT: i32 = 1;
pub(crate) const STYLE_CRITICAL: i32 = 2;
pub(crate) const STYLE_AMBIENT: i32 = 3;
pub(crate) const STYLE_DESCRIPTION: i32 = 4;

/// `AddMessageFloaty` (0x0063FB15): the messages an object may have at once.
const MESSAGES_PER_OWNER: usize = 6;
/// `SetMessage` (0x00765120): a hit's or a critical hit's lifetime (0x00ADEEB0), what a timed message gets over its
/// duration (0x00AE7108), and the duration an ambient line is sent with (0x00AF9C88).
const HIT_SECONDS: f32 = 1.25;
const MESSAGE_EXTRA: f32 = 2.0;
const AMBIENT_DURATION: f32 = 2_147_483_648.0;
/// `OnSignalDamage` (0x00764760): a hostile's arrow's lifetime (0x00C0D620).
const SIGNAL_SECONDS: f32 = 2.0;
/// `Floaty::Update`: above the owner's height (0x00AE7D70).
const ABOVE: f32 = 0.1;
/// `CCObject::IsWithinCameraRange` (0x00694DF0, 0x00B03BF8), and a placeable's own camera distance (0x0074CA20, 0x00C0CBC0).
const CAMERA_RANGE: f32 = 60.0;
const PLACEABLE_RANGE: f32 = 50.0;
/// The height `CAppearance::SizeFromAprBase` (0x00748A40) starts from, the float 0x3FE66666 it passes to `SetHeight` when the
/// apr_base row has no Height cell.
const APPEARANCE_HEIGHT: f32 = 1.8;
/// A placeable's BaseType (+0x638) of a door, which `CCPlaceable::UpdateInteractionMarker` (0x0074CA80, the compare at
/// 0x0074CABA) gives no marker.
const DOOR_BASE_TYPE: i32 = 1;
/// Whether a placeable's BaseType (+0x638) is a door's.
fn is_door(base_type: Option<i32>) -> bool {
    base_type == Some(DOOR_BASE_TYPE)
}

/// The ambient manager's bark colour (0x006FE779: 0xFFFFFF).
const WHITE: u32 = 0x00FF_FFFF;

/// `CalcDistanceScale` (0x0063BFA0): full size to 5 m, two thirds (0x3F2AAAAB) from 30 m, linear between.
pub(crate) fn distance_scale(depth: f32) -> f32 {
    let t = ((depth - 5.0) / (30.0 - 5.0)).clamp(0.0, 1.0);
    1.0 + t * (2.0 / 3.0 - 1.0)
}

/// `CalcNearScale` (0x0063C020), the alpha: from 1 at 2 m to 1 at 7 m, always 1.
pub(crate) fn near_alpha(_depth: f32) -> f32 {
    1.0
}

/// What the stats floaty shows (`StatsFloaty::Update` 0x00764E40): the flags (`Floaty.FLOATY_STATS_*`), the name, the
/// health's current and total, the rank. Sent when the flags, either health or the rank changed; never for the name alone.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Stats {
    pub flags: i32,
    pub name: String,
    pub current: i32,
    pub total: i32,
    pub rank: i32,
}

/// What a frame's floaties need of the world and the camera, for the layer's update.
pub(crate) trait Scene {
    /// The owner's place raised by its height and 0.1 m, in the game's axes; none where it is gone.
    fn place(&self, owner: u32) -> Option<Vec3>;
    /// Where a place is on the stage and whether it is in front (`WorldToStage` 0x0063C0A0: the x and y are scaled
    /// whether or not it is, and `onScreen` goes back with them, 0x0063C115); none where there is no camera.
    fn world_to_stage(&self, at: Vec3) -> Option<(f32, f32, bool)>;
    /// The place's distance from the camera.
    fn distance(&self, at: Vec3) -> f32;
    /// The mode lets a floaty show (0x00764983: explore, combat, party picker).
    fn mode_shows(&self) -> bool;
    /// The owner's stats for its stats floaty.
    fn stats(&self, owner: u32) -> Stats;
    /// The owner's arrow (0x00765210): none for an owner not a creature; else its type (0 a party member, 1 another),
    /// whether it shows and its screen place.
    fn arrow(&self, owner: u32) -> Option<(i32, bool, (i32, i32))>;
    /// The owner's sub-action progress (creature +0xB64); none for an owner that is gone (`ActionBarFloaty::Update` 0x00764B42).
    fn progress(&self, owner: u32) -> Option<SubActionProgress>;
}

/// One floaty: the object's fields the layer and the movie use (`Floaty::Init` 0x00764580, `Update` 0x00764820).
#[derive(Clone, Debug)]
struct Floaty {
    owner: u32,
    kind: Kind,
    /// +0x18.
    shown: bool,
    /// +0x1C: seconds left; at or below 0 it never runs out (Init's -1.0).
    lifetime: f32,
    /// +0x20, +0x21.
    expired: bool,
    dirty: bool,
    /// +0x22 and +0x30: the place a hit was struck at, which it stays at.
    fixed: Option<Vec3>,
    /// +0x24: the stack offset last sent.
    offset: i32,
    /// +0x40..+0x48: the stage place and the distance last sent.
    stage: (f32, f32, f32),
    /// A message's style (+0x50).
    style: i32,
    /// A stats floaty's last numbers sent (+0x50..+0x5C: flags, current, total, rank).
    sent: [i32; 4],
    /// An arrow's last place sent (+0x50, +0x54).
    arrow: (i32, i32),
    /// An action bar's last value and held byte sent (+0x50, +0x54: `ActionBarFloaty::Init` 0x00764AE0).
    bar: ActionBarSent,
}

impl Floaty {
    /// `Floaty::Init` (0x00764580) leaves the lifetime at -1.0 (never); `MessageFloaty::Init` (0x00764A80) then makes it 4.0 s
    /// until `SetMessage` gives its own, and `IconFloaty::Init` (0x00764AB0) and `OffscreenIndicatorFloaty::Init` (0x00764C30)
    /// add nothing but the create's queueing ([`FloatyLayer::add`]).
    fn new(owner: u32, kind: Kind) -> Self {
        Self {
            owner,
            kind,
            shown: false,
            lifetime: if kind == Kind::Message { 4.0 } else { -1.0 },
            expired: false,
            dirty: false,
            fixed: None,
            offset: 0,
            stage: (0.0, 0.0, 0.0),
            style: 0,
            sent: [0; 4],
            arrow: (0, 0),
            bar: ActionBarSent::default(),
        }
    }

    /// The lifetime's count (0x0076482F-0x00764864, 0x00765218): only while above 0; expired once below.
    fn age(&mut self, dt: f32) -> bool {
        if self.lifetime > 0.0 {
            self.lifetime -= dt;
            if self.lifetime < 0.0 {
                self.expired = true;
            }
        }
        self.expired
    }
}

/// The frame's lists for the movie, in the engine's set order (0x0063E96A-0x0063F820) and with its types: the creates,
/// destroys, shows and hides; the places; then each kind's data. The status lines are `DisplayStatusMessage`'s direct calls.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Batch {
    create_ids: Vec<u32>,
    create_symbols: Vec<i32>,
    destroy_ids: Vec<u32>,
    show_ids: Vec<u32>,
    hide_ids: Vec<u32>,
    update_ids: Vec<u32>,
    /// Five a floaty: x, y, the distance, the scale, the alpha.
    update_values: Vec<f32>,
    update_offsets: Vec<i32>,
    message_ids: Vec<u32>,
    message_strings: Vec<String>,
    message_styles: Vec<i32>,
    message_colours: Vec<u32>,
    message_durations: Vec<f32>,
    stats_ids: Vec<u32>,
    stats_flags: Vec<i32>,
    stats_names: Vec<String>,
    stats_current: Vec<i32>,
    stats_total: Vec<i32>,
    stats_ranks: Vec<i32>,
    icon_ids: Vec<u32>,
    icon_names: Vec<String>,
    offscreen_ids: Vec<u32>,
    offscreen_types: Vec<i32>,
    offscreen_xs: Vec<i32>,
    offscreen_ys: Vec<i32>,
    /// `FloatyLayer.DisplayStatusMessage(text, colour)` (0x0063C260), in order.
    pub(crate) status: Vec<(String, u32)>,
    /// `FloatyLayer.UpdateActionBarFloatyData(id, value, held)` (`ActionBarFloaty::Update` 0x00764B20): a direct call from the
    /// floaty's own update, so made before the frame's arrays are set.
    pub(crate) bars: Vec<(u32, f32, bool)>,
}

impl Batch {
    pub(crate) fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Another frame's lists after these: what was queued while the movie could not take it is kept (0x0063E5DB).
    pub(crate) fn append(&mut self, mut other: Batch) {
        macro_rules! all {
            ($($f:ident),*) => { $(self.$f.append(&mut other.$f);)* };
        }
        all!(
            create_ids,
            create_symbols,
            destroy_ids,
            show_ids,
            hide_ids,
            update_ids,
            update_values,
            update_offsets,
            message_ids,
            message_strings,
            message_styles,
            message_colours,
            message_durations,
            stats_ids,
            stats_flags,
            stats_names,
            stats_current,
            stats_total,
            stats_ranks,
            icon_ids,
            icon_names,
            offscreen_ids,
            offscreen_types,
            offscreen_xs,
            offscreen_ys,
            status,
            bars
        );
    }

    /// The arrays as the movie is given them (`SetArray` through the movie view's +0x34), each group only when its first list
    /// has something, in the engine's order; and whether anything was given, for `ProcessBatchUpdates`.
    pub(crate) fn arrays(&self) -> Vec<(&'static str, ExternalValue)> {
        fn ints<T: Copy + Into<f64>>(v: &[T]) -> ExternalValue {
            ExternalValue::List(v.iter().map(|&x| ExternalValue::Number(x.into())).collect())
        }
        // A blank string is marked with a character 1, which the bridge takes off (player.rs `marked`).
        fn strings(v: &[String]) -> ExternalValue {
            ExternalValue::List(
                v.iter()
                    .map(|s| {
                        ExternalValue::String(if s.trim().is_empty() {
                            format!("{}{s}", char::from(1))
                        } else {
                            s.clone()
                        })
                    })
                    .collect(),
            )
        }
        let mut out = Vec::new();
        let mut group = |first: bool, arrays: Vec<(&'static str, ExternalValue)>| {
            if first {
                out.extend(arrays);
            }
        };
        group(
            !self.create_ids.is_empty(),
            vec![
                ("FloatyLayer.BatchCreateIDs", ints(&self.create_ids)),
                ("FloatyLayer.BatchCreateSymbolIDs", ints(&self.create_symbols)),
            ],
        );
        group(
            !self.destroy_ids.is_empty(),
            vec![("FloatyLayer.BatchDestroyIDs", ints(&self.destroy_ids))],
        );
        group(
            !self.show_ids.is_empty(),
            vec![("FloatyLayer.BatchShowIDs", ints(&self.show_ids))],
        );
        group(
            !self.hide_ids.is_empty(),
            vec![("FloatyLayer.BatchHideIDs", ints(&self.hide_ids))],
        );
        group(
            !self.update_ids.is_empty(),
            vec![
                ("FloatyLayer.BatchUpdateIDs", ints(&self.update_ids)),
                (
                    "FloatyLayer.BatchUpdatePositionsScalesAlphas",
                    ints(&self.update_values),
                ),
                ("FloatyLayer.BatchUpdateOffsets", ints(&self.update_offsets)),
            ],
        );
        group(
            !self.message_ids.is_empty(),
            vec![
                ("FloatyLayer.BatchUpdateMessageIDs", ints(&self.message_ids)),
                ("FloatyLayer.BatchUpdateMessageStrings", strings(&self.message_strings)),
                ("FloatyLayer.BatchUpdateMessageStyles", ints(&self.message_styles)),
                ("FloatyLayer.BatchUpdateMessageColours", ints(&self.message_colours)),
                ("FloatyLayer.BatchUpdateMessageDurations", ints(&self.message_durations)),
            ],
        );
        group(
            !self.stats_ids.is_empty(),
            vec![
                ("FloatyLayer.BatchUpdateStatsIDs", ints(&self.stats_ids)),
                ("FloatyLayer.BatchUpdateStatsFlags", ints(&self.stats_flags)),
                ("FloatyLayer.BatchUpdateStatsNames", strings(&self.stats_names)),
                ("FloatyLayer.BatchUpdateStatsCurrentHealths", ints(&self.stats_current)),
                ("FloatyLayer.BatchUpdateStatsTotalHealths", ints(&self.stats_total)),
                ("FloatyLayer.BatchUpdateStatsRanks", ints(&self.stats_ranks)),
            ],
        );
        group(
            !self.icon_ids.is_empty(),
            vec![
                ("FloatyLayer.BatchUpdateIconIDs", ints(&self.icon_ids)),
                ("FloatyLayer.BatchUpdateIconNames", strings(&self.icon_names)),
            ],
        );
        group(
            !self.offscreen_ids.is_empty(),
            vec![
                ("FloatyLayer.BatchUpdateOffscreenIDs", ints(&self.offscreen_ids)),
                ("FloatyLayer.BatchUpdateOffscreenTypes", ints(&self.offscreen_types)),
                ("FloatyLayer.BatchUpdateOffscreenXs", ints(&self.offscreen_xs)),
                ("FloatyLayer.BatchUpdateOffscreenYs", ints(&self.offscreen_ys)),
            ],
        );
        out
    }

    /// The batch given to the movie: the arrays, then `FloatyLayer.ProcessBatchUpdates()` once if any was set (0x0063F96B),
    /// and the status lines' calls (0x0063C260: a string and the colour as an unsigned number).
    pub(crate) fn deliver(self, gui: &mut paragon_gui::player::Gui) {
        for (id, value, held) in &self.bars {
            gui.invoke(
                "FloatyLayer",
                "UpdateActionBarFloatyData",
                &[
                    ExternalValue::Number(f64::from(*id)),
                    ExternalValue::Number(f64::from(*value)),
                    ExternalValue::Bool(*held),
                ],
            );
        }
        let arrays = self.arrays();
        let any = !arrays.is_empty();
        for (path, value) in arrays {
            gui.set_variable(path, value);
        }
        if any {
            gui.invoke("FloatyLayer", "ProcessBatchUpdates", &[]);
        }
        for (text, colour) in self.status {
            gui.invoke(
                "FloatyLayer",
                "DisplayStatusMessage",
                &[ExternalValue::String(text), ExternalValue::Number(f64::from(colour))],
            );
        }
    }
}

/// The floaty layer (`GUI::GUIFloatyLayer`, made by `FloatyLayer::Get` 0x00523880): its floaties by id, the id counter, the
/// lists queued for the movie, and what keeps a floaty's id (a creature's stats +0xC64 and arrow +0xC6C, a placeable's
/// stats +0x6C4, a bark's entry +0x20).
#[derive(Resource, Default)]
pub(crate) struct FloatyLayer {
    floaties: BTreeMap<u32, Floaty>,
    /// `g_nextFloatyId` (0x00C343C4), pre-incremented.
    next: u32,
    batch: Batch,
    stats: HashMap<u32, u32>,
    arrows: HashMap<u32, u32>,
    /// Each creature's action bar floaty (+0xC68), made once its progress shows and kept till the creature goes.
    bars: HashMap<u32, u32>,
    /// The plot icon each object was last given (`UpdatePlotMarker`), and the area they were given in.
    plot: HashMap<u32, String>,
    plot_area: Option<u32>,
    /// Whether the layer's scene was up at the last update, so its show ([`FloatyLayer::on_show`]) is seen once.
    scene_up: bool,
    /// Each bark's line and its message floaty.
    barks: HashMap<Entity, (u32, Option<u32>)>,
}

impl FloatyLayer {
    /// `AddFloaty` (0x0063E530): the next id, the floaty made (`GUIFloatyLayer::CreateFloaty` 0x0063E4A0: the pool of its kind,
    /// 1 to 6, the kind stored at +0x28; any other kind makes none) and its create queued (`Init(1, owner, id)`), then filed
    /// by its id (0x004DB640). An owner whose id (+0x4) is OBJECT_INVALID gets none and 0, the counter left as it was
    /// (0x0063E547).
    fn add_floaty(&mut self, owner: u32, kind: Kind) -> u32 {
        if owner == paragon_core::OBJECT_INVALID {
            return 0;
        }
        self.next += 1;
        let id = self.next;
        self.floaties.insert(id, Floaty::new(owner, kind));
        self.batch.create_ids.push(id);
        self.batch.create_symbols.push(kind.symbol());
        id
    }

    /// `RemoveFloaty` (0x0063DD00): hidden whatever it was (0x0063DD48), then destroyed (`ReleaseFloaty`; `Floaty::QueueDestroy`
    /// 0x007647D0 files its id in the destroy batch).
    fn remove_floaty(&mut self, id: u32) {
        if self.floaties.remove(&id).is_some() {
            self.batch.hide_ids.push(id);
            self.batch.destroy_ids.push(id);
        }
    }

    /// `RemoveFloatiesOfOwner` (0x0063DD70), as an object goes (`~CCObject` 0x0069A1C3).
    fn remove_owner(&mut self, owner: u32) {
        let ids: Vec<u32> = self
            .floaties
            .iter()
            .filter(|(_, f)| f.owner == owner)
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            self.remove_floaty(id);
        }
        self.stats.remove(&owner);
        self.arrows.remove(&owner);
        self.bars.remove(&owner);
        self.plot.remove(&owner);
    }

    fn find(&self, owner: u32, kind: Kind) -> Option<u32> {
        self.floaties
            .iter()
            .find(|(_, f)| f.owner == owner && f.kind == kind)
            .map(|(id, _)| *id)
    }

    /// `AddMessageFloaty` (0x0063FAF0): refused for a description while the owner has one (`HasDescriptionFloaty`
    /// 0x0063C320) and for a seventh message (`CountFloatiesOfKind` 0x0063C3F0); else made and set (`SetMessage`
    /// 0x00765120): a hit or a critical hit lives 1.25 s fixed at `at`, an ambient line until removed (sent with 2^31), the
    /// rest their duration and 2 s. `at` is the owner's raised place.
    pub(crate) fn add_message_floaty(
        &mut self,
        owner: u32,
        text: &str,
        style: i32,
        colour: u32,
        duration: f32,
        at: Option<Vec3>,
    ) -> Option<u32> {
        let mine = || {
            self.floaties
                .values()
                .filter(|f| f.owner == owner && f.kind == Kind::Message)
        };
        // `MessageFloaty::HasStyle` (0x00764600) is this comparison.
        if style == STYLE_DESCRIPTION && mine().any(|f| f.style == STYLE_DESCRIPTION) {
            return None;
        }
        if mine().count() >= MESSAGES_PER_OWNER {
            return None;
        }
        let id = self.add_floaty(owner, Kind::Message);
        let floaty = self.floaties.get_mut(&id)?;
        floaty.style = style;
        let mut sent = duration;
        match style {
            STYLE_HIT | STYLE_CRITICAL => {
                floaty.lifetime = HIT_SECONDS;
                floaty.fixed = at;
            }
            STYLE_AMBIENT => {
                floaty.lifetime = 0.0;
                sent = AMBIENT_DURATION;
            }
            _ => floaty.lifetime = duration + MESSAGE_EXTRA,
        }
        let b = &mut self.batch;
        b.message_ids.push(id);
        b.message_strings.push(text.to_owned());
        b.message_styles.push(style);
        b.message_colours.push(colour);
        b.message_durations.push(sent);
        Some(id)
    }

    /// `SignalDamage` (0x0063FB80): the damager's arrow found or made, and `OnSignalDamage` (0x00764760) gives a hostile
    /// one 2 s, again at each signal: `hostile` is the damager's cached IsHostile byte (+0x4E8, 0x00764767), and a damager
    /// without it keeps its arrow's lifetime as it was.
    pub(crate) fn signal_damage(&mut self, damager: u32, hostile: bool) {
        let id = match self.find(damager, Kind::Offscreen) {
            Some(id) => id,
            None => self.add_floaty(damager, Kind::Offscreen),
        };
        if hostile && let Some(f) = self.floaties.get_mut(&id) {
            f.lifetime = SIGNAL_SECONDS;
        }
    }

    /// `ShowFloatyIcon` (0x0063FCF0): the owner's icon removed, and for a name a new one made with it (`SetIcon`
    /// 0x007651F0): a new id each call.
    pub(crate) fn show_floaty_icon(&mut self, owner: u32, icon: &str) {
        if let Some(id) = self.find(owner, Kind::Icon) {
            self.remove_floaty(id);
        }
        if !icon.is_empty() {
            let id = self.add_floaty(owner, Kind::Icon);
            // The name is set on the floaty found by `AddFloaty`'s id (the find at 0x0063FE11, the found path at
            // 0x0063FE42): the 0 of an invalid owner finds none, so no floaty is named.
            if !self.floaties.contains_key(&id) {
                return;
            }
            self.batch.icon_ids.push(id);
            self.batch.icon_names.push(icon.to_owned());
        }
    }

    /// Part of `CCCreature::CreateStatsFloaty`: `CreateStatsFloaty` / `DestroyStatsFloaty` (0x0069E4F0, 0x0069E520; a placeable's in its 0x0074CA80).
    fn set_stats_floaty(&mut self, owner: u32, on: bool) {
        match (on, self.stats.get(&owner).copied()) {
            (true, None) => {
                let id = self.add_floaty(owner, Kind::Stats);
                self.stats.insert(owner, id);
            }
            (false, Some(id)) => {
                self.remove_floaty(id);
                self.stats.remove(&owner);
            }
            _ => {}
        }
    }

    /// The action bar floaty `UpdateInteractionMarker` (0x006A52C0) adds once a creature's progress shows (`wants_action_bar`),
    /// +0xC68, kept till the creature goes (`~CCCreature` 0x006BB4B5).
    fn ensure_bar(&mut self, owner: u32) {
        if !self.bars.contains_key(&owner) {
            let id = self.add_floaty(owner, Kind::ActionBar);
            self.bars.insert(owner, id);
        }
    }

    /// Part of `CCCreature::CreateOffscreenIndicatorFloaty`: `CreateOffscreenIndicatorFloaty` / `DestroyOffscreenIndicatorFloaty` (0x0069E490, 0x0069E4C0), from `CCParty::Add`
    /// and `Remove`.
    fn set_offscreen_indicator_floaty(&mut self, owner: u32, on: bool) {
        match (on, self.arrows.get(&owner).copied()) {
            (true, None) => {
                let id = self.add_floaty(owner, Kind::Offscreen);
                self.arrows.insert(owner, id);
            }
            (false, Some(id)) => {
                self.remove_floaty(id);
                self.arrows.remove(&owner);
            }
            _ => {}
        }
    }

    /// One floaty's update (slot 4): the base's (0x00764820) for stats, messages and icons, the stats' sending after it
    /// (0x00764E40), the arrow's own (0x00765210). A show or a hide is queued as it changes (`Floaty::QueueShow` 0x007647E0,
    /// `QueueHide` 0x00764800).
    fn update_one(id: u32, f: &mut Floaty, dt: f32, scene: &impl Scene, batch: &mut Batch) {
        if f.kind == Kind::Offscreen {
            if f.age(dt) {
                return;
            }
            let Some((kind, shows, (x, y))) = scene.arrow(f.owner) else {
                return;
            };
            if !shows {
                if f.shown {
                    f.shown = false;
                    batch.hide_ids.push(id);
                }
                return;
            }
            if !f.shown {
                f.shown = true;
                batch.show_ids.push(id);
            }
            if (x, y) != f.arrow {
                f.arrow = (x, y);
                batch.offscreen_ids.push(id);
                batch.offscreen_types.push(kind);
                batch.offscreen_xs.push(x);
                batch.offscreen_ys.push(y);
            }
            return;
        }
        f.dirty = false;
        if f.age(dt) {
            return;
        }
        let at = f.fixed.or_else(|| scene.place(f.owner));
        // `WorldToStage`, called at 0x007648F9: its flag says whether the place is in front, and only then is the floaty shown.
        let on = at.and_then(|at| scene.world_to_stage(at).map(|s| (at, s)));
        if let Some((at, (x, y, _))) = on.filter(|&(_, (_, _, front))| front).filter(|_| scene.mode_shows()) {
            if !f.shown {
                f.shown = true;
                batch.show_ids.push(id);
            }
            let stage = (x, y, scene.distance(at));
            if stage != f.stage {
                f.stage = stage;
                f.dirty = true;
            }
        } else if f.shown {
            f.shown = false;
            batch.hide_ids.push(id);
        }
        // `ActionBarFloaty::Update` (0x00764B20) after the base's: an owner that is gone neither sends nor is remembered.
        if f.kind == Kind::ActionBar
            && let Some(progress) = scene.progress(f.owner)
            && let Some((value, held)) = f.bar.update(&progress)
        {
            batch.bars.push((id, value, held));
        }
        if f.kind == Kind::Stats {
            let s = scene.stats(f.owner);
            let numbers = [s.flags, s.current, s.total, s.rank];
            if numbers != f.sent {
                f.sent = numbers;
                batch.stats_ids.push(id);
                batch.stats_flags.push(s.flags);
                batch.stats_names.push(s.name);
                batch.stats_current.push(s.current);
                batch.stats_total.push(s.total);
                batch.stats_ranks.push(s.rank);
            }
        }
    }

    /// The layer's update (0x0063E5B0), once a frame while its movie plays: each owner's messages counted, every floaty but
    /// those made this frame updated in ascending ids, the expired removed, a place sent where it is dirty or its stack
    /// offset changed (the count read before it is taken down: the oldest of N gets N, the newest 1); then the frame's lists,
    /// handed over and emptied.
    pub(crate) fn pass(&mut self, dt: f32, scene: &impl Scene) -> Batch {
        let mut per_owner: HashMap<u32, i32> = HashMap::new();
        for f in self.floaties.values().filter(|f| f.kind == Kind::Message) {
            *per_owner.entry(f.owner).or_default() += 1;
        }
        let created = std::mem::take(&mut self.batch.create_ids);
        let ids: Vec<u32> = self.floaties.keys().copied().collect();
        let mut expired = Vec::new();
        for id in ids {
            if created.contains(&id) {
                continue;
            }
            let Some(f) = self.floaties.get_mut(&id) else { continue };
            if !f.expired {
                Self::update_one(id, f, dt, scene, &mut self.batch);
            }
            let message = f.kind == Kind::Message;
            if f.expired {
                if message {
                    *per_owner.entry(f.owner).or_default() -= 1;
                }
                expired.push(id);
                continue;
            }
            let offset = if message {
                per_owner.get(&f.owner).copied().unwrap_or(0)
            } else {
                0
            };
            if f.dirty || offset != f.offset {
                let (x, y, depth) = f.stage;
                let b = &mut self.batch;
                b.update_ids.push(id);
                b.update_values
                    .extend([x, y, depth, distance_scale(depth), near_alpha(depth)]);
                b.update_offsets.push(offset);
            }
            f.offset = offset;
            if message {
                *per_owner.entry(f.owner).or_default() -= 1;
            }
        }
        self.batch.create_ids = created;
        for id in expired {
            self.remove_floaty(id);
        }
        std::mem::take(&mut self.batch)
    }
}

/// Where the line from `from` to `to` first crosses one of the view's side planes, nearest `from` (0x006960C0: each plane's
/// `Plane::IntersectSegment` 0x004D4300, the hit kept nearest by `DistanceSquared`); none where it crosses none. A plane
/// is a normal and a distance: n.p + d = 0.
pub(crate) fn edge_crossing(from: Vec3, to: Vec3, planes: &[(Vec3, f32)]) -> Option<Vec3> {
    let along = to - from;
    planes
        .iter()
        .filter_map(|&(n, d)| {
            let towards = n.dot(along);
            if towards.abs() < 1e-9 {
                return None;
            }
            let t = -(n.dot(from) + d) / towards;
            (0.0..=1.0).contains(&t).then(|| from + along * t)
        })
        .min_by(|a, b| a.distance_squared(from).total_cmp(&b.distance_squared(from)))
}

/// The object `SetHighlighted` (+0x42D) has been given 1: the cursor object (`UpdateHighlightedObject` 0x0070D6E0).
fn highlighted_object(under: crate::input::controls::UnderCursor) -> Option<u32> {
    match under {
        crate::input::controls::UnderCursor::Object(id) => Some(id),
        _ => None,
    }
}

/// The point the arrow's line starts from (0x006960C0): the explore controller's pivot (`GetFocus` + `GetPivotOffset`), or
/// without a controller the point a metre ahead of the eye.
fn indicator_from(pivot: Option<Vec3>, ahead: Vec3) -> Vec3 {
    pivot.unwrap_or(ahead)
}

/// The plane through three points, its normal toward the side `inside` lies on.
fn plane(a: Vec3, b: Vec3, c: Vec3, inside: Vec3) -> (Vec3, f32) {
    let n = (b - a).cross(c - a).normalize_or_zero();
    let (n, d) = (n, -n.dot(a));
    if n.dot(inside) + d < 0.0 { (-n, -d) } else { (n, d) }
}

/// The frame's camera, in Bevy's space: the eye, its look, the view's four side planes, the picture's size in pixels.
struct View {
    camera: Camera,
    eye: GlobalTransform,
    planes: Vec<(Vec3, f32)>,
    size: Vec2,
    /// The back buffer's size, the window's: what `WorldToStage` divides a pixel by (`GUIManager::GetScreenRect`
    /// 0x00522BB0, called at 0x0063C115), not the camera's viewport, which a pillarbox narrows.
    back_buffer: Vec2,
    /// The game's axes to Bevy's (the level's root).
    level: bevy::math::Affine3A,
    /// The stage's size the movie told (`GUI.UpdateFloatyLayerStageSize`), which places are scaled to (0x0063C0FD).
    stage: Option<(f32, f32)>,
    /// The explore controller's pivot in the game's space: its focus (slot 0x30, `GetFocus` 0x0076EC30) and its pivot offset (slot
    /// 0x34, `GetPivotOffset` 0x0076F640) summed, the point `GetOffscreenIndicatorPosition` draws its line from (0x006960C0).
    /// None with the level viewer's free camera, which has no controller.
    pivot: Option<Vec3>,
}

impl View {
    fn bevy(&self, game: Vec3) -> Vec3 {
        self.level.transform_point3(game)
    }

    /// The camera's projection ([`crate::camera::projection::project_to_screen`]) of a point in Bevy's space.
    fn pixel(&self, at: Vec3) -> Option<(Vec2, bool)> {
        crate::camera::projection::project_to_screen(&self.camera, &self.eye, self.size, at) // CALL 0x0063C0FB
    }

    /// `IsObjectOnScreen` (0x007C4D20) of a game place, no offset or margins.
    fn on_screen(&self, game: Vec3) -> bool {
        crate::camera::projection::is_object_on_screen(&self.camera, &self.eye, self.size, self.bevy(game), [0.0; 2])
    }

    /// `GetOffscreenIndicatorPosition` (0x006960C0): the place projected, or, where the line to it from a point ahead of
    /// the pivot crosses a side of the view, that crossing projected. The point is the explore controller's slots 0x30 and 0x34
    /// summed (0x006960C0 at its `Camera` reads: `GetFocus` and `GetPivotOffset`), [`View::pivot`]; with the free camera, which
    /// has none, a metre along the look. (The running game's arrow: x 1681.3 against 1681, a thug behind the camera at 1.75 m.)
    fn get_offscreen_indicator_position(&self, game: Vec3) -> (i32, i32) {
        let at = self.bevy(game);
        let from = indicator_from(
            self.pivot.map(|p| self.bevy(p)),
            self.eye.translation() + *self.eye.forward(),
        );
        let point = edge_crossing(from, at, &self.planes).unwrap_or(at);
        self.pixel(point).map_or((0, 0), |(p, _)| (p.x as i32, p.y as i32))
    }
}

/// The world as the floaties read it this frame.
struct Frame<'a> {
    w: &'a paragon_core::World,
    view: &'a View,
    mode: GameMode,
    tactical: bool,
    members: Vec<u32>,
    area: Option<u32>,
    /// This frame's stats floaties' names, by owner.
    names: HashMap<u32, String>,
    install: &'a daolib_sys::Index,
    /// The apr_base heights read, by appearance and whether a woman's.
    heights: &'a std::cell::RefCell<HashMap<(i32, bool), Option<f32>>>,
    /// The area is a level of rooms (`CCArea::IsCurrentAreaRoomLevel`, the layout's +0x7C == 2: the camera controller's +0x9D).
    room_level: bool,
    /// Where the rooms of the objects are cast ([`crate::movement::ground::Ground::room_of`]).
    ground: Option<&'a crate::movement::ground::Ground>,
}

/// A creature's height as slot 0x1B0 gives it (`CCCreature::GetHeight` 0x006A1A30 returns the appearance's +0x64 while it has an
/// appearance object): the apr_base cell `CAppearance::SizeFromAprBase` (0x00748A40) passed to `SetHeight` (0x007484E0), a found
/// 0 too (`CRules::GetFloat` leaves the preset only for a missing cell), else the preset [`APPEARANCE_HEIGHT`]. The node `head`
/// of that function (its 1.75 default at 0x00B0F44C) is for a creature with no appearance object, which a creature in the world
/// always has.
fn creature_height(cell: Option<f32>) -> f32 {
    cell.unwrap_or(APPEARANCE_HEIGHT)
}

impl Frame<'_> {
    /// `CCPlaceable::IsWithinCameraRange` (0x0074CA20)'s last test, after its two distances: outside a room-level area
    /// (`IsCurrentAreaRoomLevel`, 0x0074CA48) true; in one, false with no party (`GetParty`), else `CCParty::IsObjectInMemberRoom`
    /// (0x00637460): the placeable's room is among the rooms the active members stand in (`GatherMemberRooms` 0x00635FD0).
    /// Only the placeable's own room (+0x150) is tested; the exe's other test, through the rooms (+0x6A8, +0x6AC) of the object its
    /// slot 0x24 answers, is not ported.
    fn is_within_camera_range(&self, placeable: u32) -> bool {
        if !self.room_level {
            return true;
        }
        if self.members.is_empty() {
            return false;
        }
        let Some(ground) = self.ground else { return false };
        let room = |id: u32| ground.room_of(self.w, id).filter(|r| *r != -1);
        let Some(mine) = room(placeable) else { return false };
        self.members.iter().any(|&m| room(m) == Some(mine))
    }

    /// Slot 0x1B0 with 0 (`CCCreature` 0x006A1A30): the appearance object's +0x64 (+0x7B0), its apr_base row's Height,
    /// Height_F for a woman (`CAppearance::SizeFromAprBase` 0x00748A40). Measured in the running game from the message
    /// clips' places and the arrow's: an elf woman 1.55, a human man 1.75, an ogre 3.03 (`SetHeight` 0x007484E0 is the only writer
    /// of +0x64 but the copy 0x0074A610, and `SizeFromAprBase` its only other source). Without a row, 1.8. A placeable's is its +0x6C8 (`CCPlaceable::GetHeight` 0x00750F80), the top height its
    /// model loaded with (`paragon_core::get_height`: placeable_types' Height; a type with none reads 0, the model's bounding
    /// box not being at hand here).
    fn height(&self, o: &paragon_core::Object) -> f32 {
        if o.kind != ObjectType::Creature {
            let data = crate::scripting::install_data::InstallData::new(self.install, None);
            return paragon_core::get_height(self.w, Some(&data), o.id, true);
        }
        let female = o.state.get("gender").copied() == Some(2);
        let row = *self
            .heights
            .borrow_mut()
            .entry((o.appearance, female))
            .or_insert_with(|| {
                let column = if female { "Height_F" } else { "Height" };
                self.install
                    .table_number("apr_base.gda", o.appearance, column)
                    .ok()
                    // 0x00748AAA: a found cell is stored as it is, even 0; only a missing one falls back.
                    .map(|h| h as f32)
            });
        creature_height(row)
    }

    /// The object's visible byte (+0x1AC, which `CCObject::SetVisible` 0x0069A950 writes at 0x0069A985 and `UpdatePlotMarker`
    /// 0x006979A0 tests first), in the controlled creature's area (the area whose objects the explore update walks).
    fn in_world(&self, o: &paragon_core::Object) -> bool {
        o.scene.shown() && Some(o.area) == self.area
    }

    fn raised(&self, owner: u32) -> Option<Vec3> {
        let o = self.w.get(owner)?;
        self.in_world(o)
            .then(|| Vec3::from_array(o.position) + Vec3::Z * (self.height(o) + ABOVE))
    }

    /// The creature's cached IsHostile (+0x4E8): hostile to the party's group (`OnGroupChanged` 0x006B8250 sets it from the party's
    /// group, party+0x1E4, and the creature's; `QueuePerceivedOfGroup` 0x006B8470's tail from `IsCreatureHostileToGroup`).
    fn hostile(&self, id: u32) -> bool {
        !self.members.contains(&id) && paragon_core::hostile_to_group(self.w, paragon_core::PARTY_GROUP, id)
    }

    fn eye(&self) -> Vec3 {
        self.view.level.inverse().transform_point3(self.view.eye.translation())
    }
}

impl Scene for Frame<'_> {
    fn place(&self, owner: u32) -> Option<Vec3> {
        self.raised(owner)
    }

    fn world_to_stage(&self, at: Vec3) -> Option<(f32, f32, bool)> {
        let (px, on) = self.view.pixel(self.view.bevy(at))?;
        // 0x0063C115: x and y are divided by the GUIManager's screen rect (the back buffer) and multiplied by the
        // stage's size, in front or not.
        let (sx, sy) = match self.view.stage {
            Some((w, h)) if w > 0.0 && h > 0.0 => (w / self.view.back_buffer.x, h / self.view.back_buffer.y),
            _ => (1.0, 1.0),
        };
        // The pixel over the back buffer's size (0x0063C11C, 0x0063C127), times the stage's (0x0063C120, 0x0063C12E);
        // the on-screen flag goes back with it (0x0063C115).
        Some((px.x * sx, px.y * sy, on))
    }

    fn distance(&self, at: Vec3) -> f32 {
        self.view.bevy(at).distance(self.view.eye.translation())
    }

    fn mode_shows(&self) -> bool {
        matches!(self.mode, GameMode::Explore | GameMode::Combat | GameMode::PartyPicker)
    }

    fn stats(&self, owner: u32) -> Stats {
        let name = self.names.get(&owner).cloned().unwrap_or_default();
        let creature = self.w.get(owner).is_some_and(|o| o.kind == ObjectType::Creature);
        let class_has_mana = creature && {
            let data = crate::scripting::install_data::InstallData::new(self.install, None);
            paragon_core::floaty_stats::class_has_mana(self.w, Some(&data), owner)
        };
        let n = paragon_core::floaty_stats::stats_floaty_numbers(
            self.w,
            owner,
            self.members.contains(&owner),
            class_has_mana,
        );
        Stats {
            flags: n.flags,
            name,
            current: n.current,
            total: n.total,
            rank: n.rank,
        }
    }

    fn progress(&self, owner: u32) -> Option<SubActionProgress> {
        self.w.get(owner).map(|o| o.progress)
    }

    fn arrow(&self, owner: u32) -> Option<(i32, bool, (i32, i32))> {
        let o = self.w.get(owner).filter(|o| o.kind == ObjectType::Creature)?;
        let (kind, shows) = creature_arrow(o, self.area, self.members.contains(&owner), self.mode, self.tactical);
        // The owner's place raised by its height (0x00696152; the fit to the running game's arrow says the same).
        let at = Vec3::from_array(o.position) + Vec3::Z * self.height(o);
        Some((kind, shows, self.view.get_offscreen_indicator_position(at)))
    }
}

/// `OffscreenIndicatorFloaty::Update` (0x00765210): a creature owner's arrow type and whether it shows, by
/// [`arrow_kind_and_shows`]. No visible byte (+0x1AC) is read from 0x00765255 to 0x007652E6, nor in
/// `GetOffscreenIndicatorPosition` (0x006960C0): a hidden creature's arrow shows by the same rules. Only an owner in the
/// controlled creature's area, the one whose objects the exe has, shows.
fn creature_arrow(
    o: &paragon_core::Object,
    area: Option<u32>,
    party: bool,
    mode: GameMode,
    tactical: bool,
) -> (i32, bool) {
    let (kind, shows) = arrow_kind_and_shows(party, mode, tactical);
    (kind, shows && Some(o.area) == area)
}

/// `OffscreenIndicatorFloaty::Update` (0x00765210): the arrow's type is 0 for a creature in the party (its in-party byte,
/// 0x00765290), 1 for any other.
const ARROW_PARTY: i32 = 0;
/// 0x007652DE.
const ARROW_OTHER: i32 = 1;

/// `OffscreenIndicatorFloaty::Update` (0x00765210, 0x00765283-0x007652E6): a creature's arrow's type, and whether it shows.
/// It shows only in combat (`GetGameMode` 1), and a party member's only with the tactical camera too (the explore
/// controller's slot 0x3C, 0x0076EF50: its +0x90).
fn arrow_kind_and_shows(party: bool, mode: GameMode, tactical: bool) -> (i32, bool) {
    let combat = mode == GameMode::Combat;
    if party {
        (ARROW_PARTY, combat && tactical)
    } else {
        (ARROW_OTHER, combat)
    }
}

/// The frame's floaties made, before the movies are driven (gui.rs `drive` gives the movie the lists).
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct FloatyUpdate;

/// The movie is played: the layer and its makers run.
pub(crate) struct FloatyPlugin;

impl Plugin for FloatyPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<FloatyLayer>()
            .insert_resource(crate::ui::FloatyLayerPlayed)
            .add_systems(Update, update.in_set(FloatyUpdate));
    }
}

/// The options the floaties read: the damage numbers' (ClientOptions +0xD8, +0xE8), PlotAssist (+0xA8) and the subtitles
/// (+0x78).
struct Choices {
    party_numbers: bool,
    hostile_numbers: bool,
    plot_assist: bool,
    subtitles: i32,
}

/// The templates' names the stats floaties have read, by file (an object's name, else its tag: 0x00764E81, 0x00765025).
#[derive(Default)]
struct Names {
    templates: HashMap<String, String>,
    heights: std::cell::RefCell<HashMap<(i32, bool), Option<f32>>>,
}

/// The frame's floaties: the scripts' requests, the markers, the barks, then the layer's pass and its lists to the tree for
/// the movie (gui.rs `drive`).
#[allow(clippy::too_many_arguments)]
fn update(
    time: Res<Time>,
    mut layer: ResMut<FloatyLayer>,
    mut world: ResMut<ScriptWorld>,
    tree: Res<SharedTree>,
    install: Res<Install>,
    talks: Res<Talks>,
    glow: Res<ObjectGlow>,
    under: Res<crate::input::controls::UnderCursor>,
    game_camera: Res<crate::camera::GameCamera>,
    cameras: Query<(&Camera, &GlobalTransform), With<PathCamera>>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    roots: Query<&GlobalTransform, With<LevelRoot>>,
    barks: Query<(Entity, &crate::conversation::dialogue::Bark, &Text)>,
    cutoff: Res<crate::camera::cutoff::Cutoff>,
    ground: Option<Res<crate::movement::ground::Ground>>,
    mut names: Local<Names>,
) {
    // `UpdateGUI` 0x005D5460 runs no floaty pass in the loading mode: the requests wait, nothing is made, removed or batched.
    if !world.0.interface.game_mode.floaty_layer_updates() {
        return;
    }
    let (ready, stage, options, scene_up) = {
        let t = tree.0.lock().unwrap();
        let on = |key: &str| t.options.get(&["GameOptions", key]).as_deref() != Some("0");
        let options = Choices {
            party_numbers: on("ShowPartyDamageNumbers"),
            hostile_numbers: on("ShowHostileDamageNumbers"),
            plot_assist: on("PlotAssist"),
            subtitles: t.options.subtitles(),
        };
        (
            t.floaty_ready,
            t.floaty_stage,
            options,
            crate::ui::gui::screen_open("floatylayer", &t),
        )
    };
    let Some((camera, eye)) = cameras.iter().find(|(c, _)| c.is_active) else {
        return;
    };
    let Some(size) = camera.physical_viewport_size() else {
        return;
    };
    let requests = std::mem::take(&mut world.0.interface.floaties);
    let size = size.as_vec2();
    // Without a window the viewport is the back buffer.
    let back_buffer = windows.single().map_or(size, |w| {
        Vec2::new(w.physical_width() as f32, w.physical_height() as f32)
    });
    let level = roots.single().map_or(bevy::math::Affine3A::IDENTITY, |r| r.affine());
    // The view's four sides: through the eye and the picture's corners (0x006961D6-0x006963F7).
    let corners: Vec<Vec3> = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
        .iter()
        .filter_map(|&(x, y)| camera.ndc_to_world(eye, Vec3::new(x, y, 0.5)))
        .collect();
    let inside = eye.translation() + *eye.forward() * 10.0;
    let planes = if corners.len() == 4 {
        (0..4)
            .map(|i| plane(eye.translation(), corners[i], corners[(i + 1) % 4], inside))
            .collect()
    } else {
        Vec::new()
    };
    let view = View {
        camera: camera.clone(),
        eye: *eye,
        planes,
        size,
        back_buffer,
        level,
        stage,
        // The controller's focus and pivot offset, slots 0x30 and 0x34, called at 0x006961F0 and 0x006961E0.
        pivot: game_camera
            .eye_and_focus()
            .map(|(_, focus)| focus + Vec3::Z * game_camera.get_pivot_offset()), // 0x006961E0
    };
    let names = &mut *names;
    let w = &world.0;
    let controlled = paragon_core::controlled(w);
    let members = paragon_core::party_members(w);
    let area = w.get(controlled).or_else(|| w.get(w.hero())).map(|o| o.area);
    let mut frame = Frame {
        w,
        view: &view,
        mode: w.interface.game_mode,
        tactical: game_camera.is_tactical_view(),
        members,
        area,
        names: HashMap::new(),
        install: &install.0,
        heights: &names.heights,
        room_level: cutoff.rooms(),
        ground: ground.as_deref(),
    };
    // The layer's scene shown (`ShowScene(0x2F)` by `ShowHud` 0x00606CA0, or its open): its `OnShow` (0x00725200).
    if scene_up && !layer.scene_up {
        layer.on_show(frame.w, frame.area, |o, id| frame.plot_icon(o, id, options.plot_assist));
    }
    layer.scene_up = scene_up;
    requests_taken(&mut layer, &frame, &options, requests);
    // +0x42D: `UpdateHighlightedObject` (0x0070D6E0, from the explore update at 0x00713071) gives `SetHighlighted` (slot 0x1AC) 1 on
    // the cursor object (+0xCC), 0 on the one before.
    let highlighted = highlighted_object(*under); // called at 0x00713071
    // The explore update gives every object's marker its call, `UpdateInteractionMarkers` 0x0070D340 at 0x007130EC.
    markers(&mut layer, &frame, &glow, highlighted, &options); // 0x0070D340 at 0x007130EC
    bark_lines(&mut layer, &frame, &options, &barks);
    if !ready {
        return;
    }
    // Each stats floaty's name, read at each update (0x00764E81) though sent only with a changed number (0x00765041).
    for &owner in layer.stats.keys() {
        if let Some(o) = w.get(owner) {
            let name = crate::ui::map::object_name(w, o, &install.0, &talks, &mut names.templates);
            frame
                .names
                .insert(owner, paragon_core::floaty_stats::stats_floaty_name(name, &o.tag));
        }
    }
    let batch = layer.pass(time.delta_secs(), &frame);
    if !batch.is_empty() {
        tree.0.lock().unwrap().floaty.append(batch);
    }
}

/// The scripts' requests, as their handlers take them.
///
/// - A message (`DisplayFloatyMessage` 0x00662180): only for an object in the world within 50 m (2-D) of the area's
///   floaty point (`IsObjectInFloatyRange` 0x007C4AE0). A creature's (0x006A73E0) hit or critical hit only for a party
///   member with ShowPartyDamageNumbers or a hostile with ShowHostileDamageNumbers; a placeable's (0x0074BE30) always a
///   description; anything else has no handler.
/// - An icon (`ShowFloatyIcon`), the status line.
/// - A damage signal (0x00662310): the target in the party, the damager hostile, the target on screen and the damager
///   not: the damager's arrow.
fn requests_taken(layer: &mut FloatyLayer, f: &Frame, options: &Choices, requests: Vec<FloatyRequest>) {
    for r in requests {
        match r {
            FloatyRequest::Message {
                object,
                text,
                style,
                colour,
                duration,
            } => {
                let Some(o) = f.w.get(object) else { continue };
                // `DisplayFloatyMessage` (0x00662180) asks `IsObjectNearCameraFocus` (0x007C4AE0): the object's visible byte (+0x1AC), a
                // creature's +0xCFC (0x007C4B14) and its 2-D range from the area layout's point (0x007C4B2F), which core holds.
                if !paragon_core::floaty_stats::is_object_near_camera_focus(f.w, object) {
                    continue;
                }
                let style = match o.kind {
                    ObjectType::Creature => {
                        let party = f.members.contains(&object);
                        let damage = matches!(style, STYLE_HIT | STYLE_CRITICAL);
                        if damage && !(party && options.party_numbers || f.hostile(object) && options.hostile_numbers) {
                            continue;
                        }
                        style
                    }
                    ObjectType::Placeable => STYLE_DESCRIPTION,
                    _ => continue,
                };
                let id = layer.add_message_floaty(object, &text, style, colour, duration, f.raised(object));
                debug!("floaty message {text:?} style {style} on {object}: {id:?}");
            }
            FloatyRequest::Icon { creature, icon } => layer.show_floaty_icon(creature, &icon),
            FloatyRequest::Status { text, colour } => layer.batch.status.push((text, colour)),
            FloatyRequest::Damage { damager, target } => {
                let (Some(d), Some(t)) = (f.w.get(damager), f.w.get(target)) else {
                    continue;
                };
                if f.members.contains(&target)
                    && f.hostile(damager)
                    && f.view.on_screen(Vec3::from_array(t.position))
                    && !f.view.on_screen(Vec3::from_array(d.position))
                {
                    layer.signal_damage(damager, paragon_core::is_hostile(f.w, damager));
                }
            }
        }
    }
}

/// The markers, as the explore mode's update gives every object of the area its slot 106 each frame (0x0070D340, with
/// `HighlightObjects` held), the party's arrows as members join and leave, and the plot icons.
///
/// - A creature's stats floaty (0x006A52C0, [`paragon_core::floaty_stats`]) while Tab is held, the pointer is over it or the whole selection attacks it (the
///   party's target, +0xA10, 0x00712700), and it is active, alive, interactive or in the party, able to glow
///   (0x006AD200), in the world, within 60 m of the camera and in floaty range.
/// - A placeable's (0x0074CA80) while Tab is held or the pointer is over it, and it can glow, is interactive and active, in
///   the world, within 60 m and 50 m of the camera (0x0074CA20).
/// - Each party member's arrow (0x00637793, 0x0063793D).
/// - A plot icon (0x006979A0) for an object in the world, with PlotAssist on, not in the party: `PlotDestination` for a
///   destination, else `PlotGiver` for a giver, else none ([`plot_icon`]); given again where it changes, and to all as the
///   area does and as the layer is shown ([`FloatyLayer::on_show`] 0x00725200).
fn markers(layer: &mut FloatyLayer, f: &Frame, glow: &ObjectGlow, highlighted: Option<u32>, options: &Choices) {
    let w = f.w;
    // Gone, or out of the world: its floaties go (`~CCObject`).
    let owners: Vec<u32> = layer.floaties.values().map(|x| x.owner).collect();
    for owner in owners {
        if !w.get(owner).is_some_and(|o| f.in_world(o)) {
            layer.remove_owner(owner);
        }
    }
    let explore = w.interface.game_mode.is_explore_or_combat();
    // The party's common attack target (`UpdateSelectedTargetMarker` 0x00712700): the selection without the members the 0x80
    // effects flag bars, a dead member's counting as none.
    let data = crate::scripting::install_data::InstallData::new(f.install, None);
    let target = paragon_core::common_attack_target(w, Some(&data));
    let eye = f.eye();
    let plot_assist = options.plot_assist;
    if layer.plot_area != f.area {
        layer.plot_area = f.area;
        layer.plot.clear();
    }
    for id in w.ids() {
        let Some(o) = w.get(id) else { continue };
        if !matches!(o.kind, ObjectType::Creature | ObjectType::Placeable) || Some(o.area) != f.area {
            continue;
        }
        let in_world = f.in_world(o);
        let to_camera = Vec3::from_array(o.position).distance(eye);
        let interactive = o.state.get("interactive").copied().unwrap_or(1) != 0;
        let lit = glow.key || highlighted == Some(id);
        if explore {
            let stats = match o.kind {
                ObjectType::Creature => {
                    // `CCCreature::UpdateInteractionMarker` (0x006A52C0): its tests, which core holds.
                    let party = f.members.contains(&id);
                    paragon_core::floaty_stats::creature_stats_floaty(paragon_core::floaty_stats::StatsInputs {
                        target: target == Some(id),     // +0xA10, 0x006A52CA
                        hover: highlighted == Some(id), // +0x42D, 0x006A52D3
                        force: glow.key, // the highlight key's `IsDown`, the call's argument (0x0070D340), 0x006A52DA
                        active: o.is_active(), // slot 0x6C and +0x421, 0x006A52EE
                        alive: !w.creature_dead(id), // slot 0x1D0, 0x006A530D
                        interactive,
                        stealthed: o.state.get("stealth").copied().unwrap_or(0) != 0, // +0x7F0 of 0x006BA810
                        in_party: party,
                        can_glow: crate::render::glow::creature_can_glow(w, f.install, id), // slot 0x19C, 0x006A532D
                        in_world,
                        camera_range: to_camera <= CAMERA_RANGE, // `CCObject::IsWithinCameraRange` 0x00694DF0, in slot 0x1A0
                        party_present: !f.members.is_empty(),    // `CCCreature::GetParty` 0x006A2CC0
                        seen_by_party: o.creature.seen_by_party, // +0xB80, 0x006A3E9B
                        // CALL `IsObjectNearCameraFocus` (0x007C4AE0) at 0x006A5362.
                        near_focus: paragon_core::floaty_stats::is_object_near_camera_focus(w, id),
                    })
                }
                _ => {
                    lit && interactive
                        // BaseType (+0x638) is not 1, a door (0x0074CAB6).
                        && !is_door(o.state.get("base_type").copied())
                        && o.is_active()
                        && in_world
                        && to_camera <= CAMERA_RANGE
                        && to_camera <= PLACEABLE_RANGE
                        && f.is_within_camera_range(id) // 0x0074CA48
                }
            };
            layer.set_stats_floaty(id, stats);
        }
        // The action bar, past the stats part whatever its answer (0x006A5374).
        if o.kind == ObjectType::Creature && explore && wants_action_bar(&o.progress) {
            layer.ensure_bar(id);
        }
        // The plot icon.
        let icon = f.plot_icon(o, id, plot_assist);
        if layer.plot.get(&id).map(String::as_str) != Some(icon) {
            if !(icon.is_empty() && !layer.plot.contains_key(&id)) {
                layer.show_floaty_icon(id, icon);
            }
            layer.plot.insert(id, icon.to_owned());
        }
    }
    let joined: Vec<u32> = f.members.clone();
    let left: Vec<u32> = layer.arrows.keys().copied().filter(|m| !joined.contains(m)).collect();
    for m in left {
        layer.set_offscreen_indicator_floaty(m, false);
    }
    for m in joined {
        layer.set_offscreen_indicator_floaty(m, true);
    }
}

/// The icon `CCObject::UpdatePlotMarker` (0x006979A0) gives an object: none unless it is in the world (+0x1AC, 0x006979E0),
/// PlotAssist is on (0x00697A05) and it is not in the party (0x00697A2C); then `PlotDestination` for a destination (+0x259,
/// 0x00697A2E), else `PlotGiver` for a giver (+0x25A, 0x00697A3D).
fn plot_icon(in_world: bool, plot_assist: bool, in_party: bool, destination: bool, giver: bool) -> &'static str {
    if !(in_world && plot_assist && !in_party) {
        ""
    } else if destination {
        "PlotDestination"
    } else if giver {
        "PlotGiver"
    } else {
        ""
    }
}

impl Frame<'_> {
    /// [`plot_icon`] of an object as this frame has it: a destination by its tag in the journal's plot destinations, a giver
    /// by its `plot_giver`.
    fn plot_icon(&self, o: &paragon_core::Object, id: u32, plot_assist: bool) -> &'static str {
        let destination = self
            .w
            .interface
            .plot_destinations
            .iter()
            .any(|(tag, _)| tag.eq_ignore_ascii_case(&o.tag));
        let giver = o.state.get("plot_giver").copied().unwrap_or(0) != 0;
        plot_icon(
            self.in_world(o),
            plot_assist,
            self.members.contains(&id),
            destination,
            giver,
        )
    }
}

impl FloatyLayer {
    /// `GUI::GUIFloatyLayer::OnShow` (0x00725200): as the layer's scene is shown, every object of the controlled creature's
    /// area (its list +0x690, `GetControlledCreatureArea` 0x005D6B30) is given its plot marker again (slot 0x18C,
    /// `UpdatePlotMarker` 0x006979A0 into `ShowFloatyIcon`): its icon removed and, where `icon` gives it one, made anew. The
    /// objects are the creatures and placeables of the area, the ones [`markers`] gives icons.
    fn on_show(
        &mut self,
        w: &paragon_core::World,
        area: Option<u32>,
        icon: impl Fn(&paragon_core::Object, u32) -> &'static str,
    ) {
        for id in w.ids() {
            let Some(o) = w.get(id) else { continue };
            if !matches!(o.kind, ObjectType::Creature | ObjectType::Placeable) || Some(o.area) != area {
                continue;
            }
            let icon = icon(o, id);
            self.show_floaty_icon(id, icon);
            self.plot.insert(id, icon.to_owned());
        }
        self.plot_area = area;
    }
}

/// The barks' lines (`CAmbientDialogManager::PlayLine` 0x006FE4A0): each line its speaker's white ambient message, the line
/// before it removed; a voiced line's only with the subtitles above 1; removed as the bark ends (`EndEntry` 0x006FF020).
fn bark_lines(
    layer: &mut FloatyLayer,
    f: &Frame,
    options: &Choices,
    barks: &Query<(Entity, &crate::conversation::dialogue::Bark, &Text)>,
) {
    let gone: Vec<Entity> = layer.barks.keys().copied().filter(|e| !barks.contains(*e)).collect();
    for e in gone {
        if let Some((_, Some(id))) = layer.barks.remove(&e) {
            layer.remove_floaty(id);
        }
    }
    for (entity, bark, text) in barks {
        let line = bark.line();
        if layer.barks.get(&entity).is_some_and(|(l, _)| *l == line) {
            continue;
        }
        if let Some((_, Some(old))) = layer.barks.remove(&entity) {
            layer.remove_floaty(old);
        }
        let shown = !bark.voiced() || options.subtitles > 1;
        let id = shown
            .then(|| {
                let speaker = bark.speaker();
                layer.add_message_floaty(speaker, &text.0, STYLE_AMBIENT, WHITE, 0.0, f.raised(speaker))
            })
            .flatten();
        layer.barks.insert(entity, (line, id));
    }
}

/// `GUI.UpdateFloatyLayerStageSize <width> <height>`, the movie's own message (FloatyLayer.as `StartScene`, its layout's
/// update): the stage the layer's places are scaled to (`HandleMessage_UpdateFloatyLayerStageSizeMessage` 0x00606840).
pub(crate) fn stage_size(tree: &mut crate::ui::tree::Tree, message: &str) {
    let mut p = message.split_whitespace();
    if p.next() != Some("GUI.UpdateFloatyLayerStageSize") {
        return;
    }
    let (Some(w), Some(h)) = (
        p.next().and_then(|v| v.parse::<f32>().ok()),
        p.next().and_then(|v| v.parse::<f32>().ok()),
    ) else {
        return;
    };
    tree.floaty_stage = Some((w, h));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scene: every owner at its id's x on a 1000-pixel line, 10 m away, on screen, alive.
    struct Still {
        shows: bool,
    }

    impl Scene for Still {
        fn place(&self, owner: u32) -> Option<Vec3> {
            Some(Vec3::new(owner as f32, 0.0, 0.0))
        }
        fn world_to_stage(&self, at: Vec3) -> Option<(f32, f32, bool)> {
            Some((at.x * 100.0, 50.0, self.shows))
        }
        fn distance(&self, _at: Vec3) -> f32 {
            10.0
        }
        fn mode_shows(&self) -> bool {
            true
        }
        fn stats(&self, _owner: u32) -> Stats {
            Stats {
                flags: 3,
                name: "Genlock".into(),
                current: 40,
                total: 50,
                rank: 2,
            }
        }
        fn arrow(&self, _owner: u32) -> Option<(i32, bool, (i32, i32))> {
            Some((1, true, (-5, 300)))
        }
        fn progress(&self, _owner: u32) -> Option<SubActionProgress> {
            Some(SubActionProgress {
                kind: 7,
                value: 0.5,
                held: false,
            })
        }
    }

    /// A scene whose owners' stats are what the test sets, the rest as [`Still`]'s.
    struct Plate {
        still: Still,
        stats: std::cell::RefCell<Stats>,
    }

    impl Plate {
        fn new(shows: bool) -> Self {
            Self {
                still: Still { shows },
                stats: std::cell::RefCell::new(Stats {
                    flags: 1,
                    name: "Ser Gilmore".into(),
                    current: 30,
                    total: 60,
                    rank: 1,
                }),
            }
        }
        fn set(&self, f: impl FnOnce(&mut Stats)) {
            f(&mut self.stats.borrow_mut());
        }
    }

    impl Scene for Plate {
        fn place(&self, owner: u32) -> Option<Vec3> {
            self.still.place(owner)
        }
        fn world_to_stage(&self, at: Vec3) -> Option<(f32, f32, bool)> {
            self.still.world_to_stage(at)
        }
        fn distance(&self, at: Vec3) -> f32 {
            self.still.distance(at)
        }
        fn mode_shows(&self) -> bool {
            true
        }
        fn stats(&self, _owner: u32) -> Stats {
            self.stats.borrow().clone()
        }
        fn arrow(&self, owner: u32) -> Option<(i32, bool, (i32, i32))> {
            self.still.arrow(owner)
        }
        fn progress(&self, owner: u32) -> Option<SubActionProgress> {
            self.still.progress(owner)
        }
    }

    /// A stats plate for owner 4, past the frame it was made in; its id.
    fn plate(layer: &mut FloatyLayer, scene: &Plate) -> u32 {
        layer.set_stats_floaty(4, true);
        layer.pass(0.1, scene);
        layer.stats[&4]
    }

    /// 0x00765041-0x0076506F: sent at the first update (the stored flags start at 0), then only when the flags, the
    /// current or total health or the rank differ from the last sent; never for the name alone.
    #[test]
    fn stats_floaty_update_0x00764e40_sent_only_when_a_number_changes() {
        let mut layer = FloatyLayer::default();
        let scene = Plate::new(true);
        let id = plate(&mut layer, &scene);
        assert_eq!(layer.pass(0.1, &scene).stats_ids, [id], "the first update sends");
        assert!(layer.pass(0.1, &scene).stats_ids.is_empty(), "nothing changed");
        scene.set(|s| s.name = "Duncan".into());
        assert!(layer.pass(0.1, &scene).stats_ids.is_empty(), "the name alone");
        let changes: [fn(&mut Stats); 4] = [|s| s.flags = 3, |s| s.current = 29, |s| s.total = 61, |s| s.rank = 2];
        for change in changes {
            scene.set(change);
            assert_eq!(layer.pass(0.1, &scene).stats_ids, [id]);
            assert!(layer.pass(0.1, &scene).stats_ids.is_empty(), "stored once sent");
        }
        scene.set(|s| s.rank = 1);
        assert_eq!(
            layer.pass(0.1, &scene).stats_ids,
            [id],
            "back to an older value is a change"
        );
    }

    /// 0x0076507B-0x007650DB: a send fills the six lists in step: the id, the flags, the name, the healths, the rank.
    #[test]
    fn stats_floaty_update_0x00764e40_a_send_fills_the_six_lists_in_step() {
        let mut layer = FloatyLayer::default();
        let scene = Plate::new(true);
        let id = plate(&mut layer, &scene);
        let b = layer.pass(0.1, &scene);
        assert_eq!(b.stats_ids, [id]);
        assert_eq!(b.stats_flags, [1]);
        assert_eq!(b.stats_names, ["Ser Gilmore"]);
        assert_eq!(b.stats_current, [30]);
        assert_eq!(b.stats_total, [60]);
        assert_eq!(b.stats_ranks, [1]);
    }

    /// 0x00764E81-0x00764E9B: the name is read at each update, so a send carries the name as it is now, even one changed
    /// while nothing was sent.
    #[test]
    fn stats_floaty_update_0x00764e40_a_send_carries_the_name_as_it_is_now() {
        let mut layer = FloatyLayer::default();
        let scene = Plate::new(true);
        plate(&mut layer, &scene);
        layer.pass(0.1, &scene);
        scene.set(|s| s.name = "Duncan".into());
        layer.pass(0.1, &scene);
        scene.set(|s| s.current = 10);
        assert_eq!(layer.pass(0.1, &scene).stats_names, ["Duncan"]);
    }

    /// 0x00764E7C: the stats are sent after the base update whether or not the plate shows: a hidden plate whose numbers
    /// change still sends them, and stays hidden.
    #[test]
    fn stats_floaty_update_0x00764e40_a_hidden_plate_still_sends() {
        let mut layer = FloatyLayer::default();
        let scene = Plate::new(false);
        let id = plate(&mut layer, &scene);
        let b = layer.pass(0.1, &scene);
        assert_eq!(b.stats_ids, [id]);
        assert!(b.show_ids.is_empty());
        scene.set(|s| s.current = 5);
        let b = layer.pass(0.1, &scene);
        assert_eq!(b.stats_current, [5]);
        assert!(b.show_ids.is_empty());
    }

    /// 0x0063BFA0: full size to 5 m, two thirds from 30 m, linear between; the alpha always 1 (0x0063C020).
    #[test]
    fn the_scale_falls_to_two_thirds_from_5_to_30_m() {
        assert_eq!(distance_scale(2.0), 1.0);
        assert_eq!(distance_scale(5.0), 1.0);
        assert!((distance_scale(17.5) - (1.0 + 0.5 * (2.0 / 3.0 - 1.0))).abs() < 1e-6);
        assert!((distance_scale(30.0) - 2.0 / 3.0).abs() < 1e-6);
        assert!((distance_scale(90.0) - 2.0 / 3.0).abs() < 1e-6);
        assert_eq!(near_alpha(1.0), 1.0);
    }

    /// 0x0063E5B0: a floaty is not placed the frame it is made; then an owner's messages stack from N (the oldest) to 1 (the
    /// newest), sent with their place, scale and alpha; nothing again until something changes; an expired one goes (hidden,
    /// destroyed) and the others' offsets follow.
    #[test]
    fn messages_stack_oldest_highest_and_the_layer_sends_only_changes() {
        let mut layer = FloatyLayer::default();
        let scene = Still { shows: true };
        let a = layer.add_message_floaty(7, "12", STYLE_HIT, 0xFF, 0.0, None).unwrap();
        let b = layer.add_message_floaty(7, "Hello", 0, WHITE, 1.0, None).unwrap();
        let first = layer.pass(0.1, &scene);
        assert_eq!(first.create_ids, [a, b]);
        assert_eq!(first.create_symbols, [1, 1]);
        assert_eq!(first.message_ids, [a, b]);
        assert_eq!(first.message_durations, [0.0, 1.0]);
        assert!(first.update_ids.is_empty(), "made this frame: not placed");
        let second = layer.pass(0.1, &scene);
        assert_eq!(second.show_ids, [a, b]);
        assert_eq!(second.update_ids, [a, b]);
        assert_eq!(second.update_offsets, [2, 1]);
        assert_eq!(&second.update_values[..3], &[700.0, 50.0, 10.0]);
        assert!((second.update_values[3] - (1.0 - 0.2 / 3.0)).abs() < 1e-6);
        assert_eq!(second.update_values[4], 1.0);
        assert!(layer.pass(0.1, &scene).is_empty(), "nothing changed");
        // The hit lives 1.25 s: gone; the newest stays at 1, so nothing is sent for it.
        let gone = layer.pass(1.1, &scene);
        assert_eq!(gone.hide_ids, [a]);
        assert_eq!(gone.destroy_ids, [a]);
        assert!(gone.update_ids.is_empty());
        assert_eq!(layer.floaties[&b].offset, 1);
    }

    /// 0x00765131: the style given is the message's own (+0x50), whatever it is, and is sent as given.
    #[test]
    fn set_message_0x00765120_keeps_the_style_given() {
        let mut layer = FloatyLayer::default();
        let styles = [0, STYLE_HIT, STYLE_CRITICAL, STYLE_AMBIENT, STYLE_DESCRIPTION, 7, -1];
        for (owner, style) in styles.into_iter().enumerate() {
            let id = layer
                .add_message_floaty(owner as u32 + 1, "a", style, WHITE, 0.5, None)
                .unwrap();
            assert_eq!(layer.floaties[&id].style, style);
        }
        assert_eq!(layer.pass(0.1, &Still { shows: true }).message_styles, styles);
    }

    /// 0x00765153-0x0076515B: a hit or a critical hit lives 1.25 s whatever duration it is given: alive after 1.2 s of
    /// updates, gone after 1.3 s.
    #[test]
    fn set_message_0x00765120_a_hit_lives_1_25_s_whatever_its_duration() {
        for style in [STYLE_HIT, STYLE_CRITICAL] {
            let mut layer = FloatyLayer::default();
            let scene = Still { shows: true };
            let id = layer.add_message_floaty(1, "12", style, WHITE, 9.0, None).unwrap();
            assert_eq!(layer.floaties[&id].lifetime, HIT_SECONDS);
            layer.pass(0.1, &scene);
            layer.pass(1.2, &scene);
            assert!(layer.floaties.contains_key(&id), "1.2 s in");
            assert_eq!(layer.pass(0.1, &scene).destroy_ids, [id], "1.3 s in");
        }
    }

    /// 0x00765160-0x00765187: a hit whose owner exists stays at the place it is given (the owner's raised place), not at
    /// the owner's place as it is at each update.
    #[test]
    fn set_message_0x00765120_a_hit_stays_where_it_was_struck() {
        for style in [STYLE_HIT, STYLE_CRITICAL] {
            let mut layer = FloatyLayer::default();
            let scene = Still { shows: true };
            let at = Vec3::new(5.0, 0.0, 9.0);
            let id = layer.add_message_floaty(7, "12", style, WHITE, 0.0, Some(at)).unwrap();
            assert_eq!(layer.floaties[&id].fixed, Some(at));
            layer.pass(0.1, &scene);
            let b = layer.pass(0.1, &scene);
            assert_eq!(b.update_ids, [id]);
            assert_eq!(b.update_values[0], 500.0, "the struck place's x, not the owner's 700");
        }
    }

    /// 0x0076515E: a hit with no owner is not pinned, so it follows the owner's place.
    #[test]
    fn set_message_0x00765120_a_hit_without_an_owner_is_not_pinned() {
        let mut layer = FloatyLayer::default();
        let scene = Still { shows: true };
        let id = layer.add_message_floaty(7, "12", STYLE_HIT, WHITE, 0.0, None).unwrap();
        assert_eq!(layer.floaties[&id].fixed, None);
        layer.pass(0.1, &scene);
        assert_eq!(layer.pass(0.1, &scene).update_values[0], 700.0);
    }

    /// 0x00765134-0x0076518C: only a hit or a critical hit is pinned; every other style ignores the place it is given.
    #[test]
    fn set_message_0x00765120_only_hits_are_pinned() {
        let mut layer = FloatyLayer::default();
        let at = Some(Vec3::new(5.0, 0.0, 9.0));
        for (owner, style) in [0, STYLE_AMBIENT, STYLE_DESCRIPTION, 7, -1].into_iter().enumerate() {
            let id = layer
                .add_message_floaty(owner as u32 + 1, "a", style, WHITE, 0.5, at)
                .unwrap();
            assert_eq!(layer.floaties[&id].fixed, None, "style {style}");
        }
    }

    /// 0x00765140: an ambient line's lifetime is 0, so it never runs out.
    #[test]
    fn set_message_0x00765120_an_ambient_line_never_runs_out() {
        let mut layer = FloatyLayer::default();
        let scene = Still { shows: true };
        let id = layer
            .add_message_floaty(1, "Hm.", STYLE_AMBIENT, WHITE, 3.0, None)
            .unwrap();
        assert_eq!(layer.floaties[&id].lifetime, 0.0);
        layer.pass(0.1, &scene);
        layer.pass(1.0e6, &scene);
        assert!(layer.floaties.contains_key(&id));
    }

    /// 0x00765145-0x0076514B: an ambient line is sent with 2^31 for its duration, not the one it is given.
    #[test]
    fn set_message_0x00765120_an_ambient_line_is_sent_with_2_to_the_31() {
        let mut layer = FloatyLayer::default();
        layer
            .add_message_floaty(1, "Hm.", STYLE_AMBIENT, WHITE, 3.0, None)
            .unwrap();
        assert_eq!(
            layer.pass(0.1, &Still { shows: true }).message_durations,
            [AMBIENT_DURATION]
        );
    }

    /// 0x00765134, 0x0076518C-0x00765195: every style but 1, 2 and 3 (0, a description, any above, and a negative one, the
    /// comparisons being unsigned) lives its duration and 2 s.
    #[test]
    fn set_message_0x00765120_other_styles_live_their_duration_and_2_s() {
        let mut layer = FloatyLayer::default();
        for (owner, style) in [0, STYLE_DESCRIPTION, 7, -1].into_iter().enumerate() {
            let id = layer
                .add_message_floaty(owner as u32 + 1, "a", style, WHITE, 1.5, None)
                .unwrap();
            assert_eq!(layer.floaties[&id].lifetime, 1.5 + MESSAGE_EXTRA, "style {style}");
        }
    }

    /// 0x007651D0-0x007651D9: every style but an ambient line sends the duration it is given, a hit's too.
    #[test]
    fn set_message_0x00765120_a_non_ambient_duration_is_sent_as_given() {
        let mut layer = FloatyLayer::default();
        let styles = [0, STYLE_HIT, STYLE_CRITICAL, STYLE_DESCRIPTION, -1];
        for (owner, style) in styles.into_iter().enumerate() {
            layer
                .add_message_floaty(owner as u32 + 1, "a", style, WHITE, 1.5, None)
                .unwrap();
        }
        assert_eq!(layer.pass(0.1, &Still { shows: true }).message_durations, [1.5; 5]);
    }

    /// 0x00765198-0x007651D9: a message is added to the end of each of the five lists in step: the floaty's own id, the
    /// text, the style, the colour, the duration.
    #[test]
    fn set_message_0x00765120_a_message_fills_the_five_lists_in_step() {
        let mut layer = FloatyLayer::default();
        let a = layer.add_message_floaty(1, "12", STYLE_HIT, 0xFF, 0.5, None).unwrap();
        let b = layer
            .add_message_floaty(2, "Hm.", STYLE_AMBIENT, 0x00FF00, 0.5, None)
            .unwrap();
        let c = layer.add_message_floaty(1, "Hello", 0, WHITE, 2.5, None).unwrap();
        let batch = layer.pass(0.1, &Still { shows: true });
        assert_eq!(batch.message_ids, [a, b, c]);
        assert_eq!(batch.message_strings, ["12", "Hm.", "Hello"]);
        assert_eq!(batch.message_styles, [STYLE_HIT, STYLE_AMBIENT, 0]);
        assert_eq!(batch.message_colours, [0xFF, 0x00FF00, WHITE]);
        assert_eq!(batch.message_durations, [0.5, AMBIENT_DURATION, 2.5]);
    }

    /// 0x0063FAF0: six messages an object, a seventh refused; one description at a time. 0x00765120: an ambient line never
    /// runs out and is sent with 2^31.
    #[test]
    fn an_object_has_six_messages_and_one_description() {
        let mut layer = FloatyLayer::default();
        for i in 0..6 {
            assert!(
                layer
                    .add_message_floaty(1, &i.to_string(), 0, WHITE, 0.5, None)
                    .is_some()
            );
        }
        assert!(layer.add_message_floaty(1, "7", 0, WHITE, 0.5, None).is_none());
        assert!(
            layer
                .add_message_floaty(2, "a", STYLE_DESCRIPTION, WHITE, 0.5, None)
                .is_some()
        );
        assert!(
            layer
                .add_message_floaty(2, "b", STYLE_DESCRIPTION, WHITE, 0.5, None)
                .is_none()
        );
        let bark = layer
            .add_message_floaty(3, "Hm.", STYLE_AMBIENT, WHITE, 0.0, None)
            .unwrap();
        let batch = layer.pass(0.1, &Still { shows: true });
        assert_eq!(batch.message_durations.last(), Some(&AMBIENT_DURATION));
        layer.pass(100.0, &Still { shows: true });
        assert!(layer.floaties.contains_key(&bark));
        assert!(!layer.floaties.values().any(|f| f.owner == 1), "the timed ones ran out");
    }

    /// Whether `AddMessageFloaty` (0x0063FAF0) refuses `owner` a description: what `HasDescriptionFloaty` 0x0063C320 says.
    fn has_description_floaty(layer: &mut FloatyLayer, owner: u32) -> bool {
        let made = layer.add_message_floaty(owner, "d", STYLE_DESCRIPTION, WHITE, 0.5, None);
        if let Some(id) = made {
            layer.floaties.remove(&id);
        }
        made.is_none()
    }

    /// 0x0063C388, 0x0063C397: the object's message floaty of the description style is found.
    #[test]
    fn has_description_floaty_0x0063c320_the_objects_description_is_found() {
        let mut layer = FloatyLayer::default();
        layer
            .add_message_floaty(1, "a", STYLE_DESCRIPTION, WHITE, 0.5, None)
            .unwrap();
        assert!(has_description_floaty(&mut layer, 1));
    }

    /// 0x0063C399: the object's messages of other styles are not a description.
    #[test]
    fn has_description_floaty_0x0063c320_other_styles_are_not_a_description() {
        let mut layer = FloatyLayer::default();
        for style in [0, STYLE_HIT, STYLE_CRITICAL, STYLE_AMBIENT] {
            layer.add_message_floaty(1, "a", style, WHITE, 0.5, None).unwrap();
        }
        assert!(!has_description_floaty(&mut layer, 1));
    }

    /// 0x0063C37A: another object's description does not count.
    #[test]
    fn has_description_floaty_0x0063c320_another_objects_description_does_not_count() {
        let mut layer = FloatyLayer::default();
        layer
            .add_message_floaty(2, "a", STYLE_DESCRIPTION, WHITE, 0.5, None)
            .unwrap();
        assert!(!has_description_floaty(&mut layer, 1));
        assert!(has_description_floaty(&mut layer, 2));
    }

    /// 0x0063C384-0x0063C38C: a floaty of the object that is not a message (IsKind 2 fails) does not count, whatever its
    /// style.
    #[test]
    fn has_description_floaty_0x0063c320_a_floaty_not_a_message_does_not_count() {
        let mut layer = FloatyLayer::default();
        layer.show_floaty_icon(1, "PlotGiver");
        let icon = layer.find(1, Kind::Icon).unwrap();
        layer.floaties.get_mut(&icon).unwrap().style = STYLE_DESCRIPTION;
        assert!(!has_description_floaty(&mut layer, 1));
    }

    /// 0x0063C329-0x0063C336: a layer with no floaties has no description.
    #[test]
    fn has_description_floaty_0x0063c320_an_empty_layer_has_none() {
        let mut layer = FloatyLayer::default();
        assert!(!has_description_floaty(&mut layer, 1));
        assert!(layer.floaties.is_empty());
    }

    /// 0x0063C3A8-0x0063C3C7: every floaty is walked, so a description after others' floaties is found.
    #[test]
    fn has_description_floaty_0x0063c320_a_description_after_others_is_found() {
        let mut layer = FloatyLayer::default();
        for owner in 2..6 {
            layer
                .add_message_floaty(owner, "a", STYLE_DESCRIPTION, WHITE, 0.5, None)
                .unwrap();
        }
        layer.add_message_floaty(1, "b", 0, WHITE, 0.5, None).unwrap();
        layer
            .add_message_floaty(1, "c", STYLE_DESCRIPTION, WHITE, 0.5, None)
            .unwrap();
        layer.add_message_floaty(6, "e", 0, WHITE, 0.5, None).unwrap();
        assert!(has_description_floaty(&mut layer, 1));
    }

    const KINDS: [Kind; 5] = [Kind::Stats, Kind::Message, Kind::Icon, Kind::ActionBar, Kind::Offscreen];

    /// 0x0063E4C2: the floaty made carries the kind it was made for (+0x28), what `IsKind` reads.
    #[test]
    fn create_floaty_0x0063e4a0_the_floaty_carries_its_kind() {
        let mut layer = FloatyLayer::default();
        for kind in KINDS {
            let id = layer.add_floaty(1, kind);
            assert_eq!(layer.floaties[&id].kind, kind);
        }
    }

    /// The jump table at 0x0063E50C: kinds 1 to 5 each make their own floaty, stats, message, icon, action bar and
    /// off-screen indicator, each created in the movie as its own symbol.
    #[test]
    fn create_floaty_0x0063e4a0_each_kind_makes_its_own_floaty() {
        let mut layer = FloatyLayer::default();
        let ids: Vec<u32> = KINDS.iter().map(|&k| layer.add_floaty(1, k)).collect();
        assert_eq!(KINDS.map(|k| k as i32), [1, 2, 3, 4, 5]);
        assert_eq!(layer.floaties.len(), KINDS.len());
        assert_eq!(layer.batch.create_ids, ids);
        assert_eq!(layer.batch.create_symbols, [0, 1, 2, 3, 4]);
    }

    /// 0x0063E4A8, 0x0063E505: only kinds 1 to 6 make a floaty, so every kind Paragon can ask for is one of them.
    #[test]
    fn create_floaty_0x0063e4a0_only_kinds_one_to_six_make_a_floaty() {
        for kind in KINDS {
            assert!((1..=6).contains(&(kind as i32)), "{kind:?}");
        }
    }

    /// `Acquire` 0x0063D3F0 grows the pool when it is out: there is no limit to a kind's floaties.
    #[test]
    fn create_floaty_0x0063e4a0_a_kinds_floaties_have_no_limit() {
        let mut layer = FloatyLayer::default();
        for _ in 0..500 {
            layer.add_floaty(1, Kind::Icon);
        }
        assert_eq!(layer.floaties.values().filter(|f| f.kind == Kind::Icon).count(), 500);
        assert_eq!(layer.batch.create_ids.len(), 500);
    }

    /// 0x0063E547-0x0063E54A, 0x0063E5A5: an owner whose id is OBJECT_INVALID gets 0 and no floaty, no create queued.
    #[test]
    fn add_floaty_0x0063e530_an_invalid_owner_gets_none_and_0() {
        let mut layer = FloatyLayer::default();
        for kind in KINDS {
            assert_eq!(layer.add_floaty(paragon_core::OBJECT_INVALID, kind), 0);
        }
        assert!(layer.floaties.is_empty());
        assert!(layer.batch.is_empty());
    }

    /// 0x0063E550 is past the owner check: a refused owner leaves the counter as it was.
    #[test]
    fn add_floaty_0x0063e530_a_refused_owner_leaves_the_counter() {
        let mut layer = FloatyLayer::default();
        assert_eq!(layer.add_floaty(1, Kind::Icon), 1);
        layer.add_floaty(paragon_core::OBJECT_INVALID, Kind::Icon);
        layer.add_floaty(paragon_core::OBJECT_INVALID, Kind::Stats);
        assert_eq!(layer.add_floaty(2, Kind::Icon), 2);
    }

    /// 0x0063E550, 0x0063E566: ids come from one pre-incremented counter, the first 1, each one above the last, never reused
    /// once a floaty goes.
    #[test]
    fn add_floaty_0x0063e530_ids_go_up_by_one_from_1() {
        let mut layer = FloatyLayer::default();
        let ids: Vec<u32> = [Kind::Stats, Kind::Icon, Kind::Offscreen]
            .iter()
            .enumerate()
            .map(|(i, &k)| layer.add_floaty(i as u32 + 1, k))
            .collect();
        assert_eq!(ids, [1, 2, 3]);
        layer.remove_floaty(3);
        assert_eq!(layer.add_floaty(1, Kind::Offscreen), 4);
    }

    /// 0x0063E571, 0x0063E578-0x0063E591: the floaty is filed under the id given back, carrying its owner and kind.
    #[test]
    fn add_floaty_0x0063e530_the_floaty_is_filed_under_its_id() {
        let mut layer = FloatyLayer::default();
        let a = layer.add_floaty(7, Kind::Stats);
        let b = layer.add_floaty(9, Kind::Icon);
        assert_eq!((layer.floaties[&a].owner, layer.floaties[&a].kind), (7, Kind::Stats));
        assert_eq!((layer.floaties[&b].owner, layer.floaties[&b].kind), (9, Kind::Icon));
        assert_eq!(layer.floaties.len(), 2);
    }

    /// 0x0063E570-0x0063E576: `Init(1, owner, id)` queues the create with the id and the kind's symbol, the kind less one.
    #[test]
    fn add_floaty_0x0063e530_the_create_is_queued_with_its_symbol() {
        let mut layer = FloatyLayer::default();
        let a = layer.add_floaty(1, Kind::Offscreen);
        let b = layer.add_floaty(1, Kind::Stats);
        assert_eq!(layer.batch.create_ids, [a, b]);
        assert_eq!(layer.batch.create_symbols, [4, 0]);
    }

    /// `AddMessageFloaty` (0x0063FAF0) and `ShowFloatyIcon` (0x0063FCF0, its find at 0x0063FE11) on AddFloaty's 0: no
    /// message is set and no floaty is named for an invalid owner, nothing queued, no id spent.
    #[test]
    fn add_floaty_0x0063e530_callers_make_nothing_for_an_invalid_owner() {
        let mut layer = FloatyLayer::default();
        assert!(
            layer
                .add_message_floaty(paragon_core::OBJECT_INVALID, "a", 0, WHITE, 0.5, None)
                .is_none()
        );
        layer.show_floaty_icon(paragon_core::OBJECT_INVALID, "PlotGiver");
        assert!(layer.floaties.is_empty());
        assert!(layer.batch.is_empty());
        assert_eq!(layer.add_floaty(1, Kind::Message), 1);
    }

    /// Gives `owner` `n` plain message floaties (style 0), each made.
    fn messages(layer: &mut FloatyLayer, owner: u32, n: usize) {
        for i in 0..n {
            layer
                .add_message_floaty(owner, &i.to_string(), 0, WHITE, 0.5, None)
                .unwrap();
        }
    }

    /// 0x0063C44C-0x0063C461, through `AddMessageFloaty`'s `CMP EAX, 6` (0x0063FB1F): each of the object's messages counts
    /// once, so one short of six still takes a message and six take none.
    #[test]
    fn count_floaties_of_kind_0x0063c3f0_counts_the_objects_messages() {
        let mut layer = FloatyLayer::default();
        messages(&mut layer, 1, MESSAGES_PER_OWNER - 1);
        assert!(layer.add_message_floaty(1, "x", 0, WHITE, 0.5, None).is_some());
        assert!(layer.add_message_floaty(1, "y", 0, WHITE, 0.5, None).is_none());
        let mine = layer
            .floaties
            .values()
            .filter(|f| f.owner == 1 && f.kind == Kind::Message)
            .count();
        assert_eq!(mine, MESSAGES_PER_OWNER);
    }

    /// 0x0063C44C: another object's messages are not counted.
    #[test]
    fn count_floaties_of_kind_0x0063c3f0_another_objects_floaties_do_not_count() {
        let mut layer = FloatyLayer::default();
        messages(&mut layer, 2, MESSAGES_PER_OWNER);
        assert!(layer.add_message_floaty(2, "x", 0, WHITE, 0.5, None).is_none());
        assert!(layer.add_message_floaty(1, "x", 0, WHITE, 0.5, None).is_some());
    }

    /// 0x0063C45B-0x0063C45F with kind 2 (0x0063FB15): the object's floaties of other kinds are not messages and do not count.
    #[test]
    fn count_floaties_of_kind_0x0063c3f0_other_kinds_do_not_count() {
        let mut layer = FloatyLayer::default();
        layer.show_floaty_icon(1, "PlotGiver");
        layer.ensure_bar(1);
        messages(&mut layer, 1, MESSAGES_PER_OWNER - 1);
        assert!(layer.add_message_floaty(1, "x", 0, WHITE, 0.5, None).is_some());
        assert!(layer.add_message_floaty(1, "y", 0, WHITE, 0.5, None).is_none());
    }

    /// 0x0063C3F8-0x0063C407: with no floaties the count is 0, and a message is taken.
    #[test]
    fn count_floaties_of_kind_0x0063c3f0_an_empty_layer_counts_none() {
        let mut layer = FloatyLayer::default();
        assert!(layer.add_message_floaty(1, "x", 0, WHITE, 0.5, None).is_some());
    }

    /// 0x0063C46E-0x0063C48D: every floaty is walked, so the object's messages are counted among others' floaties.
    #[test]
    fn count_floaties_of_kind_0x0063c3f0_every_floaty_is_walked() {
        let mut layer = FloatyLayer::default();
        for i in 0..MESSAGES_PER_OWNER {
            messages(&mut layer, 2, 1);
            layer.show_floaty_icon(3 + i as u32, "PlotGiver");
            messages(&mut layer, 1, 1);
        }
        messages(&mut layer, 4, 1);
        assert!(layer.add_message_floaty(1, "x", 0, WHITE, 0.5, None).is_none());
    }

    /// 0x0063FAF5-0x0063FB0E: a description is refused while the owner has one, and nothing is made or queued.
    #[test]
    fn add_message_floaty_0x0063faf0_a_second_description_is_refused() {
        let mut layer = FloatyLayer::default();
        layer
            .add_message_floaty(1, "a", STYLE_DESCRIPTION, WHITE, 0.5, None)
            .unwrap();
        let before = layer.batch.clone();
        assert_eq!(
            layer.add_message_floaty(1, "b", STYLE_DESCRIPTION, WHITE, 0.5, None),
            None
        );
        assert_eq!(layer.floaties.len(), 1);
        assert_eq!(layer.batch, before);
    }

    /// 0x0063FB00: only a description is checked for the owner's description; any other style is still made.
    #[test]
    fn add_message_floaty_0x0063faf0_other_styles_pass_the_owners_description() {
        let mut layer = FloatyLayer::default();
        layer
            .add_message_floaty(1, "a", STYLE_DESCRIPTION, WHITE, 0.5, None)
            .unwrap();
        for style in [0, STYLE_HIT, STYLE_CRITICAL, STYLE_AMBIENT, 5] {
            assert!(
                layer.add_message_floaty(1, "b", style, WHITE, 0.5, None).is_some(),
                "{style}"
            );
        }
    }

    /// 0x0063FB15-0x0063FB22: six of the owner's messages refuse a seventh of any style, a description too; another owner
    /// is still given one.
    #[test]
    fn add_message_floaty_0x0063faf0_a_seventh_message_is_refused() {
        let mut layer = FloatyLayer::default();
        messages(&mut layer, 1, MESSAGES_PER_OWNER);
        for style in [0, STYLE_HIT, STYLE_CRITICAL, STYLE_AMBIENT, STYLE_DESCRIPTION] {
            assert_eq!(
                layer.add_message_floaty(1, "x", style, WHITE, 0.5, None),
                None,
                "{style}"
            );
        }
        assert_eq!(layer.floaties.len(), MESSAGES_PER_OWNER);
        assert!(layer.add_message_floaty(2, "x", 0, WHITE, 0.5, None).is_some());
    }

    /// AddFloaty (0x0063FB29) is past both checks: a refused message spends no id.
    #[test]
    fn add_message_floaty_0x0063faf0_a_refused_message_spends_no_id() {
        let mut layer = FloatyLayer::default();
        let a = layer
            .add_message_floaty(1, "a", STYLE_DESCRIPTION, WHITE, 0.5, None)
            .unwrap();
        assert!(
            layer
                .add_message_floaty(1, "b", STYLE_DESCRIPTION, WHITE, 0.5, None)
                .is_none()
        );
        messages(&mut layer, 1, MESSAGES_PER_OWNER - 1);
        assert!(layer.add_message_floaty(1, "c", 0, WHITE, 0.5, None).is_none());
        let next = layer.add_message_floaty(2, "d", 0, WHITE, 0.5, None).unwrap();
        assert_eq!(next, a + MESSAGES_PER_OWNER as u32);
    }

    /// 0x0063FB24-0x0063FB29, 0x0063FB60: the message made is a message floaty of its owner, filed under the id returned.
    #[test]
    fn add_message_floaty_0x0063faf0_the_message_is_the_owners_message_floaty() {
        let mut layer = FloatyLayer::default();
        layer.show_floaty_icon(9, "PlotGiver");
        let id = layer.add_message_floaty(7, "x", 0, WHITE, 0.5, None).unwrap();
        assert_eq!(
            (layer.floaties[&id].owner, layer.floaties[&id].kind),
            (7, Kind::Message)
        );
        assert_eq!(layer.batch.create_ids.last(), Some(&id));
        assert_eq!(layer.batch.create_symbols.last(), Some(&Kind::Message.symbol()));
    }

    /// 0x0063FB46-0x0063FB5E: the message is set with the text, style, colour and duration passed, queued under its id.
    #[test]
    fn add_message_floaty_0x0063faf0_the_message_is_set_with_what_was_passed() {
        let mut layer = FloatyLayer::default();
        let id = layer.add_message_floaty(3, "Hello", 0, 0x12_3456, 1.5, None).unwrap();
        let b = &layer.batch;
        assert_eq!(b.message_ids, [id]);
        assert_eq!(b.message_strings, ["Hello"]);
        assert_eq!(b.message_styles, [0]);
        assert_eq!(b.message_colours, [0x12_3456]);
        assert_eq!(b.message_durations, [1.5]);
        assert_eq!(layer.floaties[&id].style, 0);
    }

    /// 0x006A52C0, 0x00764B20: a creature's action bar is one floaty for its life, and its movie is told the progress when the
    /// frame's update finds it changed, not the frame the floaty is made.
    #[test]
    fn an_action_bar_is_one_floaty_and_sends_its_progress_once() {
        let mut layer = FloatyLayer::default();
        layer.ensure_bar(7);
        layer.ensure_bar(7);
        assert_eq!(layer.floaties.values().filter(|f| f.kind == Kind::ActionBar).count(), 1);
        assert!(
            layer.pass(0.1, &Still { shows: true }).bars.is_empty(),
            "not the frame it is made"
        );
        let first = layer.pass(0.1, &Still { shows: true });
        assert_eq!(first.bars.len(), 1);
        assert_eq!((first.bars[0].1, first.bars[0].2), (0.5, false));
        assert!(
            layer.pass(0.1, &Still { shows: true }).bars.is_empty(),
            "nothing changed"
        );
    }

    /// A scene for action bars: `Still`'s places, the owner's progress as given (none: the owner is gone).
    struct Bar {
        shows: bool,
        progress: Option<SubActionProgress>,
    }

    impl Scene for Bar {
        fn place(&self, owner: u32) -> Option<Vec3> {
            Still { shows: self.shows }.place(owner)
        }
        fn world_to_stage(&self, at: Vec3) -> Option<(f32, f32, bool)> {
            Still { shows: self.shows }.world_to_stage(at)
        }
        fn distance(&self, _at: Vec3) -> f32 {
            10.0
        }
        fn mode_shows(&self) -> bool {
            true
        }
        fn stats(&self, owner: u32) -> Stats {
            Still { shows: self.shows }.stats(owner)
        }
        fn arrow(&self, _owner: u32) -> Option<(i32, bool, (i32, i32))> {
            None
        }
        fn progress(&self, _owner: u32) -> Option<SubActionProgress> {
            self.progress
        }
    }

    fn bar_scene(value: f32, held: bool) -> Bar {
        Bar {
            shows: true,
            progress: Some(SubActionProgress { kind: 7, value, held }),
        }
    }

    /// Owner 7's action bar, past the frame it is made (whose pass updates nothing new).
    fn made_bar(layer: &mut FloatyLayer) -> u32 {
        layer.ensure_bar(7);
        layer.pass(
            0.1,
            &Bar {
                shows: true,
                progress: None,
            },
        );
        layer.bars[&7]
    }

    /// 0x00764B2F: the base update runs first and whatever follows: the bar is shown and its data sent in one update, and
    /// hidden off screen with its data still sent.
    #[test]
    fn the_base_update_runs_and_the_bar_data_follows_on_or_off_screen() {
        let mut layer = FloatyLayer::default();
        let id = made_bar(&mut layer);
        let on = layer.pass(0.1, &bar_scene(0.25, false));
        assert_eq!(on.show_ids, [id]);
        assert_eq!(on.bars, [(id, 0.25, false)]);
        let off = layer.pass(
            0.1,
            &Bar {
                shows: false,
                ..bar_scene(0.5, false)
            },
        );
        assert_eq!(off.hide_ids, [id]);
        assert_eq!(off.bars, [(id, 0.5, false)], "sent though hidden");
    }

    /// 0x00764B42: an owner that is gone sends nothing and leaves the last sent as it was (Init's -1.0, so a zero progress
    /// after it still sends).
    #[test]
    fn a_gone_owner_sends_nothing_and_is_not_remembered() {
        let mut layer = FloatyLayer::default();
        let id = made_bar(&mut layer);
        let gone = Bar {
            shows: true,
            progress: None,
        };
        assert!(layer.pass(0.1, &gone).bars.is_empty());
        assert!(layer.pass(0.1, &gone).bars.is_empty());
        assert_eq!(layer.pass(0.1, &bar_scene(0.0, false)).bars, [(id, 0.0, false)]);
    }

    /// 0x00764B5D: while the movie is not there no bar is updated, so nothing is remembered: the first update with it sends
    /// what the progress is then, compared with what was last sent before.
    #[test]
    fn no_movie_no_update_and_the_next_compares_with_the_last_sent() {
        let mut layer = FloatyLayer::default();
        let id = made_bar(&mut layer);
        assert_eq!(layer.pass(0.1, &bar_scene(0.25, false)).bars, [(id, 0.25, false)]);
        // Frames without the movie, the progress at 0.5 then back at 0.25: the layer's pass is not run (`update`'s
        // `floaty_ready`), so the 0.5 is neither sent nor remembered.
        assert!(
            layer.pass(0.1, &bar_scene(0.25, false)).bars.is_empty(),
            "back where it was last sent: nothing"
        );
        assert_eq!(layer.pass(0.1, &bar_scene(0.75, false)).bars, [(id, 0.75, false)]);
    }

    /// 0x00764B91: a value other than the last sent is sent with the id and the held byte.
    #[test]
    fn a_changed_value_is_sent() {
        let mut layer = FloatyLayer::default();
        let id = made_bar(&mut layer);
        assert_eq!(layer.pass(0.1, &bar_scene(0.25, false)).bars, [(id, 0.25, false)]);
        assert_eq!(layer.pass(0.1, &bar_scene(0.5, false)).bars, [(id, 0.5, false)]);
    }

    /// 0x00764BA1: the value and the held byte as last sent: no call.
    #[test]
    fn the_same_value_and_held_byte_send_nothing() {
        let mut layer = FloatyLayer::default();
        made_bar(&mut layer);
        layer.pass(0.1, &bar_scene(0.25, true));
        assert!(layer.pass(0.1, &bar_scene(0.25, true)).bars.is_empty());
        assert!(layer.pass(0.1, &bar_scene(0.25, true)).bars.is_empty());
    }

    /// 0x00764B9E: the held byte alone, changed either way, sends though the value stood.
    #[test]
    fn a_changed_held_byte_alone_is_sent() {
        let mut layer = FloatyLayer::default();
        let id = made_bar(&mut layer);
        layer.pass(0.1, &bar_scene(0.25, false));
        assert_eq!(layer.pass(0.1, &bar_scene(0.25, true)).bars, [(id, 0.25, true)]);
        assert_eq!(layer.pass(0.1, &bar_scene(0.25, false)).bars, [(id, 0.25, false)]);
    }

    /// 0x00764B9C: a NaN compares unordered, which sends: every update.
    #[test]
    fn a_nan_value_is_sent_every_update() {
        let mut layer = FloatyLayer::default();
        made_bar(&mut layer);
        for _ in 0..2 {
            let sent = layer.pass(0.1, &bar_scene(f32::NAN, false)).bars;
            assert_eq!(sent.len(), 1);
            assert!(sent[0].1.is_nan());
        }
    }

    /// 0x00764C1A, 0x00764C1D: what was read is remembered, so a value back to an earlier one is a change again.
    #[test]
    fn the_last_read_is_remembered() {
        let mut layer = FloatyLayer::default();
        let id = made_bar(&mut layer);
        layer.pass(0.1, &bar_scene(0.25, false));
        layer.pass(0.1, &bar_scene(0.5, false));
        assert!(layer.pass(0.1, &bar_scene(0.5, false)).bars.is_empty());
        assert_eq!(layer.pass(0.1, &bar_scene(0.25, false)).bars, [(id, 0.25, false)]);
    }

    /// `Init` 0x00764AE0's -1.0: the first update sends even a zero progress not held.
    #[test]
    fn the_first_update_sends_even_a_zero_progress() {
        let mut layer = FloatyLayer::default();
        let id = made_bar(&mut layer);
        assert_eq!(
            layer
                .pass(
                    0.1,
                    &Bar {
                        shows: true,
                        progress: Some(SubActionProgress::default())
                    }
                )
                .bars,
            [(id, 0.0, false)]
        );
    }

    /// 0x00764BB6-0x00764BC8: the id is sent as an unsigned number, one past 2^31 included.
    #[test]
    fn the_id_is_sent_unsigned() {
        let mut layer = FloatyLayer {
            next: 0x8000_0000,
            ..FloatyLayer::default()
        };
        let id = made_bar(&mut layer);
        assert_eq!(id, 0x8000_0001);
        let sent = layer.pass(0.1, &bar_scene(0.25, true)).bars;
        assert_eq!(sent, [(0x8000_0001, 0.25, true)]);
        assert_eq!(f64::from(sent[0].0), 2_147_483_649.0);
    }

    /// 0x00764C0D: the bar's call is the movie's own, not one of the batch's arrays: a frame with only it sets no array and
    /// so no `ProcessBatchUpdates`.
    #[test]
    fn the_bar_call_is_no_batch_array() {
        let mut layer = FloatyLayer::default();
        let id = made_bar(&mut layer);
        layer.pass(0.1, &bar_scene(0.0, false));
        let only = layer.pass(0.1, &bar_scene(0.25, false));
        assert_eq!(only.bars, [(id, 0.25, false)]);
        assert!(only.arrays().is_empty());
    }

    /// 0x00764E40: the stats sent once, then again only when a number changes; off screen it is hidden, not removed.
    #[test]
    fn stats_are_sent_on_change_and_hidden_off_screen() {
        let mut layer = FloatyLayer::default();
        layer.set_stats_floaty(4, true);
        let made = layer.pass(0.1, &Still { shows: true });
        assert_eq!(made.create_symbols, [0]);
        let first = layer.pass(0.1, &Still { shows: true });
        assert_eq!(first.stats_flags, [3]);
        assert_eq!(first.stats_names, ["Genlock"]);
        assert_eq!((first.stats_current[0], first.stats_total[0]), (40, 50));
        let off = layer.pass(0.1, &Still { shows: false });
        assert!(off.stats_ids.is_empty());
        assert_eq!(off.hide_ids, [layer.stats[&4]]);
        layer.set_stats_floaty(4, false);
        assert!(layer.floaties.is_empty());
    }

    /// A scene whose owners' arrows are what the test sets (none: the owner is not a creature), the rest as [`Still`]'s.
    struct Pointing {
        still: Still,
        reply: std::cell::Cell<Option<(i32, bool, (i32, i32))>>,
    }

    impl Pointing {
        fn new(reply: Option<(i32, bool, (i32, i32))>) -> Self {
            Self {
                still: Still { shows: true },
                reply: std::cell::Cell::new(reply),
            }
        }
        fn set(&self, reply: Option<(i32, bool, (i32, i32))>) {
            self.reply.set(reply);
        }
    }

    impl Scene for Pointing {
        fn place(&self, owner: u32) -> Option<Vec3> {
            self.still.place(owner)
        }
        fn world_to_stage(&self, at: Vec3) -> Option<(f32, f32, bool)> {
            self.still.world_to_stage(at)
        }
        fn distance(&self, at: Vec3) -> f32 {
            self.still.distance(at)
        }
        fn mode_shows(&self) -> bool {
            true
        }
        fn stats(&self, owner: u32) -> Stats {
            self.still.stats(owner)
        }
        fn arrow(&self, _owner: u32) -> Option<(i32, bool, (i32, i32))> {
            self.reply.get()
        }
        fn progress(&self, owner: u32) -> Option<SubActionProgress> {
            self.still.progress(owner)
        }
    }

    /// A party arrow for owner 5 (untimed), past the frame it was made in; its id.
    fn party_arrow(layer: &mut FloatyLayer, scene: &Pointing) -> u32 {
        layer.set_offscreen_indicator_floaty(5, true);
        let id = layer.find(5, Kind::Offscreen).unwrap();
        layer.pass(0.1, scene);
        id
    }

    const MODES: [GameMode; 7] = [
        GameMode::Invalid,
        GameMode::Explore,
        GameMode::Combat,
        GameMode::Dead,
        GameMode::Gui,
        GameMode::Dialog,
        GameMode::Cutscene,
    ];

    /// 0x00765218-0x00765245: a lifetime run below 0 marks the arrow expired and ends its update: no show and no send, even
    /// for a place that changed.
    #[test]
    fn offscreen_indicator_floaty_update_0x00765210_an_arrow_running_out_does_nothing_more() {
        let mut layer = FloatyLayer::default();
        let scene = Pointing::new(Some((ARROW_OTHER, true, (1, 2))));
        layer.signal_damage(9, true);
        let id = layer.find(9, Kind::Offscreen).unwrap();
        layer.pass(0.1, &scene);
        layer.pass(0.1, &scene);
        scene.set(Some((ARROW_OTHER, true, (3, 4))));
        let gone = layer.pass(SIGNAL_SECONDS, &scene);
        assert!(gone.offscreen_ids.is_empty());
        assert!(gone.show_ids.is_empty());
        assert_eq!(gone.destroy_ids, [id]);
    }

    /// 0x00765220: a lifetime at or below 0 is not counted, and the arrow is updated all the same.
    #[test]
    fn offscreen_indicator_floaty_update_0x00765210_an_untimed_arrow_is_not_counted() {
        for lifetime in [-1.0, 0.0] {
            let mut layer = FloatyLayer::default();
            let scene = Pointing::new(Some((ARROW_PARTY, true, (1, 2))));
            let id = party_arrow(&mut layer, &scene);
            layer.floaties.get_mut(&id).unwrap().lifetime = lifetime;
            let b = layer.pass(1.0e6, &scene);
            assert_eq!(layer.floaties[&id].lifetime, lifetime);
            assert!(!layer.floaties[&id].expired);
            assert_eq!(b.offscreen_ids, [id]);
        }
        // 0x0076523B: a lifetime counted down to exactly 0 is not below it: not expired, updated, and never counted again.
        let mut layer = FloatyLayer::default();
        let scene = Pointing::new(Some((ARROW_OTHER, true, (1, 2))));
        layer.signal_damage(9, true);
        let id = layer.find(9, Kind::Offscreen).unwrap();
        layer.pass(0.1, &scene);
        let b = layer.pass(SIGNAL_SECONDS, &scene);
        assert_eq!(layer.floaties[&id].lifetime, 0.0);
        assert_eq!(b.offscreen_ids, [id]);
        layer.pass(1.0e6, &scene);
        assert!(layer.floaties.contains_key(&id));
    }

    /// 0x00765255-0x007652E6 read the party byte, the mode and the tactical view, no visible byte (+0x1AC): a hidden
    /// creature's arrow shows by the same rules as a visible one's. An owner outside the controlled creature's area, which
    /// the exe would not have, does not show.
    #[test]
    fn offscreen_indicator_floaty_update_0x00765210_a_hidden_creatures_arrow_still_shows() {
        let mut w = paragon_core::World::default();
        let c = area_creatures(&mut w, 1)[0];
        paragon_core::set_visible(&mut w, c, false, 0.1, 0.1);
        let o = w.get(c).unwrap();
        assert!(!o.scene.shown());
        for party in [false, true] {
            for mode in MODES {
                for tactical in [false, true] {
                    assert_eq!(
                        creature_arrow(o, Some(1), party, mode, tactical),
                        arrow_kind_and_shows(party, mode, tactical),
                        "{party} {mode:?} {tactical}"
                    );
                }
            }
        }
        assert_eq!(
            creature_arrow(o, Some(1), false, GameMode::Combat, false),
            (ARROW_OTHER, true)
        );
        assert_eq!(
            creature_arrow(o, Some(1), true, GameMode::Combat, true),
            (ARROW_PARTY, true)
        );
        assert_eq!(
            creature_arrow(o, Some(2), false, GameMode::Combat, false),
            (ARROW_OTHER, false)
        );
    }

    /// 0x00765259: an owner that is not a creature gets nothing: a shown arrow is not hidden and nothing is sent.
    #[test]
    fn offscreen_indicator_floaty_update_0x00765210_an_owner_not_a_creature_gets_nothing() {
        let mut layer = FloatyLayer::default();
        let scene = Pointing::new(Some((ARROW_PARTY, true, (1, 2))));
        let id = party_arrow(&mut layer, &scene);
        layer.pass(0.1, &scene);
        scene.set(None);
        assert!(layer.pass(0.1, &scene).is_empty());
        assert!(layer.floaties[&id].shown, "left shown");
        // Not even a first show for one never shown.
        layer.set_offscreen_indicator_floaty(6, true);
        layer.pass(0.1, &scene);
        assert!(layer.pass(0.1, &scene).is_empty());
    }

    /// 0x00765290-0x007652DE: the type is 0 for a party member, 1 for any other creature, in every mode and view.
    #[test]
    fn offscreen_indicator_floaty_update_0x00765210_the_type_is_0_for_the_party_1_for_others() {
        for mode in MODES {
            for tactical in [false, true] {
                assert_eq!(arrow_kind_and_shows(true, mode, tactical).0, ARROW_PARTY);
                assert_eq!(arrow_kind_and_shows(false, mode, tactical).0, ARROW_OTHER);
            }
        }
        assert_eq!((ARROW_PARTY, ARROW_OTHER), (0, 1));
    }

    /// 0x007652D6-0x007652E6: another creature's arrow shows in combat (mode 1) and in no other mode; its branch makes no
    /// slot 0x3C call, so tactical or not it is the same.
    #[test]
    fn offscreen_indicator_floaty_update_0x00765210_an_others_arrow_shows_only_in_combat() {
        for mode in MODES {
            for tactical in [false, true] {
                assert_eq!(
                    arrow_kind_and_shows(false, mode, tactical).1,
                    mode == GameMode::Combat,
                    "{mode:?} {tactical}"
                );
            }
        }
    }

    /// 0x00765299-0x007652BE: a party member's arrow shows only in combat with the tactical camera.
    #[test]
    fn offscreen_indicator_floaty_update_0x00765210_a_party_arrow_needs_combat_and_the_tactical_view() {
        for mode in MODES {
            for tactical in [false, true] {
                assert_eq!(
                    arrow_kind_and_shows(true, mode, tactical).1,
                    mode == GameMode::Combat && tactical,
                    "{mode:?} {tactical}"
                );
            }
        }
    }

    /// 0x007652C0-0x007652C8: an arrow that does not show is hidden once if it was shown; one hidden queues nothing.
    #[test]
    fn offscreen_indicator_floaty_update_0x00765210_an_arrow_not_showing_is_hidden_once() {
        let mut layer = FloatyLayer::default();
        let scene = Pointing::new(Some((ARROW_PARTY, false, (1, 2))));
        let id = party_arrow(&mut layer, &scene);
        assert!(layer.pass(0.1, &scene).hide_ids.is_empty(), "never shown");
        scene.set(Some((ARROW_PARTY, true, (1, 2))));
        layer.pass(0.1, &scene);
        scene.set(Some((ARROW_PARTY, false, (1, 2))));
        let b = layer.pass(0.1, &scene);
        assert_eq!(b.hide_ids, [id]);
        assert!(b.offscreen_ids.is_empty());
        assert!(layer.pass(0.1, &scene).hide_ids.is_empty());
    }

    /// 0x007652E8-0x007652F0: an arrow that shows is shown once if it was hidden.
    #[test]
    fn offscreen_indicator_floaty_update_0x00765210_an_arrow_showing_is_shown_once() {
        let mut layer = FloatyLayer::default();
        let scene = Pointing::new(Some((ARROW_PARTY, true, (1, 2))));
        let id = party_arrow(&mut layer, &scene);
        assert_eq!(layer.pass(0.1, &scene).show_ids, [id]);
        assert!(layer.pass(0.1, &scene).show_ids.is_empty());
    }

    /// 0x007652F5-0x0076530A: a showing arrow sends only when x or y differs from the last place sent; a new type alone
    /// sends nothing.
    #[test]
    fn offscreen_indicator_floaty_update_0x00765210_sent_only_when_the_place_changes() {
        let mut layer = FloatyLayer::default();
        let scene = Pointing::new(Some((ARROW_PARTY, true, (1, 2))));
        let id = party_arrow(&mut layer, &scene);
        assert_eq!(layer.pass(0.1, &scene).offscreen_ids, [id]);
        assert!(layer.pass(0.1, &scene).offscreen_ids.is_empty(), "the same place");
        scene.set(Some((ARROW_OTHER, true, (1, 2))));
        assert!(layer.pass(0.1, &scene).offscreen_ids.is_empty(), "the type alone");
        for place in [(7, 2), (7, 8)] {
            scene.set(Some((ARROW_OTHER, true, place)));
            let b = layer.pass(0.1, &scene);
            assert_eq!(b.offscreen_ids, [id], "{place:?}");
            assert_eq!((b.offscreen_xs[0], b.offscreen_ys[0]), place);
            assert!(layer.pass(0.1, &scene).offscreen_ids.is_empty(), "stored once sent");
        }
    }

    /// 0x0076530D-0x00765343: a send appends the floaty's own id, the type, x and y to the four lists in step.
    #[test]
    fn offscreen_indicator_floaty_update_0x00765210_a_send_fills_the_four_lists_in_step() {
        let mut layer = FloatyLayer::default();
        let scene = Pointing::new(Some((ARROW_OTHER, true, (-5, 300))));
        layer.add_message_floaty(3, "a", 0, WHITE, 9.0, None).unwrap();
        layer.set_offscreen_indicator_floaty(5, true);
        layer.set_offscreen_indicator_floaty(6, true);
        let ids = [
            layer.find(5, Kind::Offscreen).unwrap(),
            layer.find(6, Kind::Offscreen).unwrap(),
        ];
        layer.pass(0.1, &scene);
        let b = layer.pass(0.1, &scene);
        assert_eq!(b.offscreen_ids, ids);
        assert_eq!(b.offscreen_types, [ARROW_OTHER; 2]);
        assert_eq!(b.offscreen_xs, [-5, -5]);
        assert_eq!(b.offscreen_ys, [300, 300]);
    }

    /// 0x007652C0-0x007652D3: a hidden arrow neither sends nor stores its place, so shown again it sends only a place that
    /// differs from the one last sent.
    #[test]
    fn offscreen_indicator_floaty_update_0x00765210_a_hidden_arrow_does_not_store_its_place() {
        let mut layer = FloatyLayer::default();
        let scene = Pointing::new(Some((ARROW_PARTY, true, (1, 2))));
        let id = party_arrow(&mut layer, &scene);
        layer.pass(0.1, &scene);
        scene.set(Some((ARROW_PARTY, false, (3, 4))));
        assert!(layer.pass(0.1, &scene).offscreen_ids.is_empty());
        scene.set(Some((ARROW_PARTY, true, (1, 2))));
        let back = layer.pass(0.1, &scene);
        assert_eq!(back.show_ids, [id]);
        assert!(back.offscreen_ids.is_empty(), "the place last sent");
        scene.set(Some((ARROW_PARTY, false, (1, 2))));
        layer.pass(0.1, &scene);
        scene.set(Some((ARROW_PARTY, true, (3, 4))));
        assert_eq!(layer.pass(0.1, &scene).offscreen_ids, [id]);
    }

    /// `OffscreenIndicatorFloaty::Init` (0x00764C30) and 0x007652F5: the last place sent starts at (0, 0), so an arrow
    /// first shown there is shown but sends nothing.
    #[test]
    fn offscreen_indicator_floaty_update_0x00765210_a_first_place_of_0_0_is_not_sent() {
        let mut layer = FloatyLayer::default();
        let scene = Pointing::new(Some((ARROW_PARTY, true, (0, 0))));
        let id = party_arrow(&mut layer, &scene);
        let b = layer.pass(0.1, &scene);
        assert_eq!(b.show_ids, [id]);
        assert!(b.offscreen_ids.is_empty());
    }

    /// 0x0063FB80 / 0x00764760 / 0x00765210: a damage signal makes the damager's arrow for 2 s, renewed by the next; it
    /// sends its type and place, never a position triple.
    #[test]
    fn a_damage_signal_shows_the_damagers_arrow_for_two_seconds() {
        let mut layer = FloatyLayer::default();
        let scene = Still { shows: true };
        layer.signal_damage(9, true);
        let id = layer.find(9, Kind::Offscreen).unwrap();
        layer.pass(0.1, &scene);
        let shown = layer.pass(0.5, &scene);
        assert_eq!(shown.show_ids, [id]);
        assert_eq!(shown.offscreen_types, [1]);
        assert_eq!((shown.offscreen_xs[0], shown.offscreen_ys[0]), (-5, 300));
        assert!(shown.update_ids.is_empty());
        layer.signal_damage(9, true);
        assert_eq!(layer.find(9, Kind::Offscreen), Some(id));
        layer.pass(1.9, &scene);
        assert!(layer.floaties.contains_key(&id), "renewed");
        let gone = layer.pass(0.2, &scene);
        assert_eq!(gone.destroy_ids, [id]);
    }

    /// 0x0063FB96 / 0x0063FC75: a damager with no arrow gets one, an off-screen floaty of its own, its create queued.
    #[test]
    fn signal_damage_0x0063fb80_a_damager_without_an_arrow_gets_one() {
        let mut layer = FloatyLayer::default();
        layer.signal_damage(9, true);
        assert_eq!(layer.floaties.len(), 1);
        let (&id, f) = layer.floaties.iter().next().unwrap();
        assert_eq!((f.owner, f.kind), (9, Kind::Offscreen));
        assert_eq!(layer.batch.create_ids, [id]);
        assert_eq!(layer.batch.create_symbols, [Kind::Offscreen.symbol()]);
    }

    /// 0x0063FBD9-0x0063FC73: a damager's arrow is found again: no second one, no id spent, no create queued.
    #[test]
    fn signal_damage_0x0063fb80_the_damagers_arrow_is_kept() {
        let mut layer = FloatyLayer::default();
        layer.signal_damage(9, true);
        let id = layer.find(9, Kind::Offscreen).unwrap();
        layer.signal_damage(9, true);
        layer.signal_damage(9, false);
        assert_eq!(layer.floaties.len(), 1);
        assert_eq!(layer.batch.create_ids, [id]);
        assert_eq!(layer.add_floaty(1, Kind::Icon), id + 1);
    }

    /// 0x0063FBD9 (the owner) and 0x0063FC0A (`IsKind(5)`): another owner's arrow and the damager's other floaties are not
    /// its arrow, so one is made.
    #[test]
    fn signal_damage_0x0063fb80_only_the_damagers_own_arrow_is_found() {
        let mut layer = FloatyLayer::default();
        let others = layer.add_floaty(2, Kind::Offscreen);
        layer.show_floaty_icon(9, "PlotGiver");
        layer.add_message_floaty(9, "x", 0, WHITE, 0.5, None).unwrap();
        layer.ensure_bar(9);
        layer.signal_damage(9, true);
        let id = layer.find(9, Kind::Offscreen).unwrap();
        assert_ne!(id, others);
        assert_eq!(
            layer.floaties[&others].lifetime, -1.0,
            "the other owner's arrow is not signalled"
        );
        assert_eq!(layer.floaties.values().filter(|f| f.kind == Kind::Offscreen).count(), 2);
    }

    /// 0x0063FCD8 / `OnSignalDamage` 0x0076477C: a hostile damager's arrow, made or found, gets SIGNAL_SECONDS of life,
    /// set again at each signal.
    #[test]
    fn signal_damage_0x0063fb80_a_hostiles_arrow_gets_two_seconds() {
        let mut layer = FloatyLayer::default();
        layer.signal_damage(9, true);
        let id = layer.find(9, Kind::Offscreen).unwrap();
        assert_eq!(layer.floaties[&id].lifetime, SIGNAL_SECONDS);
        layer.floaties.get_mut(&id).unwrap().lifetime = 0.5;
        layer.signal_damage(9, true);
        assert_eq!(layer.floaties[&id].lifetime, SIGNAL_SECONDS);
        // A party member's arrow (made without a lifetime) found by a hostile signal gets one too.
        layer.set_offscreen_indicator_floaty(5, true);
        let member = layer.find(5, Kind::Offscreen).unwrap();
        layer.signal_damage(5, true);
        assert_eq!(layer.floaties[&member].lifetime, SIGNAL_SECONDS);
    }

    /// 0x00764774: a damager not hostile still gets its arrow found or made, its lifetime left as it was (-1 for a new
    /// one, never running out).
    #[test]
    fn signal_damage_0x0063fb80_a_non_hostiles_arrow_keeps_its_lifetime() {
        let mut layer = FloatyLayer::default();
        layer.signal_damage(9, false);
        let id = layer.find(9, Kind::Offscreen).unwrap();
        assert_eq!(layer.floaties[&id].lifetime, -1.0);
        layer.floaties.get_mut(&id).unwrap().lifetime = 0.5;
        layer.signal_damage(9, false);
        assert_eq!(layer.floaties[&id].lifetime, 0.5);
    }

    /// 0x0076476D-0x0076477C: a hostile damager's arrow is given SIGNAL_SECONDS of life, so it lasts that long from the
    /// signal and is then removed.
    #[test]
    fn offscreen_indicator_floaty_on_signal_damage_0x00764760_a_hostiles_arrow_lasts_two_seconds() {
        let mut layer = FloatyLayer::default();
        let scene = Still { shows: true };
        layer.signal_damage(9, true);
        let id = layer.find(9, Kind::Offscreen).unwrap();
        assert_eq!(layer.floaties[&id].lifetime, SIGNAL_SECONDS);
        layer.pass(0.0, &scene);
        layer.pass(SIGNAL_SECONDS - 0.25, &scene);
        assert!(layer.floaties.contains_key(&id), "still within its 2 s");
        let gone = layer.pass(0.5, &scene);
        assert_eq!(gone.destroy_ids, [id]);
        assert!(!layer.floaties.contains_key(&id));
    }

    /// 0x00764776-0x0076477C: the lifetime is set, not added to: whatever was left (a little, more than 2 s, or none at
    /// -1, a party member's arrow) becomes exactly SIGNAL_SECONDS, and the untimed arrow then runs out.
    #[test]
    fn offscreen_indicator_floaty_on_signal_damage_0x00764760_each_signal_sets_exactly_two_seconds() {
        let mut layer = FloatyLayer::default();
        let scene = Still { shows: true };
        layer.signal_damage(9, true);
        let id = layer.find(9, Kind::Offscreen).unwrap();
        for left in [0.3, 1.0, 7.0] {
            layer.floaties.get_mut(&id).unwrap().lifetime = left;
            layer.signal_damage(9, true);
            assert_eq!(layer.floaties[&id].lifetime, SIGNAL_SECONDS, "{left}");
        }
        layer.set_offscreen_indicator_floaty(5, true);
        let member = layer.arrows[&5];
        assert_eq!(layer.floaties[&member].lifetime, -1.0);
        layer.signal_damage(5, true);
        assert_eq!(layer.floaties[&member].lifetime, SIGNAL_SECONDS);
        layer.pass(0.0, &scene);
        let gone = layer.pass(SIGNAL_SECONDS + 0.5, &scene);
        assert!(gone.destroy_ids.contains(&member));
    }

    /// 0x00764774: a damager whose IsHostile byte is clear leaves its arrow's lifetime alone: an untimed one stays untimed
    /// and outlives any wait, and a timed one keeps what it had left.
    #[test]
    fn offscreen_indicator_floaty_on_signal_damage_0x00764760_a_non_hostile_leaves_the_lifetime() {
        let mut layer = FloatyLayer::default();
        let scene = Still { shows: true };
        layer.set_offscreen_indicator_floaty(5, true);
        let member = layer.arrows[&5];
        layer.signal_damage(5, false);
        assert_eq!(layer.floaties[&member].lifetime, -1.0);
        layer.pass(0.0, &scene);
        layer.pass(SIGNAL_SECONDS * 10.0, &scene);
        assert!(layer.floaties.contains_key(&member), "never runs out");

        layer.signal_damage(9, true);
        let id = layer.find(9, Kind::Offscreen).unwrap();
        layer.floaties.get_mut(&id).unwrap().lifetime = 0.75;
        layer.signal_damage(9, false);
        assert_eq!(layer.floaties[&id].lifetime, 0.75);
    }

    /// 0x007647D0-0x007647D9: a destroyed floaty files its own id, the one its create was queued with, in the destroy
    /// batch the movie is given.
    #[test]
    fn floaty_queue_destroy_0x007647d0_files_the_floatys_own_id() {
        let mut layer = FloatyLayer::default();
        layer.add_floaty(1, Kind::Icon);
        let id = layer.add_floaty(2, Kind::Stats);
        assert_eq!(layer.batch.create_ids.last(), Some(&id));
        layer.remove_floaty(id);
        assert_eq!(layer.batch.destroy_ids, [id]);
    }

    /// 0x007647D9: the id is appended: what the batch held is kept and several destroys queue in their order.
    #[test]
    fn floaty_queue_destroy_0x007647d0_appends_in_destroy_order() {
        let mut layer = FloatyLayer::default();
        let a = layer.add_floaty(1, Kind::Icon);
        let b = layer.add_floaty(2, Kind::Stats);
        let c = layer.add_floaty(3, Kind::Offscreen);
        layer.remove_floaty(c);
        layer.remove_floaty(a);
        layer.remove_floaty(b);
        assert_eq!(layer.batch.destroy_ids, [c, a, b]);
    }

    /// 0x007647D0-0x007647DE: a destroy writes the destroy list alone: no create, show, update or kind data is queued.
    #[test]
    fn floaty_queue_destroy_0x007647d0_writes_only_the_destroy_list() {
        let mut layer = FloatyLayer::default();
        let id = layer.add_floaty(1, Kind::Icon);
        let before = layer.batch.clone();
        layer.remove_floaty(id);
        let after = &layer.batch;
        assert_eq!(after.destroy_ids, [id]);
        assert_eq!(after.create_ids, before.create_ids);
        assert_eq!(after.create_symbols, before.create_symbols);
        assert_eq!(after.show_ids, before.show_ids);
        assert_eq!(after.update_ids, before.update_ids);
        assert_eq!(after.update_values, before.update_values);
        assert_eq!(after.icon_ids, before.icon_ids);
        assert_eq!(after.offscreen_ids, before.offscreen_ids);
        assert_eq!(after.stats_ids, before.stats_ids);
        assert_eq!(after.message_ids, before.message_ids);
    }

    /// 0x00764C7A: the debug text is created as symbol 5, its kind 6 less one, each kind's Init rule; no floaty of another
    /// kind is created as symbol 5 (stats 0, message 1, icon 2, action bar 3, arrow 4).
    #[test]
    fn debug_world_space_text_floaty_init_0x00764c60_symbol_5_is_the_debug_texts_alone() {
        let mut layer = FloatyLayer::default();
        for kind in KINDS {
            layer.add_floaty(1, kind);
        }
        assert_eq!(layer.batch.create_symbols, [0, 1, 2, 3, 4]);
        assert!(!layer.batch.create_symbols.contains(&5));
        for kind in KINDS {
            assert_eq!(kind.symbol(), kind as i32 - 1);
        }
    }

    /// The icon floaties of an owner, in id order.
    fn icons_of(layer: &FloatyLayer, owner: u32) -> Vec<u32> {
        layer
            .floaties
            .iter()
            .filter(|(_, f)| f.owner == owner && f.kind == Kind::Icon)
            .map(|(id, _)| *id)
            .collect()
    }

    /// 0x007645D2-0x007645D7: a stats floaty is of kind 1, and a lookup by that kind finds it.
    #[test]
    fn stats_floaty_is_kind_0x007645d0_a_stats_floaty_is_kind_1() {
        assert_eq!(Kind::Stats as i32, 1);
        let mut layer = FloatyLayer::default();
        layer.set_stats_floaty(7, true);
        let id = layer.stats[&7];
        assert_eq!(layer.find(7, Kind::Stats), Some(id));
        assert_eq!(layer.floaties[&id].kind, Kind::Stats);
    }

    /// 0x007645D7: a stats floaty is of no other kind: no lookup by another kind finds it, it counts as none of the owner's
    /// messages and a damage signal does not take it for the owner's arrow.
    #[test]
    fn stats_floaty_is_kind_0x007645d0_a_stats_floaty_is_no_other_kind() {
        let mut layer = FloatyLayer::default();
        layer.set_stats_floaty(7, true);
        let stats = layer.stats[&7];
        for kind in [Kind::Message, Kind::Icon, Kind::ActionBar, Kind::Offscreen] {
            assert_eq!(layer.find(7, kind), None, "{kind:?}");
        }
        messages(&mut layer, 7, MESSAGES_PER_OWNER);
        assert!(layer.add_message_floaty(7, "x", 0, WHITE, 0.5, None).is_none());
        layer.signal_damage(7, true);
        let arrow = layer.find(7, Kind::Offscreen).unwrap();
        assert_ne!(arrow, stats);
        assert_eq!(
            layer.floaties[&stats].lifetime, -1.0,
            "the stats floaty is not signalled"
        );
    }

    /// 0x007645F2-0x007645F7: a message floaty is of kind 2, and a lookup by that kind finds it.
    #[test]
    fn message_floaty_is_kind_0x007645f0_a_message_floaty_is_kind_2() {
        assert_eq!(Kind::Message as i32, 2);
        let mut layer = FloatyLayer::default();
        let id = layer.add_message_floaty(7, "a", 0, WHITE, 0.5, None).unwrap();
        assert_eq!(layer.find(7, Kind::Message), Some(id));
        assert_eq!(layer.floaties[&id].kind, Kind::Message);
    }

    /// 0x007645F7: a message floaty is of no other kind: no lookup by another kind finds it, and a damage signal does
    /// not take it for the owner's arrow.
    #[test]
    fn message_floaty_is_kind_0x007645f0_a_message_floaty_is_no_other_kind() {
        let mut layer = FloatyLayer::default();
        let message = layer.add_message_floaty(7, "a", 0, WHITE, 0.5, None).unwrap();
        for kind in [Kind::Stats, Kind::Icon, Kind::ActionBar, Kind::Offscreen] {
            assert_eq!(layer.find(7, kind), None, "{kind:?}");
        }
        let lifetime = layer.floaties[&message].lifetime;
        layer.signal_damage(7, true);
        let arrow = layer.find(7, Kind::Offscreen).unwrap();
        assert_ne!(arrow, message);
        assert_eq!(
            layer.floaties[&message].lifetime, lifetime,
            "the message floaty is not signalled"
        );
    }

    /// 0x00764606-0x00764609: a message has the style it was set with, so a description message is the owner's
    /// description and a second one is refused.
    #[test]
    fn message_floaty_has_style_0x00764600_a_message_has_its_own_style() {
        let mut layer = FloatyLayer::default();
        for (owner, style) in [0, STYLE_HIT, STYLE_CRITICAL, STYLE_AMBIENT, STYLE_DESCRIPTION]
            .into_iter()
            .enumerate()
        {
            let id = layer
                .add_message_floaty(owner as u32 + 1, "a", style, WHITE, 0.5, None)
                .unwrap();
            assert_eq!(layer.floaties[&id].style, style);
        }
        assert!(has_description_floaty(&mut layer, 5));
    }

    /// 0x00764609: a message has no style but its own: an owner's messages of every other style are no description, and
    /// a description is still taken.
    #[test]
    fn message_floaty_has_style_0x00764600_a_message_has_no_other_style() {
        let mut layer = FloatyLayer::default();
        for style in [0, STYLE_HIT, STYLE_CRITICAL, STYLE_AMBIENT] {
            layer.add_message_floaty(1, "a", style, WHITE, 0.5, None).unwrap();
        }
        assert!(
            layer
                .add_message_floaty(1, "d", STYLE_DESCRIPTION, WHITE, 0.5, None)
                .is_some()
        );
    }

    /// 0x00764622-0x00764627: an icon floaty is of kind 3, and a lookup by that kind finds it.
    #[test]
    fn icon_floaty_is_kind_0x00764620_an_icon_floaty_is_kind_3() {
        assert_eq!(Kind::Icon as i32, 3);
        let mut layer = FloatyLayer::default();
        layer.show_floaty_icon(7, "PlotGiver");
        let id = layer.find(7, Kind::Icon).unwrap();
        assert_eq!(layer.floaties[&id].kind, Kind::Icon);
    }

    /// 0x00764627: an icon floaty is of no other kind: no lookup by another kind finds it, it counts as none of the
    /// owner's messages, and a damage signal does not take it for the owner's arrow.
    #[test]
    fn icon_floaty_is_kind_0x00764620_an_icon_floaty_is_no_other_kind() {
        let mut layer = FloatyLayer::default();
        layer.show_floaty_icon(7, "PlotGiver");
        let icon = layer.find(7, Kind::Icon).unwrap();
        for kind in [Kind::Stats, Kind::Message, Kind::ActionBar, Kind::Offscreen] {
            assert_eq!(layer.find(7, kind), None, "{kind:?}");
        }
        messages(&mut layer, 7, MESSAGES_PER_OWNER);
        assert!(layer.add_message_floaty(7, "x", 0, WHITE, 0.5, None).is_none());
        layer.signal_damage(7, true);
        assert_ne!(layer.find(7, Kind::Offscreen).unwrap(), icon);
        assert_eq!(layer.floaties[&icon].kind, Kind::Icon);
    }

    /// 0x00764642-0x00764647: an action-bar floaty is of kind 4, and a lookup by that kind finds it.
    #[test]
    fn action_bar_floaty_is_kind_0x00764640_an_action_bar_floaty_is_kind_4() {
        assert_eq!(Kind::ActionBar as i32, 4);
        let mut layer = FloatyLayer::default();
        layer.ensure_bar(7);
        let id = layer.bars[&7];
        assert_eq!(layer.find(7, Kind::ActionBar), Some(id));
        assert_eq!(layer.floaties[&id].kind, Kind::ActionBar);
    }

    /// 0x00764647: an action-bar floaty is of no other kind: no lookup by another kind finds it, it counts as none of
    /// the owner's messages, and a damage signal does not take it for the owner's arrow.
    #[test]
    fn action_bar_floaty_is_kind_0x00764640_an_action_bar_floaty_is_no_other_kind() {
        let mut layer = FloatyLayer::default();
        layer.ensure_bar(7);
        let bar = layer.bars[&7];
        for kind in [Kind::Stats, Kind::Message, Kind::Icon, Kind::Offscreen] {
            assert_eq!(layer.find(7, kind), None, "{kind:?}");
        }
        messages(&mut layer, 7, MESSAGES_PER_OWNER);
        assert!(layer.add_message_floaty(7, "x", 0, WHITE, 0.5, None).is_none());
        layer.signal_damage(7, true);
        assert_ne!(layer.find(7, Kind::Offscreen).unwrap(), bar);
        assert_eq!(layer.floaties[&bar].kind, Kind::ActionBar);
    }

    /// 0x00764662-0x00764667: an offscreen-indicator floaty is of kind 5: a lookup by that kind finds it, and a damage
    /// signal takes the owner's arrow rather than making another.
    #[test]
    fn offscreen_indicator_floaty_is_kind_0x00764660_an_arrow_is_kind_5() {
        assert_eq!(Kind::Offscreen as i32, 5);
        let mut layer = FloatyLayer::default();
        layer.set_offscreen_indicator_floaty(7, true);
        let id = layer.arrows[&7];
        assert_eq!(layer.find(7, Kind::Offscreen), Some(id));
        assert_eq!(layer.floaties[&id].kind, Kind::Offscreen);
        layer.signal_damage(7, true);
        assert_eq!(layer.find(7, Kind::Offscreen), Some(id));
        assert_eq!(layer.floaties.values().filter(|f| f.kind == Kind::Offscreen).count(), 1);
    }

    /// 0x00764667: an offscreen-indicator floaty is of no other kind: no lookup by another kind finds it, and it counts
    /// as none of the owner's messages.
    #[test]
    fn offscreen_indicator_floaty_is_kind_0x00764660_an_arrow_is_no_other_kind() {
        let mut layer = FloatyLayer::default();
        layer.set_offscreen_indicator_floaty(7, true);
        let arrow = layer.arrows[&7];
        for kind in [Kind::Stats, Kind::Message, Kind::Icon, Kind::ActionBar] {
            assert_eq!(layer.find(7, kind), None, "{kind:?}");
        }
        messages(&mut layer, 7, MESSAGES_PER_OWNER);
        assert!(layer.add_message_floaty(7, "x", 0, WHITE, 0.5, None).is_none());
        assert_eq!(layer.floaties[&arrow].kind, Kind::Offscreen);
    }

    /// 0x007646E2-0x007646E7: kind 6 is the debug text's alone: every kind Paragon makes has its own number, 1 to 5,
    /// and none is 6.
    #[test]
    fn debug_world_space_text_floaty_is_kind_0x007646e0_kind_6_is_the_debug_texts_alone() {
        let numbers: Vec<i32> = KINDS.iter().map(|&k| k as i32).collect();
        assert_eq!(numbers, [1, 2, 3, 4, 5]);
        assert!(!numbers.contains(&6));
    }

    /// 0x007646E7: kinds 1 to 5 are not the debug text's: a floaty of each made in one owner's layer is found by its own
    /// kind alone, so no floaty of those kinds stands for kind 6.
    #[test]
    fn debug_world_space_text_floaty_is_kind_0x007646e0_the_debug_text_is_no_other_kind() {
        let mut layer = FloatyLayer::default();
        let ids: Vec<u32> = KINDS.iter().map(|&k| layer.add_floaty(7, k)).collect();
        for (&kind, &id) in KINDS.iter().zip(&ids) {
            assert_eq!(layer.find(7, kind), Some(id), "{kind:?}");
            assert_eq!(layer.floaties[&id].kind as i32, kind as i32);
            assert_ne!(layer.floaties[&id].kind as i32, 6);
        }
        assert_eq!(layer.floaties.len(), KINDS.len());
    }

    /// A world with `n` creatures in area 1, their ids.
    fn area_creatures(w: &mut paragon_core::World, n: usize) -> Vec<u32> {
        (0..n)
            .map(|i| w.add(ObjectType::Creature, &format!("c{i}"), "", 1, [0.0; 3]))
            .collect()
    }

    /// 0x00725250-0x00725284 into `ShowFloatyIcon`: an object that has its icon has it remade at the show, the old one
    /// hidden and destroyed and a new one under a new id, queued with its name, though the icon is the same.
    #[test]
    fn on_show_0x00725200_an_icon_is_remade_under_a_new_id() {
        let mut w = paragon_core::World::default();
        let c = area_creatures(&mut w, 1)[0];
        let mut layer = FloatyLayer::default();
        layer.show_floaty_icon(c, "PlotGiver");
        let old = icons_of(&layer, c);
        layer.batch = Batch::default();
        layer.on_show(&w, Some(1), |_, _| "PlotGiver");
        let new = icons_of(&layer, c);
        assert_eq!(new.len(), 1);
        assert_ne!(new, old);
        assert_eq!(layer.batch.hide_ids, old);
        assert_eq!(layer.batch.destroy_ids, old);
        assert_eq!(layer.batch.create_ids, new);
        assert_eq!(layer.batch.icon_ids, new);
        assert_eq!(layer.batch.icon_names, ["PlotGiver"]);
    }

    /// UpdatePlotMarker's empty string (0x006979EF-0x00697A2C) into `ShowFloatyIcon`: an object that should have none loses
    /// the icon it had and is given none.
    #[test]
    fn on_show_0x00725200_an_object_without_an_icon_loses_its_own() {
        let mut w = paragon_core::World::default();
        let c = area_creatures(&mut w, 1)[0];
        let mut layer = FloatyLayer::default();
        layer.show_floaty_icon(c, "PlotDestination");
        let old = icons_of(&layer, c);
        layer.batch = Batch::default();
        layer.on_show(&w, Some(1), |_, _| "");
        assert!(icons_of(&layer, c).is_empty());
        assert_eq!(layer.batch.destroy_ids, old);
        assert!(layer.batch.create_ids.is_empty());
    }

    /// 0x006979E0-0x00697A44: none out of the world, with PlotAssist off or in the party; else a destination's
    /// `PlotDestination` over a giver's `PlotGiver`; neither none.
    #[test]
    fn on_show_0x00725200_a_destination_wins_over_a_giver() {
        assert_eq!(plot_icon(true, true, false, true, true), "PlotDestination");
        assert_eq!(plot_icon(true, true, false, true, false), "PlotDestination");
        assert_eq!(plot_icon(true, true, false, false, true), "PlotGiver");
        assert_eq!(plot_icon(true, true, false, false, false), "");
        assert_eq!(plot_icon(false, true, false, true, true), "", "not in the world");
        assert_eq!(plot_icon(true, false, false, true, true), "", "PlotAssist off");
        assert_eq!(plot_icon(true, true, true, true, true), "", "in the party");
    }

    /// 0x0072522F-0x00725239: only the controlled creature's area's objects are given their markers: another area's keep
    /// their icons and are given none.
    #[test]
    fn on_show_0x00725200_other_areas_objects_are_left_alone() {
        let mut w = paragon_core::World::default();
        let here = area_creatures(&mut w, 1)[0];
        let there = w.add(ObjectType::Creature, "far", "", 2, [0.0; 3]);
        let mut layer = FloatyLayer::default();
        layer.show_floaty_icon(there, "PlotGiver");
        let kept = icons_of(&layer, there);
        layer.on_show(&w, Some(1), |_, _| "PlotGiver");
        assert_eq!(icons_of(&layer, there), kept);
        assert_eq!(icons_of(&layer, here).len(), 1);
        assert!(!layer.batch.destroy_ids.iter().any(|id| kept.contains(id)));
    }

    /// 0x00725250-0x00725289: the walk goes to the list's end, so every object of the area is given its marker at one show.
    #[test]
    fn on_show_0x00725200_every_object_of_the_area_is_given_its_marker() {
        let mut w = paragon_core::World::default();
        let all = area_creatures(&mut w, 4);
        let placeable = w.add(ObjectType::Placeable, "chest", "", 1, [0.0; 3]);
        let mut layer = FloatyLayer::default();
        layer.on_show(&w, Some(1), |_, _| "PlotGiver");
        for id in all.iter().chain([&placeable]) {
            assert_eq!(icons_of(&layer, *id).len(), 1, "{id}");
        }
    }

    /// The show leaves the markers' record as it gave it: the next frame's markers find each icon unchanged and do not make
    /// it a second time.
    #[test]
    fn on_show_0x00725200_the_markers_record_what_it_gave() {
        let mut w = paragon_core::World::default();
        let c = area_creatures(&mut w, 1)[0];
        let mut layer = FloatyLayer::default();
        layer.on_show(&w, Some(1), |_, _| "PlotGiver");
        assert_eq!(layer.plot.get(&c).map(String::as_str), Some("PlotGiver"));
        assert_eq!(layer.plot_area, Some(1));
    }

    /// 0x0063FCF0: the owner's icon is removed first (RemoveFloaty 0x0063DD00 at 0x0063FDE4): hidden and destroyed.
    #[test]
    fn show_floaty_icon_0x0063fcf0_removes_the_owners_icon() {
        let mut layer = FloatyLayer::default();
        layer.show_floaty_icon(5, "PlotGiver");
        let first = layer.find(5, Kind::Icon).unwrap();
        layer.pass(0.1, &Still { shows: true });
        layer.show_floaty_icon(5, "PlotGiver");
        assert!(!layer.floaties.contains_key(&first));
        let batch = layer.pass(0.1, &Still { shows: true });
        assert!(batch.hide_ids.contains(&first));
        assert_eq!(batch.destroy_ids, [first]);
    }

    /// 0x0063FCF0 stops at the first icon of the owner in id order (the jump to 0x0063FDE9 after the removal): of two, the
    /// lower id goes and the higher stays.
    #[test]
    fn show_floaty_icon_0x0063fcf0_removes_only_the_lowest_id_icon() {
        let mut layer = FloatyLayer::default();
        let low = layer.add_floaty(5, Kind::Icon);
        let high = layer.add_floaty(5, Kind::Icon);
        layer.pass(0.1, &Still { shows: true });
        layer.show_floaty_icon(5, "");
        assert_eq!(icons_of(&layer, 5), [high]);
        let batch = layer.pass(0.1, &Still { shows: true });
        assert_eq!(batch.destroy_ids, [low]);
    }

    /// Only an icon (IsKind 3 at 0x0063FD7A) of this owner (the compare at 0x0063FD49) is removed: the owner's message and
    /// another owner's icon stay.
    #[test]
    fn show_floaty_icon_0x0063fcf0_leaves_other_kinds_and_owners() {
        let mut layer = FloatyLayer::default();
        let message = layer
            .add_message_floaty(5, "Hello", STYLE_DESCRIPTION, 0xFFFFFF, 2.0, None)
            .unwrap();
        layer.show_floaty_icon(6, "PlotGiver");
        let other = layer.find(6, Kind::Icon).unwrap();
        layer.pass(0.1, &Still { shows: true });
        layer.show_floaty_icon(5, "");
        assert!(layer.floaties.contains_key(&message));
        assert_eq!(icons_of(&layer, 6), [other]);
        let batch = layer.pass(0.1, &Still { shows: true });
        assert!(!batch.destroy_ids.contains(&message) && !batch.destroy_ids.contains(&other));
    }

    /// 0x007651F0-0x007651F9: each icon's own id is appended to the icon ids, in the order the icons are set; another
    /// kind's floaty made between them adds nothing there.
    #[test]
    fn set_icon_0x007651f0_appends_the_icons_own_id() {
        let mut layer = FloatyLayer::default();
        layer.show_floaty_icon(5, "PlotGiver");
        let first = layer.find(5, Kind::Icon).unwrap();
        let message = layer.add_message_floaty(5, "a", 0, WHITE, 0.5, None).unwrap();
        layer.show_floaty_icon(6, "Merchant");
        let second = layer.find(6, Kind::Icon).unwrap();
        let batch = layer.pass(0.1, &Still { shows: true });
        assert_eq!(batch.icon_ids, [first, second]);
        assert!(!batch.icon_ids.contains(&message));
    }

    /// 0x007651FE-0x00765203: the name given is appended as given (case and spaces kept), in step with its id.
    #[test]
    fn set_icon_0x007651f0_appends_the_name_as_given() {
        let mut layer = FloatyLayer::default();
        layer.show_floaty_icon(5, " Plot Giver ");
        layer.show_floaty_icon(6, "merchant");
        let ids = [layer.find(5, Kind::Icon).unwrap(), layer.find(6, Kind::Icon).unwrap()];
        let batch = layer.pass(0.1, &Still { shows: true });
        assert_eq!(batch.icon_ids, ids);
        assert_eq!(batch.icon_names, [" Plot Giver ", "merchant"]);
    }

    /// A name makes an icon floaty (AddFloaty(owner, 3) at 0x0063FDFC) with a new id every call, its name queued under
    /// that id (SetIcon 0x007651F0 through vtable +0x18).
    #[test]
    fn show_floaty_icon_0x0063fcf0_makes_a_new_icon_each_call() {
        let mut layer = FloatyLayer::default();
        layer.show_floaty_icon(5, "PlotGiver");
        let first = layer.find(5, Kind::Icon).unwrap();
        layer.show_floaty_icon(5, "PlotGiver");
        let second = layer.find(5, Kind::Icon).unwrap();
        assert_ne!(first, second);
        assert_eq!(icons_of(&layer, 5), [second]);
        let batch = layer.pass(0.1, &Still { shows: true });
        assert_eq!(batch.create_ids, [first, second]);
        assert_eq!(batch.create_symbols, [Kind::Icon.symbol(), Kind::Icon.symbol()]);
        assert_eq!(batch.icon_ids, [first, second]);
        assert_eq!(batch.icon_names, ["PlotGiver", "PlotGiver"]);
    }

    /// An empty name (length tested at 0x0063FDED) only removes: no floaty made, no name queued.
    #[test]
    fn show_floaty_icon_0x0063fcf0_an_empty_name_only_removes() {
        let mut layer = FloatyLayer::default();
        layer.show_floaty_icon(5, "PlotGiver");
        let first = layer.find(5, Kind::Icon).unwrap();
        layer.pass(0.1, &Still { shows: true });
        layer.show_floaty_icon(5, "");
        assert_eq!(layer.find(5, Kind::Icon), None);
        let batch = layer.pass(0.1, &Still { shows: true });
        assert_eq!(batch.destroy_ids, [first]);
        assert!(batch.create_ids.is_empty());
        assert!(batch.icon_ids.is_empty() && batch.icon_names.is_empty());
    }

    /// No icon to remove (an empty layer, 0x0063FD06): nothing destroyed, the icon still made.
    #[test]
    fn show_floaty_icon_0x0063fcf0_without_an_icon_only_adds() {
        let mut layer = FloatyLayer::default();
        layer.show_floaty_icon(5, "PlotGiver");
        let id = layer.find(5, Kind::Icon).unwrap();
        let batch = layer.pass(0.1, &Still { shows: true });
        assert!(batch.destroy_ids.is_empty());
        assert_eq!(batch.icon_ids, [id]);
        assert_eq!(batch.icon_names, ["PlotGiver"]);
    }

    /// 0x006960C0: the line from inside the view to a point beyond its right side crosses that side; a point inside crosses
    /// none.
    #[test]
    fn the_arrow_sits_where_the_line_crosses_the_view() {
        // A view looking down -z with 90° sides: x = -z and x = z, y likewise; normals inward.
        let s = std::f32::consts::FRAC_1_SQRT_2;
        let planes = [
            (Vec3::new(-s, 0.0, -s), 0.0),
            (Vec3::new(s, 0.0, -s), 0.0),
            (Vec3::new(0.0, -s, -s), 0.0),
            (Vec3::new(0.0, s, -s), 0.0),
        ];
        let from = Vec3::new(0.0, 0.0, -1.0);
        let hit = edge_crossing(from, Vec3::new(20.0, 0.0, -10.0), &planes).unwrap();
        assert!((hit.x + hit.z).abs() < 1e-4, "{hit}");
        assert!(hit.x > 0.0);
        assert_eq!(edge_crossing(from, Vec3::new(1.0, 1.0, -10.0), &planes), None);
    }

    /// `CCPlaceable::UpdateInteractionMarker` 0x0074CA80 (0x0074CABA): a placeable whose BaseType (+0x638) is 1 has no marker.
    #[test]
    fn a_door_has_no_interaction_marker() {
        assert!(is_door(Some(1)));
        assert!(!is_door(Some(0)));
        assert!(!is_door(None));
    }

    /// `UpdateHighlightedObject` 0x0070D6E0: `SetHighlighted` goes to the cursor object (explore +0xCC) and to no other.
    #[test]
    fn the_highlighted_object_is_the_cursor_object() {
        use crate::input::controls::UnderCursor;
        assert_eq!(highlighted_object(UnderCursor::Object(u32::MAX)), Some(u32::MAX));
        assert_eq!(highlighted_object(UnderCursor::Nothing), None);
    }

    /// 0x006960C0 sums the controller's slots 0x30 and 0x34 (focus and pivot offset): the line starts at the pivot when there is a
    /// controller.
    #[test]
    fn the_arrow_starts_from_the_controllers_pivot() {
        let pivot = Vec3::new(1.0, -1.0, 0.0);
        assert_eq!(indicator_from(Some(pivot), Vec3::ZERO), pivot);
        assert_eq!(indicator_from(None, Vec3::ONE), Vec3::ONE);
    }

    /// The batch's groups go only with something in their first list, in the engine's order.
    #[test]
    fn a_group_goes_only_when_its_first_list_has_something() {
        let mut layer = FloatyLayer::default();
        layer.show_floaty_icon(5, "PlotGiver");
        let batch = layer.pass(0.1, &Still { shows: true });
        let paths: Vec<&str> = batch.arrays().into_iter().map(|(p, _)| p).collect();
        assert_eq!(
            paths,
            [
                "FloatyLayer.BatchCreateIDs",
                "FloatyLayer.BatchCreateSymbolIDs",
                "FloatyLayer.BatchUpdateIconIDs",
                "FloatyLayer.BatchUpdateIconNames"
            ]
        );
    }

    /// 0x00606849-0x00606856: the message's width (+4) and height (+8) become the layer's stage (+0x18, +0x1C).
    #[test]
    fn update_floaty_layer_stage_size_0x00606840_the_message_sets_the_stage() {
        let mut tree = crate::ui::tree::Tree::default();
        stage_size(&mut tree, "GUI.UpdateFloatyLayerStageSize 1920 1080");
        assert_eq!(tree.floaty_stage, Some((1920.0, 1080.0)));
    }

    /// 0x0060684D-0x00606856: the two words are moved as they are, width to width and height to height: no rounding,
    /// no scaling, no swap.
    #[test]
    fn update_floaty_layer_stage_size_0x00606840_the_size_is_copied_as_it_is() {
        let mut tree = crate::ui::tree::Tree::default();
        stage_size(&mut tree, "GUI.UpdateFloatyLayerStageSize 1280.5 720.25");
        let (w, h) = tree.floaty_stage.unwrap();
        assert_eq!(w.to_bits(), 1280.5f32.to_bits());
        assert_eq!(h.to_bits(), 720.25f32.to_bits());
        stage_size(&mut tree, "GUI.UpdateFloatyLayerStageSize 600 800");
        assert_eq!(tree.floaty_stage, Some((600.0, 800.0)));
    }

    /// 0x00606853, 0x00606856: a later message overwrites the stage an earlier one set.
    #[test]
    fn update_floaty_layer_stage_size_0x00606840_a_later_message_replaces_the_stage() {
        let mut tree = crate::ui::tree::Tree::default();
        stage_size(&mut tree, "GUI.UpdateFloatyLayerStageSize 1920 1080");
        stage_size(&mut tree, "GUI.UpdateFloatyLayerStageSize 1024 768");
        assert_eq!(tree.floaty_stage, Some((1024.0, 768.0)));
    }
}

#[cfg(test)]
mod creature_height_tests {
    use super::{APPEARANCE_HEIGHT, creature_height};

    /// `CAppearance::SizeFromAprBase` 0x00748A40 (the call at 0x00748AAA): a Height cell of 0 is stored as it is, so the
    /// height is 0; only a missing cell leaves the preset 1.8 (0x3FE66666) that `SetHeight` is given.
    #[test]
    fn size_from_apr_base_0x00748a40_a_found_zero_height_stands() {
        assert_eq!(creature_height(Some(0.0)), 0.0);
        assert_eq!(creature_height(None), APPEARANCE_HEIGHT);
    }
}
