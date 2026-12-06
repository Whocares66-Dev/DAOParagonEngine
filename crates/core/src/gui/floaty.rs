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
//!   mode, an icon or an action bar only with its owner's room in view and the ray from the camera to the place clear; its
//!   stage place and distance, when they change, mark it dirty (`Floaty::Update` 0x00764820). The stats floaty
//!   then sends its flags, name, health and rank when one of the numbers changed (0x00764E40); the arrow sends its type and
//!   the place where the line from the camera crosses the view's edge (0x00765210, 0x006960C0).
//! - **The layer's pass** (0x0063E5B0) counts each owner's messages, updates every floaty not made this frame, removes the
//!   expired, and re-sends a floaty's place, scale and alpha when it is dirty or its stack offset changed: an owner's N
//!   messages stack N (the oldest) down to 1 (the newest). The scale is 1 to 5 m and two thirds from 30 m; the alpha 1. The
//!   lists are then given to the movie as its `FloatyLayer.Batch*` arrays, a group only when its first list has something,
//!   and `FloatyLayer.ProcessBatchUpdates()` once (the host's delivery of [`Batch::arrays`]).
//! - **Who makes them**: the scripts' `DisplayFloatyMessage`, `ShowFloatyIcon`, `SignalDamage` and `DisplayStatusMessage`
//!   ([`FloatyLayer::requests_taken`]); each creature's and placeable's interaction marker, every explore frame (slot 106,
//!   `CCCreature::UpdateInteractionMarker` 0x006A52C0, `CCPlaceable::UpdateInteractionMarker` 0x0074CA80); the party's
//!   arrows (`CCParty::Add` 0x00637560); the plot icons (`CCObject::UpdatePlotMarker` 0x006979A0); the barks
//!   (`CAmbientDialogManager::PlayLine` 0x006FE4A0) ([`FloatyLayer::markers`], [`FloatyLayer::play_line`]).
//!
//! Read in the exe: the hover (+0x42D, `SetHighlighted`) is the cursor object and a creature's body bag with it
//! (`UpdateHighlightedObject` 0x0070D6E0, explore +0xCC, [`crate::input::pick::update_highlighted_object`]), not the
//! glow's mouse-over (+0x42F, `SetHoverObject` 0x0070C040); the object's "in the world" byte (+0x1AC) is its visible byte
//! (`CCObject::SetVisible` 0x0069A950 at 0x0069A985; `UpdatePlotMarker` 0x006979A0 tests it), its going out the removal
//! of its floaties (`~CCObject` 0x0069A1C3); a placeable's +0x638 is its BaseType, 1 for a door, which has no marker (0x0074CABA); a placeable's height (+0x6C8, `GetHeight` 0x00750F80) is written by `InitFields`, `OnModelReady`,
//! `FinishLoad` and the copy (`crate::world::objects::get_height` says how, and where the model's box is not at hand); the area's
//! floaty point (layout +0x550) is the ChunkManager's origin (`World::layout_origin`, `crate::gui::floaty_stats::is_object_near_camera_focus`); `IsInCombat` is
//! `[[+0xC60]] == 1`, the combat word `GetCombatState` (0x0065DDD0) returns, the creature's `combat_state`; the arrow's
//! start is the explore controller's focus plus its pivot offset (0x006960C0: slots 0x30 and 0x34). Not
//! ported: a placeable's room
//! test on a room level (`CCParty::IsObjectInMemberRoom`), the action bar (kind 4: what writes its record, +0xB64, is not
//! read).

use super::tree::Tree;
use crate::game::cast::{ActionBarSent, SubActionProgress, wants_action_bar};
use crate::game::party::membership;
use crate::game::party::selection;
use crate::gui::FloatyRequest;
use crate::gui::GameMode;
use crate::gui::explore_actions;
use crate::gui::floaty_stats;
use crate::gui::floaty_stats::{arrow_kind_and_shows, creature_height, distance_scale, near_alpha, plot_icon};
use crate::math::Vec3;
use crate::world::World;
use crate::world::game::Data;
use crate::world::interact;
use crate::world::objects;
use crate::world::state::object::Object;
use crate::world::state::object::ObjectType;
use crate::world::state::object::place::Place;
use std::collections::{BTreeMap, HashMap};

/// A floaty's kind (+0x28): `IsKind`'s number (0x007645D0 1, 0x007645F0 2, 0x00764620 3, 0x00764640 4, 0x00764660 5,
/// 0x007646E0 6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Stats = 1,
    Message = 2,
    Icon = 3,
    ActionBar = 4, // `IsKind` 0x00764640; `UpdateInteractionMarker` 0x006A52C0 adds it (AddFloaty call 0x006A53BA)
    Offscreen = 5,
}

impl Kind {
    /// The movie's symbol (`FloatyLayer.FLOATY_SYMBOL_*`), which each kind's `Init` queues: the kind less one.
    pub fn symbol(self) -> i32 {
        self as i32 - 1
    }
}

/// The message styles (FloatyMessage.as `MESSAGE_STYLE_*`).
pub const STYLE_HIT: i32 = 1;
pub const STYLE_CRITICAL: i32 = 2;
pub const STYLE_AMBIENT: i32 = 3;
pub const STYLE_DESCRIPTION: i32 = 4;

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
/// `Floaty::Update`: the mask of the ray from the camera to an icon's or an action bar's place (pushed at 0x0076496D).
const SIGHT_MASK: u32 = 0x3024;
/// `CCObject::IsWithinCameraRange` (0x00694DF0, 0x00B03BF8), and a placeable's own camera distance (0x0074CA20, 0x00C0CBC0).
const CAMERA_RANGE: f32 = 60.0;
const PLACEABLE_RANGE: f32 = 50.0;

/// The ambient manager's bark colour (0x006FE779: 0xFFFFFF).
const WHITE: u32 = 0x00FF_FFFF;

/// What the stats floaty shows (`StatsFloaty::Update` 0x00764E40): the flags (`Floaty.FLOATY_STATS_*`), the name, the
/// health's current and total, the rank. Sent when the flags, either health or the rank changed; never for the name alone.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    pub flags: i32,
    pub name: String,
    pub current: i32,
    pub total: i32,
    pub rank: i32,
}

/// What a frame's floaties need of the world and the camera, for the layer's update.
pub trait Scene {
    /// The owner's place raised by its height and 0.1 m, in the game's axes; none where it is gone.
    fn place(&self, owner: u32) -> Option<Vec3>;
    /// Where a place is on the stage and whether it is in front (`WorldToStage` 0x0063C0A0: the x and y are scaled
    /// whether or not it is, and `onScreen` goes back with them, 0x0063C115); none where there is no camera.
    fn world_to_stage(&self, at: Vec3) -> Option<(f32, f32, bool)>;
    /// The place's distance from the camera.
    fn distance(&self, at: Vec3) -> f32;
    /// The mode lets a floaty show (0x00764983: explore, combat, party picker).
    fn mode_shows(&self) -> bool;
    /// An icon's or an action bar's sight of its place (`Floaty::Update` 0x00764922-0x0076497F): the owner in no room or in a
    /// room in view (+0x41C, its +0x100 at 1), and the ray from the camera to the place clear.
    fn in_sight(&self, owner: u32, at: Vec3) -> bool;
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
    /// add nothing but the create's queueing (`FloatyLayer::add_floaty`).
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
pub struct Batch {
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
    pub status: Vec<(String, u32)>,
    /// `FloatyLayer.UpdateActionBarFloatyData(id, value, held)` (`ActionBarFloaty::Update` 0x00764B20): a direct call from the
    /// floaty's own update, so made before the frame's arrays are set.
    pub bars: Vec<(u32, f32, bool)>,
}

impl Batch {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Another frame's lists after these: what was queued while the movie could not take it is kept (0x0063E5DB).
    pub fn append(&mut self, mut other: Batch) {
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
    /// has something, in the engine's order. The host gives each to the movie, then `FloatyLayer.ProcessBatchUpdates()` once
    /// if any was set (0x0063F96B).
    pub fn arrays(&self) -> Vec<(&'static str, BatchArray)> {
        fn ints<T: Copy + Into<f64>>(v: &[T]) -> BatchArray {
            BatchArray::Numbers(v.iter().map(|&x| x.into()).collect())
        }
        fn strings(v: &[String]) -> BatchArray {
            BatchArray::Strings(v.to_vec())
        }
        let mut out = Vec::new();
        let mut group = |first: bool, arrays: Vec<(&'static str, BatchArray)>| {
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
}

/// The floaty layer (`GUI::GUIFloatyLayer`, made by `FloatyLayer::Get` 0x00523880): its floaties by id, the id counter, the
/// lists queued for the movie, and what keeps a floaty's id (a creature's stats +0xC64 and arrow +0xC6C, a placeable's
/// stats +0x6C4, a bark's entry +0x20).
#[derive(Default)]
pub struct FloatyLayer {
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
    /// Each bark's line and its message floaty, by the bark's entry as the host names it.
    barks: HashMap<u64, (u32, Option<u32>)>,
}

impl FloatyLayer {
    /// `AddFloaty` (0x0063E530): the next id, the floaty made (`GUIFloatyLayer::CreateFloaty` 0x0063E4A0: the pool of its kind,
    /// 1 to 6, the kind stored at +0x28; any other kind makes none) and its create queued (`Init(1, owner, id)`), then filed
    /// by its id (0x004DB640). An owner whose id (+0x4) is OBJECT_INVALID gets none and 0, the counter left as it was
    /// (0x0063E547).
    fn add_floaty(&mut self, owner: u32, kind: Kind) -> u32 {
        if owner == crate::scripting::value::OBJECT_INVALID {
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
    pub fn add_message_floaty(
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
    pub fn signal_damage(&mut self, damager: u32, hostile: bool) {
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
    pub fn show_floaty_icon(&mut self, owner: u32, icon: &str) {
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
        // Slot 2 (`IsKind`, 0x0076490D and 0x0076491C): a stats plate or a message shows wherever it is in front; an icon or
        // an action bar only in sight of the camera (0x00764922-0x0076497F).
        let seen = |at: Vec3| matches!(f.kind, Kind::Stats | Kind::Message) || scene.in_sight(f.owner, at);
        if let Some((at, (x, y, _))) = on
            .filter(|&(_, (_, _, front))| front)
            .filter(|&(at, _)| seen(at))
            .filter(|_| scene.mode_shows())
        {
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
    /// handed over and emptied. An expired floaty is removed as the walk reaches it (`RemoveFloaty` at 0x0063E84B), so its
    /// hide and destroy come in the lists among the later floaties' own, in id order.
    pub fn pass(&mut self, dt: f32, scene: &impl Scene) -> Batch {
        let mut per_owner: HashMap<u32, i32> = HashMap::new();
        for f in self.floaties.values().filter(|f| f.kind == Kind::Message) {
            *per_owner.entry(f.owner).or_default() += 1;
        }
        let created = std::mem::take(&mut self.batch.create_ids);
        let ids: Vec<u32> = self.floaties.keys().copied().collect();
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
                self.remove_floaty(id);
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
        std::mem::take(&mut self.batch)
    }
}

/// One list of the batch as the movie is given it (`SetArray`): numbers, or strings.
#[derive(Clone, Debug, PartialEq)]
pub enum BatchArray {
    Numbers(Vec<f64>),
    Strings(Vec<String>),
}

/// Where the line from `from` to `to` first crosses one of the view's side planes, nearest `from`
/// (`CCObject::GetOffscreenIndicatorPosition` 0x006960C0: each plane's `Math::Plane::IntersectSegment` 0x004D4300 with its
/// clamp on, the hit kept where its `DistanceSquared` from `from` is below the least so far); none where it crosses none. A
/// plane is a normal and a distance: n.p + d = 0.
///
/// `IntersectSegment`: the segment's direction against the normal; a dot of exactly 0 crosses nowhere (the compare at the
/// function's head); else the crossing is at -(n.from + d) / dot along the segment, and with the clamp on one outside the
/// segment's ends is none.
pub fn edge_crossing(from: Vec3, to: Vec3, planes: &[(Vec3, f32)]) -> Option<Vec3> {
    let along = to - from;
    let mut nearest: Option<(f32, Vec3)> = None;
    for &(n, d) in planes {
        let towards = n.dot(along);
        if towards == 0.0 {
            continue;
        }
        let t = -(n.dot(from) + d) / towards;
        if !(0.0..=1.0).contains(&t) {
            continue;
        }
        let hit = from + along * t;
        let distance = from.distance_squared(hit);
        if nearest.is_none_or(|(least, _)| distance < least) {
            nearest = Some((distance, hit));
        }
    }
    nearest.map(|(_, hit)| hit)
}

/// The options the floaties read: the damage numbers' (ClientOptions +0xD8, +0xE8), PlotAssist (+0xA8) and the subtitles
/// (+0x78).
#[derive(Clone, Copy, Debug, Default)]
pub struct Choices {
    pub party_numbers: bool,
    pub hostile_numbers: bool,
    pub plot_assist: bool,
    pub subtitles: i32,
}

/// What the frame's floaties ask of the host: the world as it is this frame, the party, the camera's projection and tests,
/// and what the install says of an object. Places are in the game's axes.
pub trait Frame {
    fn world(&self) -> &World;
    /// The party's members.
    fn members(&self) -> &[u32];
    /// The controlled creature's area, whose objects the explore update walks.
    fn area(&self) -> Option<u32>;
    /// The data tables, for the rules that read them.
    fn data(&self) -> Option<&dyn Data>;
    /// The camera is in its tactical view.
    fn tactical(&self) -> bool;
    /// The name an owner's stats floaty shows this frame (an object's name, else its tag: 0x00764E81, 0x00765025).
    fn name(&self, owner: u32) -> String;
    /// Where a place is on the stage and whether it is in front (`WorldToStage` 0x0063C0A0: the x and y are scaled
    /// whether or not it is, and `onScreen` goes back with them, 0x0063C115); none where there is no camera.
    fn world_to_stage(&self, at: Vec3) -> Option<(f32, f32, bool)>;
    /// The place's distance from the camera.
    fn distance(&self, at: Vec3) -> f32;
    /// `IsObjectOnScreen` (0x007C4D20) of a place, no offset or margins.
    fn on_screen(&self, at: Vec3) -> bool;
    /// `GetOffscreenIndicatorPosition` (0x006960C0) of a place: its pixel, or the pixel of where the line to it from the
    /// camera's pivot crosses a side of the view ([`edge_crossing`]).
    fn offscreen_indicator_position(&self, at: Vec3) -> (i32, i32);
    /// The camera's place.
    fn eye(&self) -> Vec3;
    /// An object's slot 0x19C: a creature's `CanGlow` (0x006AD200), a placeable's (`CCPlaceable::CanGlow` 0x0074BCF0,
    /// `CCObject::CanGlow` 0x00695640: shown in its rooms, active, interactive).
    fn can_glow(&self, id: u32) -> bool;
    /// The area is a level of rooms (`CCArea::IsCurrentAreaRoomLevel`, the layout's +0x7C == 2).
    fn room_level(&self) -> bool;
    /// The room an object stands in (+0x150); none where it has none.
    fn room_of(&self, object: u32) -> Option<i32>;
    /// A room's state (its +0x100: [`crate::world::rooms::RoomSeen::NeverSeen`], `InView` or `SeenBefore`); none where the area
    /// hides no rooms.
    fn room_state(&self, room: i32) -> Option<crate::world::rooms::RoomSeen>;
    /// `World::IsRayClear` (0x00648DA0) with no radius: the ray between two places meets nothing under `mask`; false
    /// where there is no world to cast in (`g_clientExoApp` +0x10C null, 0x00764961).
    fn ray_clear(&self, from: Vec3, to: Vec3, mask: u32) -> bool;
    /// An appearance's apr_base `Height` cell, `Height_F` for a woman's; none where the row has none.
    fn apr_base_height(&self, appearance: i32, female: bool) -> Option<f32>;
}

/// `CCPlaceable::IsWithinCameraRange` (0x0074CA20)'s last test, after its two distances: outside a room-level area
/// (`IsCurrentAreaRoomLevel`, 0x0074CA48) true; in one, false with no party (`GetParty`), else `CCParty::IsObjectInMemberRoom`
/// (0x00637460): the placeable's own room (+0x150), or either of its RoomIDs (+0x6A8, +0x6AC, through its slot 0x24
/// `AsPlaceable`, which answers the placeable itself), is among the rooms the members stand in (`GatherMemberRooms`
/// 0x00635FD0, none of -1, so a RoomID of -1 matches none).
pub fn is_within_camera_range(f: &impl Frame, placeable: u32) -> bool {
    if !f.room_level() {
        return true;
    }
    if f.members().is_empty() {
        return false;
    }
    let rooms = crate::world::rooms::gather_member_rooms(f.members(), |m| f.room_of(m));
    let ids = f.world().get(placeable).map_or([None, None], |_| {
        [crate::world::rooms::ROOM_1, crate::world::rooms::ROOM_2]
            .map(|k| f.world().object_field(placeable, k).and_then(|v| v.word()))
    });
    std::iter::once(f.room_of(placeable))
        .chain(ids)
        .flatten()
        .any(|r| r != -1 && rooms.contains(&r))
}

/// Slot 0x1B0 with 0 (`CCCreature` 0x006A1A30): the appearance object's +0x64 (+0x7B0), as its sizing stored it
/// ([`crate::world::creature::appearance::height`]): its apr_base row's Height, Height_F where it was a woman's at that
/// call (`CAppearance::SizeFromAprBase` 0x00748A40); a creature never sized reads its row's at its gender now. Measured in the running game from the message
/// clips' places and the arrow's: an elf woman 1.55, a human man 1.75, an ogre 3.03 (`SetHeight` 0x007484E0 is the only writer
/// of +0x64 but the copy 0x0074A610, and `SizeFromAprBase` its only other source). Without a row, 1.8. A placeable's is its +0x6C8 (`CCPlaceable::GetHeight` 0x00750F80), the top height its
/// model loaded with (`crate::world::objects::get_height`: placeable_types' Height; a type with none reads 0, the model's bounding
/// box not being at hand here).
pub fn height(f: &impl Frame, o: &Object) -> f32 {
    if o.kind != ObjectType::Creature {
        return objects::get_height(f.world(), f.data().unwrap_or(&crate::game::NoTables), o.id, true);
    }
    if let Some(stored) = f.world().creature(o.id).and_then(|c| c.appearance_height) {
        return stored;
    }
    let female = crate::world::area::is_female(crate::world::creature::appearance::gender(f.world().creature(o.id)));
    // 0x00748AAA: a found cell is stored as it is, even 0; only a missing one falls back.
    let appearance = f.world().model_state(o.id).map_or(0, |m| m.appearance);
    creature_height(f.apr_base_height(appearance, female))
}

/// The object's visible byte (+0x1AC, which `CCObject::SetVisible` 0x0069A950 writes at 0x0069A985 and `UpdatePlotMarker`
/// 0x006979A0 tests first), in the controlled creature's area (the area whose objects the explore update walks): the
/// object of id `id`, none for one that is gone.
pub fn in_world(f: &impl Frame, id: u32) -> bool {
    let w = f.world();
    w.model_state(id).is_some_and(|o| o.scene.shown()) && w.place(id).is_some_and(|at| Some(at.area) == f.area())
}

/// The owner's place raised by its height and 0.1 m (`Floaty::Update` 0x00764820); none where it is gone or out of the world.
pub fn raised(f: &impl Frame, owner: u32) -> Option<Vec3> {
    let (o, at) = (f.world().get(owner)?, f.world().place(owner)?);
    in_world(f, owner).then(|| at.position + Vec3::Z * (height(f, o) + ABOVE))
}

/// [`plot_icon`] of an object as this frame has it: a destination by its tag in the journal's plot destinations, a giver
/// by its `plot_giver`.
pub fn plot_icon_of(f: &impl Frame, o: &Object, id: u32, plot_assist: bool) -> &'static str {
    let destination = f
        .world()
        .plots()
        .journal
        .destinations
        .iter()
        .any(|(tag, _)| tag.eq_ignore_ascii_case(&o.tag));
    let giver = f.world().standing(id).is_some_and(|s| s.map_marker.plot_giver);
    plot_icon(
        in_world(f, id),
        plot_assist,
        f.members().contains(&id),
        destination,
        giver,
    )
}

/// The layer's [`Scene`] of a frame: what each floaty's update reads, by the rules over the host's answers.
pub struct FrameScene<'a, F: Frame>(pub &'a F);

impl<F: Frame> Scene for FrameScene<'_, F> {
    fn place(&self, owner: u32) -> Option<Vec3> {
        raised(self.0, owner)
    }

    fn world_to_stage(&self, at: Vec3) -> Option<(f32, f32, bool)> {
        self.0.world_to_stage(at)
    }

    fn distance(&self, at: Vec3) -> f32 {
        self.0.distance(at)
    }

    fn mode_shows(&self) -> bool {
        matches!(
            self.0.world().game_mode_controller().mode(),
            GameMode::Explore | GameMode::Combat | GameMode::PartyPicker
        )
    }

    /// 0x00764922-0x0076497F: a room not in view (+0x100 other than 1, 0x0076492F) gives no sight; with no room, or in one
    /// in view, the ray from the camera's place (slot 0x38, 0x00764952) to the floaty's place decides (0x00764978). A room
    /// with no state kept is in view: a terrain or layout chunk's +0x100 is 1 from its making (`CExteriorChunk` 0x005CF84D)
    /// and nothing hides it.
    fn in_sight(&self, owner: u32, at: Vec3) -> bool {
        let f = self.0;
        let room_in_view = f
            .room_of(owner)
            .and_then(|r| f.room_state(r))
            .is_none_or(crate::world::rooms::is_room_in_view);
        room_in_view && f.ray_clear(f.eye(), at, SIGHT_MASK)
    }

    fn stats(&self, owner: u32) -> Stats {
        let w = self.0.world();
        let creature = w.get(owner).is_some_and(|o| o.kind == ObjectType::Creature);
        let class_has_mana = creature && floaty_stats::class_has_mana(w, self.0.data(), owner);
        let n = floaty_stats::stats_floaty_numbers(w, owner, self.0.members().contains(&owner), class_has_mana);
        Stats {
            flags: n.flags,
            name: self.0.name(owner),
            current: n.current,
            total: n.total,
            rank: n.rank,
        }
    }

    fn progress(&self, owner: u32) -> Option<SubActionProgress> {
        self.0.world().progress(owner).copied()
    }

    fn arrow(&self, owner: u32) -> Option<(i32, bool, (i32, i32))> {
        let f = self.0;
        let w = f.world();
        let o = w.get(owner).filter(|o| o.kind == ObjectType::Creature)?;
        let place = w.place(owner)?;
        let (kind, shows) = creature_arrow(
            place,
            f.area(),
            f.members().contains(&owner),
            w.game_mode_controller().mode(),
            f.tactical(),
        );
        // The owner's place raised by its height (0x00696152; the fit to the running game's arrow says the same).
        let at = place.position + Vec3::Z * height(f, o);
        Some((kind, shows, f.offscreen_indicator_position(at)))
    }
}

impl FloatyLayer {
    /// The owners with a stats floaty, whose names the frame reads before the pass (0x00764E81).
    pub fn stats_owners(&self) -> impl Iterator<Item = u32> + '_ {
        self.stats.keys().copied()
    }

    /// The layer's scene up or down this frame (`ShowScene(0x2F)` by `ShowHud` 0x00606CA0, or its open): as it comes up, its
    /// `OnShow` ([`FloatyLayer::on_show`] 0x00725200), once.
    pub fn scene_shown(&mut self, up: bool, f: &impl Frame, plot_assist: bool) {
        if up && !self.scene_up {
            self.on_show(f.world(), f.area(), |o, id| plot_icon_of(f, o, id, plot_assist));
        }
        self.scene_up = up;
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
    pub fn requests_taken(&mut self, f: &impl Frame, options: &Choices, requests: Vec<FloatyRequest>) {
        let w = f.world();
        for r in requests {
            match r {
                FloatyRequest::Message {
                    object,
                    text,
                    style,
                    colour,
                    duration,
                } => {
                    let Some(o) = w.get(object) else { continue };
                    // `DisplayFloatyMessage` (0x00662180) asks `IsObjectNearCameraFocus` (0x007C4AE0): the object's visible byte (+0x1AC), a
                    // creature's +0xCFC (0x007C4B14) and its 2-D range from the area layout's point (0x007C4B2F).
                    if !floaty_stats::is_object_near_camera_focus(w, object) {
                        continue;
                    }
                    let style = match o.kind {
                        // `CCCreature::HandleMessage_DisplayFloatyMessage` (0x006A73E0): a hit or a critical is shown for a
                        // party member with the party's numbers on, else for a creature whose cached IsHostile byte (+0x4E8,
                        // [`explore_actions::is_hostile`]) is set with the hostiles' numbers on.
                        ObjectType::Creature => {
                            let party = f.members().contains(&object);
                            let damage = matches!(style, STYLE_HIT | STYLE_CRITICAL);
                            let hostile = explore_actions::is_hostile(w, object);
                            if damage && !(party && options.party_numbers || hostile && options.hostile_numbers) {
                                continue;
                            }
                            style
                        }
                        ObjectType::Placeable => STYLE_DESCRIPTION,
                        _ => continue,
                    };
                    self.add_message_floaty(object, &text, style, colour, duration, raised(f, object));
                }
                FloatyRequest::Icon { creature, icon } => self.show_floaty_icon(creature, &icon),
                FloatyRequest::Status { text, colour } => self.batch.status.push((text, colour)),
                FloatyRequest::Damage { damager, target } => {
                    let (Some(d), Some(t)) = (w.place(damager), w.place(target)) else {
                        continue;
                    };
                    // `ScriptCommand::SIGNALDAMAGE` (0x00662310): the target's in-party byte (+0x4F8, 0x0066237C), the damager's
                    // cached IsHostile byte (+0x4E8, 0x0066238B: [`crate::gui::explore_actions::is_hostile`], as the layer's `OnSignalDamage` reads
                    // it, not the group hostility worked out now), the target on screen (0x006623A1) and the damager not
                    // (0x006623B4).
                    if f.members().contains(&target)
                        && explore_actions::is_hostile(w, damager)
                        && f.on_screen(t.position)
                        && !f.on_screen(d.position)
                    {
                        self.signal_damage(damager, explore_actions::is_hostile(w, damager));
                    }
                }
            }
        }
    }

    /// The markers, as the explore mode's update gives every object of the area its slot 106 each frame (0x0070D340, with
    /// `HighlightObjects` held: `highlight_key`; the object's highlighted byte, +0x42D,
    /// [`crate::world::state::object::model_state::ModelState::highlighted`]), the party's arrows as members join and
    /// leave, and the plot icons.
    ///
    /// - A creature's stats floaty (0x006A52C0, [`crate::gui::floaty_stats`]) while Tab is held, the pointer is over it or the whole selection attacks it (the
    ///   party's target, +0xA10, 0x00712700), and it is active, alive, interactive or in the party, able to glow
    ///   (0x006AD200), in the world, within 60 m of the camera and in floaty range.
    /// - A placeable's (0x0074CA80) while Tab is held or the pointer is over it, and it can glow, is interactive and active, in
    ///   the world, within 60 m and 50 m of the camera (0x0074CA20).
    /// - Each party member's arrow (0x00637793, 0x0063793D).
    /// - A plot icon (0x006979A0) for an object in the world, with PlotAssist on, not in the party: `PlotDestination` for a
    ///   destination, else `PlotGiver` for a giver, else none ([`plot_icon`]); given again where it changes, and to all as the
    ///   area does and as the layer is shown ([`FloatyLayer::on_show`] 0x00725200).
    pub fn markers(&mut self, f: &impl Frame, highlight_key: bool, options: &Choices) {
        let w = f.world();
        // Gone, or out of the world: its floaties go (`~CCObject`).
        let owners: Vec<u32> = self.floaties.values().map(|x| x.owner).collect();
        for owner in owners {
            if !in_world(f, owner) {
                self.remove_owner(owner);
            }
        }
        // `UpdateInteractionMarkers` (0x0070D340) walks the objects only for a controlled creature in an area
        // (`GetControlledCreature` 0x0070D343, `CCObject::Area` 0x0070D352): with none, no object has its marker's call. The
        // frame's area may stand on the hero's where none is controlled; the markers do not. The exe's second exit, a
        // controlled creature whose area is no object (0x0070D357), is not ported: the explore update (0x00712F90) runs only
        // with the area loaded and the controlled creature in it.
        let controlled_area = w.place(selection::controlled(w.party_state())).map(|c| c.area);
        let explore = w.game_mode_controller().mode().is_explore_or_combat() && controlled_area.is_some();
        let eye = f.eye();
        let plot_assist = options.plot_assist;
        if self.plot_area != f.area() {
            self.plot_area = f.area();
            self.plot.clear();
        }
        for id in w.ids() {
            let (Some(o), Some(place), Some(model)) = (w.get(id), w.place(id), w.model_state(id)) else {
                continue;
            };
            if !matches!(o.kind, ObjectType::Creature | ObjectType::Placeable) || Some(place.area) != f.area() {
                continue;
            }
            let in_world = in_world(f, id);
            let to_camera = place.position.distance(eye);
            let interactive = w.standing(id).is_some_and(interact::interactive);
            let lit = highlight_key || model.highlighted;
            if explore {
                let stats = match o.kind {
                    ObjectType::Creature => {
                        // `CCCreature::UpdateInteractionMarker` (0x006A52C0): its tests, which core holds.
                        let party = f.members().contains(&id);
                        floaty_stats::creature_stats_floaty(crate::gui::floaty_stats::StatsInputs {
                            // +0xA10, 0x006A52CA: set by `UpdateSelectedTargetMarker` (0x00712700) before this pass.
                            target: w.creature(id).is_some_and(|c| c.cursor_targeted),
                            hover: model.highlighted, // +0x42D, 0x006A52D3
                            force: highlight_key, // the highlight key's `IsDown`, the call's argument (0x0070D340), 0x006A52DA
                            active: w.activity(id).is_some_and(|a| a.is_active()), // slot 0x6C and +0x421, 0x006A52EE
                            alive: !w.creature_dead(id), // slot 0x1D0, 0x006A530D
                            interactive,
                            stealthed: w.creature(id).is_some_and(|c| c.concealment.stealth_mode != 0), // +0x7F0 of 0x006BA810
                            in_party: party,
                            can_glow: f.can_glow(id), // slot 0x19C, 0x006A532D
                            in_world,
                            camera_range: to_camera <= CAMERA_RANGE, // `CCObject::IsWithinCameraRange` 0x00694DF0, in slot 0x1A0
                            party_present: membership::get_party(w).is_some(), // `CCCreature::GetParty` 0x006A2CC0
                            seen_by_party: w.creature(id).is_some_and(|c| c.seen_by_party), // +0xB80, 0x006A3E9B
                            // CALL `IsObjectNearCameraFocus` (0x007C4AE0) at 0x006A5362.
                            near_focus: floaty_stats::is_object_near_camera_focus(w, id),
                        })
                    }
                    _ => {
                        // `CCPlaceable::UpdateInteractionMarker` (0x0074CA80).
                        lit && f.can_glow(id) // slot 0x19C, 0x0074CA9B
                            && interactive
                            // BaseType (+0x638) is not 1, a door (0x0074CAB6).
                            && !crate::world::objects::door::is_door(w, None, id)
                            && w.activity(id).is_some_and(|a| a.is_active())
                            && in_world
                            && to_camera <= CAMERA_RANGE
                            && to_camera <= PLACEABLE_RANGE
                            && is_within_camera_range(f, id) // 0x0074CA48
                    }
                };
                self.set_stats_floaty(id, stats);
            }
            // The action bar, past the stats part whatever its answer (0x006A5374).
            if o.kind == ObjectType::Creature && explore && w.progress(id).is_some_and(wants_action_bar) {
                self.ensure_bar(id);
            }
            // The plot icon.
            let icon = plot_icon_of(f, o, id, plot_assist);
            if self.plot.get(&id).map(String::as_str) != Some(icon) {
                if !(icon.is_empty() && !self.plot.contains_key(&id)) {
                    self.show_floaty_icon(id, icon);
                }
                self.plot.insert(id, icon.to_owned());
            }
        }
        let joined: Vec<u32> = f.members().to_vec();
        let left: Vec<u32> = self.arrows.keys().copied().filter(|m| !joined.contains(m)).collect();
        for m in left {
            self.set_offscreen_indicator_floaty(m, false);
        }
        for m in joined {
            self.set_offscreen_indicator_floaty(m, true);
        }
    }

    /// The barks that ended (`CAmbientDialogManager::EndEntry` 0x006FF020): the line's floaty of each entry no longer
    /// `playing` is removed.
    pub fn end_entries(&mut self, playing: impl Fn(u64) -> bool) {
        let gone: Vec<u64> = self.barks.keys().copied().filter(|e| !playing(*e)).collect();
        for e in gone {
            if let Some((_, Some(id))) = self.barks.remove(&e) {
                self.remove_floaty(id);
            }
        }
    }

    /// A bark's line (`CAmbientDialogManager::PlayLine` 0x006FE4A0): its speaker's white ambient message, the entry's line
    /// before it removed; a voiced line's only with the subtitles above 1. A line the entry already shows is left.
    pub fn play_line(
        &mut self,
        f: &impl Frame,
        entry: u64,
        line: u32,
        voiced: bool,
        subtitles: i32,
        speaker: u32,
        text: &str,
    ) {
        if self.barks.get(&entry).is_some_and(|(l, _)| *l == line) {
            return;
        }
        if let Some((_, Some(old))) = self.barks.remove(&entry) {
            self.remove_floaty(old);
        }
        let shown = !voiced || subtitles > 1;
        let id = shown
            .then(|| self.add_message_floaty(speaker, text, STYLE_AMBIENT, WHITE, 0.0, raised(f, speaker)))
            .flatten();
        self.barks.insert(entry, (line, id));
    }
}

/// `OffscreenIndicatorFloaty::Update` (0x00765210): a creature owner's arrow type and whether it shows, by
/// [`arrow_kind_and_shows`]. No visible byte (+0x1AC) is read from 0x00765255 to 0x007652E6, nor in
/// `GetOffscreenIndicatorPosition` (0x006960C0): a hidden creature's arrow shows by the same rules. Only an owner in the
/// controlled creature's area, the one whose objects the exe has, shows.
fn creature_arrow(o: &Place, area: Option<u32>, party: bool, mode: GameMode, tactical: bool) -> (i32, bool) {
    let (kind, shows) = arrow_kind_and_shows(party, mode, tactical);
    (kind, shows && Some(o.area) == area)
}

impl FloatyLayer {
    /// `GUI::GUIFloatyLayer::OnShow` (0x00725200): as the layer's scene is shown, every object of the controlled creature's
    /// area (its list +0x690, `GetControlledCreatureArea` 0x005D6B30) is given its plot marker again (slot 0x18C,
    /// `UpdatePlotMarker` 0x006979A0 into `ShowFloatyIcon`): its icon removed and, where `icon` gives it one, made anew. The
    /// objects are the creatures and placeables of the area, the ones [`FloatyLayer::markers`] gives icons.
    pub fn on_show(&mut self, w: &World, area: Option<u32>, icon: impl Fn(&Object, u32) -> &'static str) {
        for id in w.ids() {
            let (Some(o), Some(place)) = (w.get(id), w.place(id)) else {
                continue;
            };
            if !matches!(o.kind, ObjectType::Creature | ObjectType::Placeable) || Some(place.area) != area {
                continue;
            }
            let icon = icon(o, id);
            self.show_floaty_icon(id, icon);
            self.plot.insert(id, icon.to_owned());
        }
        self.plot_area = area;
    }
}

/// `GUI.UpdateFloatyLayerStageSize <width> <height>`, the movie's own message (FloatyLayer.as `StartScene`, its layout's
/// update): the stage the layer's places are scaled to (`HandleMessage_UpdateFloatyLayerStageSizeMessage` 0x00606840).
pub fn stage_size(tree: &mut Tree, message: &str) {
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

/// `GUI::GUIFloatyLayer::WorldToStage` (0x0063C0A0) past the camera's projection (slot 0x4C at 0x0063C0FB, which gives
/// `pixel` and `in_front`): once the movie has told a stage whose width and height are both above 0 (0x0063C0FD,
/// 0x0063C103), the pixel is divided by the screen's size (`GUIManager::GetScreenRect` 0x00522BB0: the back buffer;
/// 0x0063C11C, 0x0063C127) and multiplied by the stage's (0x0063C120, 0x0063C12E), in front or not; otherwise it stays
/// the picture's pixel. The in-front flag goes back as the projection gave it.
pub fn world_to_stage(
    pixel: (f32, f32),
    in_front: bool,
    stage: Option<(f32, f32)>,
    screen: (f32, f32),
) -> (f32, f32, bool) {
    let (mut x, mut y) = pixel;
    if let Some((w, h)) = stage
        && w > 0.0
        && h > 0.0
    {
        x = x / screen.0 * w;
        y = y / screen.1 * h;
    }
    (x, y, in_front)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::floaty_stats::{ARROW_OTHER, ARROW_PARTY};

    const MODES: [GameMode; 7] = [
        GameMode::Invalid,
        GameMode::Explore,
        GameMode::Combat,
        GameMode::Dead,
        GameMode::Gui,
        GameMode::Dialog,
        GameMode::Cutscene,
    ];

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
        fn in_sight(&self, _owner: u32, _at: Vec3) -> bool {
            true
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
        fn in_sight(&self, _owner: u32, _at: Vec3) -> bool {
            true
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

    /// 0x00764A55-0x00764A62: a new plate's last-sent flags, healths and rank (+0x50..+0x5C) start at 0, so its first update
    /// sends nothing for an owner whose numbers are all 0, and sends for one with any of them not 0.
    #[test]
    fn stats_floaty_init_0x00764a40_the_last_sent_numbers_start_at_0() {
        let mut layer = FloatyLayer::default();
        let scene = Plate::new(true);
        scene.set(|s| {
            s.flags = 0;
            s.current = 0;
            s.total = 0;
            s.rank = 0;
        });
        plate(&mut layer, &scene);
        assert!(layer.pass(0.1, &scene).stats_ids.is_empty(), "all 0: nothing to send");
        let changes: [fn(&mut Stats); 4] = [|s| s.flags = 1, |s| s.current = 1, |s| s.total = 1, |s| s.rank = 1];
        for (i, change) in changes.into_iter().enumerate() {
            let mut layer = FloatyLayer::default();
            let scene = Plate::new(true);
            scene.set(|s| {
                s.flags = 0;
                s.current = 0;
                s.total = 0;
                s.rank = 0;
            });
            scene.set(change);
            let id = plate(&mut layer, &scene);
            assert_eq!(layer.pass(0.1, &scene).stats_ids, [id], "number {i} not 0: sent");
        }
    }

    /// 0x00764A60-0x00764A69: made with announce set (AddFloaty's `Init(1, owner, id)`), the plate queues its create once,
    /// with its id and the stats symbol, the kind less one.
    #[test]
    fn stats_floaty_init_0x00764a40_queues_its_create_with_the_stats_symbol() {
        let mut layer = FloatyLayer::default();
        let scene = Plate::new(true);
        layer.set_stats_floaty(4, true);
        let id = layer.stats[&4];
        let b = layer.pass(0.1, &scene);
        assert_eq!(b.create_ids, [id]);
        assert_eq!(b.create_symbols, [Kind::Stats.symbol()]);
        assert_eq!(Kind::Stats.symbol(), 0);
        let b = layer.pass(0.1, &scene);
        assert!(b.create_ids.is_empty(), "queued once");
    }

    /// 0x00764A50 (`Floaty::Init` 0x00764580): the plate has the owner it was given, is not shown until its own update shows
    /// it, and never runs out (lifetime -1).
    #[test]
    fn stats_floaty_init_0x00764a40_starts_as_a_base_floaty() {
        let mut layer = FloatyLayer::default();
        let scene = Plate::new(true);
        layer.set_stats_floaty(4, true);
        let id = layer.stats[&4];
        assert_eq!(layer.floaties[&id].owner, 4);
        let b = layer.pass(0.1, &scene);
        assert!(b.show_ids.is_empty(), "not shown the frame it is made");
        let b = layer.pass(0.1, &scene);
        assert_eq!(b.show_ids, [id], "shown by its update");
        for _ in 0..5 {
            let b = layer.pass(1000.0, &scene);
            assert!(b.destroy_ids.is_empty(), "never runs out");
        }
        assert!(layer.floaties.contains_key(&id));
    }

    /// 0x00764A9B-0x00764AA5: made with announce set (AddFloaty's `Init(1, owner, id)`), a message queues its create once,
    /// with its id and the message symbol, the kind less one.
    #[test]
    fn message_floaty_init_0x00764a80_queues_its_create_with_the_message_symbol() {
        let mut layer = FloatyLayer::default();
        let scene = Still { shows: true };
        let id = layer.add_message_floaty(4, "Hm.", 0, WHITE, 1.0, None).unwrap();
        let b = layer.pass(0.1, &scene);
        assert_eq!(b.create_ids, [id]);
        assert_eq!(b.create_symbols, [Kind::Message.symbol()]);
        assert_eq!(Kind::Message.symbol(), 1);
        let b = layer.pass(0.1, &scene);
        assert!(b.create_ids.is_empty(), "queued once");
    }

    /// 0x00764A90 (`Floaty::Init` 0x00764580): the message has the owner it was given and is not shown until its own update
    /// shows it.
    #[test]
    fn message_floaty_init_0x00764a80_starts_as_a_base_floaty() {
        let mut layer = FloatyLayer::default();
        let scene = Still { shows: true };
        let id = layer.add_message_floaty(4, "Hm.", 0, WHITE, 10.0, None).unwrap();
        assert_eq!(layer.floaties[&id].owner, 4);
        let b = layer.pass(0.1, &scene);
        assert!(b.show_ids.is_empty(), "not shown the frame it is made");
        let b = layer.pass(0.1, &scene);
        assert_eq!(b.show_ids, [id], "shown by its update");
    }

    /// 0x00764A95 and `SetMessage` 0x00765195: Init's 4 s never stands, as AddMessageFloaty sets the message straight after
    /// (0x0063FB5E): a message of 0.5 s lives 0.5 s and 2 s, so runs out well before 4 s.
    #[test]
    fn message_floaty_init_0x00764a80_set_message_replaces_the_lifetime() {
        let mut layer = FloatyLayer::default();
        let scene = Still { shows: true };
        let id = layer.add_message_floaty(4, "Hm.", 0, WHITE, 0.5, None).unwrap();
        layer.pass(0.1, &scene);
        let b = layer.pass(3.0, &scene);
        assert_eq!(b.destroy_ids, [id], "ran out at 2.5 s");
        assert!(!layer.floaties.contains_key(&id));
    }

    /// 0x00764AC5-0x00764ACC: made with announce set (AddFloaty's `Init(1, owner, id)`), an icon queues its create once,
    /// with its id and the icon symbol, the kind less one.
    #[test]
    fn icon_floaty_init_0x00764ab0_queues_its_create_with_the_icon_symbol() {
        let mut layer = FloatyLayer::default();
        let scene = Still { shows: true };
        layer.show_floaty_icon(4, "PlotGiver");
        let id = layer.find(4, Kind::Icon).unwrap();
        let b = layer.pass(0.1, &scene);
        assert_eq!(b.create_ids, [id]);
        assert_eq!(b.create_symbols, [Kind::Icon.symbol()]);
        assert_eq!(Kind::Icon.symbol(), 2);
        let b = layer.pass(0.1, &scene);
        assert!(b.create_ids.is_empty(), "queued once");
    }

    /// 0x00764AC0 (`Floaty::Init` 0x00764580), nothing set after it: the icon has the owner it was given, is not shown until
    /// its own update shows it, and never runs out.
    #[test]
    fn icon_floaty_init_0x00764ab0_starts_as_a_base_floaty() {
        let mut layer = FloatyLayer::default();
        let scene = Still { shows: true };
        layer.show_floaty_icon(4, "PlotGiver");
        let id = layer.find(4, Kind::Icon).unwrap();
        assert_eq!(layer.floaties[&id].owner, 4);
        let b = layer.pass(0.1, &scene);
        assert!(b.show_ids.is_empty(), "not shown the frame it is made");
        let b = layer.pass(0.1, &scene);
        assert_eq!(b.show_ids, [id], "shown by its update");
        for _ in 0..5 {
            let b = layer.pass(1000.0, &scene);
            assert!(b.destroy_ids.is_empty(), "never runs out");
        }
        assert_eq!(layer.find(4, Kind::Icon), Some(id));
    }

    /// 0x00764C45-0x00764C4C: a new arrow's last place sent starts at (0, 0), so its first update sends nothing for a place
    /// of (0, 0), and sends a place with either coordinate not 0.
    #[test]
    fn offscreen_indicator_floaty_init_0x00764c30_the_last_place_sent_starts_at_0_0() {
        let scene = Pointing::new(Some((ARROW_PARTY, true, (0, 0))));
        let mut layer = FloatyLayer::default();
        party_arrow(&mut layer, &scene);
        assert!(
            layer.pass(0.1, &scene).offscreen_ids.is_empty(),
            "(0, 0): nothing to send"
        );
        for at in [(1, 0), (0, 1)] {
            let scene = Pointing::new(Some((ARROW_PARTY, true, at)));
            let mut layer = FloatyLayer::default();
            let id = party_arrow(&mut layer, &scene);
            let b = layer.pass(0.1, &scene);
            assert_eq!(b.offscreen_ids, [id], "{at:?}: sent");
            assert_eq!((b.offscreen_xs[0], b.offscreen_ys[0]), at);
        }
    }

    /// 0x00764C47-0x00764C54: made with announce set (AddFloaty's `Init(1, owner, id)`), an arrow queues its create once,
    /// with its id and the arrow symbol, the kind less one.
    #[test]
    fn offscreen_indicator_floaty_init_0x00764c30_queues_its_create_with_the_arrow_symbol() {
        let mut layer = FloatyLayer::default();
        let scene = Pointing::new(Some((ARROW_PARTY, true, (1, 2))));
        layer.set_offscreen_indicator_floaty(5, true);
        let id = layer.find(5, Kind::Offscreen).unwrap();
        let b = layer.pass(0.1, &scene);
        assert_eq!(b.create_ids, [id]);
        assert_eq!(b.create_symbols, [Kind::Offscreen.symbol()]);
        assert_eq!(Kind::Offscreen.symbol(), 4);
        let b = layer.pass(0.1, &scene);
        assert!(b.create_ids.is_empty(), "queued once");
    }

    /// 0x00764C40 (`Floaty::Init` 0x00764580): the arrow has the owner it was given, is not shown until its own update shows
    /// it, and never runs out (lifetime -1) without a damage signal.
    #[test]
    fn offscreen_indicator_floaty_init_0x00764c30_starts_as_a_base_floaty() {
        let mut layer = FloatyLayer::default();
        let scene = Pointing::new(Some((ARROW_PARTY, true, (1, 2))));
        layer.set_offscreen_indicator_floaty(5, true);
        let id = layer.find(5, Kind::Offscreen).unwrap();
        assert_eq!(layer.floaties[&id].owner, 5);
        let b = layer.pass(0.1, &scene);
        assert!(b.show_ids.is_empty(), "not shown the frame it is made");
        let b = layer.pass(0.1, &scene);
        assert_eq!(b.show_ids, [id], "shown by its update");
        for _ in 0..5 {
            let b = layer.pass(1000.0, &scene);
            assert!(b.destroy_ids.is_empty(), "never runs out");
        }
        assert_eq!(layer.find(5, Kind::Offscreen), Some(id));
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
            assert_eq!(layer.add_floaty(crate::scripting::value::OBJECT_INVALID, kind), 0);
        }
        assert!(layer.floaties.is_empty());
        assert!(layer.batch.is_empty());
    }

    /// 0x0063E550 is past the owner check: a refused owner leaves the counter as it was.
    #[test]
    fn add_floaty_0x0063e530_a_refused_owner_leaves_the_counter() {
        let mut layer = FloatyLayer::default();
        assert_eq!(layer.add_floaty(1, Kind::Icon), 1);
        layer.add_floaty(crate::scripting::value::OBJECT_INVALID, Kind::Icon);
        layer.add_floaty(crate::scripting::value::OBJECT_INVALID, Kind::Stats);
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
                .add_message_floaty(crate::scripting::value::OBJECT_INVALID, "a", 0, WHITE, 0.5, None)
                .is_none()
        );
        layer.show_floaty_icon(crate::scripting::value::OBJECT_INVALID, "PlotGiver");
        assert!(layer.floaties.is_empty());
        assert!(layer.batch.is_empty());
        assert_eq!(layer.add_floaty(1, Kind::Message), 1);
    }

    /// 0x007647B0-0x007647B9: the create queued is the floaty's own id (+0x14), the one its kind's data is sent under.
    #[test]
    fn queue_create_0x007647b0_queues_the_floatys_own_id() {
        let mut layer = FloatyLayer::default();
        let message = layer.add_message_floaty(3, "Hello", 0, WHITE, 1.0, None).unwrap();
        layer.show_floaty_icon(4, "PlotGiver");
        let b = layer.pass(0.1, &Still { shows: true });
        assert_eq!(b.create_ids[0], message);
        assert_eq!(b.message_ids, [message]);
        assert_eq!(b.create_ids[1..], b.icon_ids[..], "the icon's create is its named id");
    }

    /// 0x007647BE-0x007647C8: the symbol given is queued beside the id: each kind's, the kind less one.
    #[test]
    fn queue_create_0x007647b0_queues_the_symbol_given() {
        let scene = Still { shows: true };
        let mut layer = FloatyLayer::default();
        layer.add_message_floaty(3, "Hello", 0, WHITE, 1.0, None).unwrap();
        assert_eq!(layer.pass(0.1, &scene).create_symbols, [Kind::Message.symbol()]);
        layer.show_floaty_icon(3, "PlotGiver");
        assert_eq!(layer.pass(0.1, &scene).create_symbols, [Kind::Icon.symbol()]);
        layer.signal_damage(3, true);
        assert_eq!(layer.pass(0.1, &scene).create_symbols, [Kind::Offscreen.symbol()]);
        assert_eq!(
            [Kind::Message, Kind::Icon, Kind::Offscreen].map(Kind::symbol),
            [1, 2, 4]
        );
    }

    /// 0x006F1340 (`push_back`) on both lists: the creates of one frame go in the order made, each id at its own symbol's
    /// place, after those already queued.
    #[test]
    fn queue_create_0x007647b0_creates_go_in_order_paired() {
        let mut layer = FloatyLayer::default();
        layer.show_floaty_icon(1, "PlotGiver");
        let message = layer.add_message_floaty(2, "Hello", 0, WHITE, 1.0, None).unwrap();
        layer.signal_damage(3, true);
        let b = layer.pass(0.1, &Still { shows: true });
        assert_eq!(b.create_ids.len(), 3);
        assert!(b.create_ids.windows(2).all(|w| w[0] < w[1]), "in the order made");
        assert_eq!(b.create_ids[1], message);
        assert_eq!(
            b.create_symbols,
            [Kind::Icon.symbol(), Kind::Message.symbol(), Kind::Offscreen.symbol()]
        );
        assert_eq!(b.create_ids.len(), b.create_symbols.len());
    }

    /// 0x007647E0: a show marks the floaty shown (+0x18): staying on screen it is not shown again, and leaving the screen
    /// it is hidden once (`Floaty::Update` 0x00764820's checks of +0x18).
    #[test]
    fn show_0x007647e0_marks_the_floaty_shown() {
        let mut layer = FloatyLayer::default();
        layer.show_floaty_icon(5, "PlotGiver");
        let on = Still { shows: true };
        layer.pass(0.1, &on);
        let id = layer.pass(0.1, &on).show_ids[0];
        for _ in 0..3 {
            assert!(layer.pass(0.1, &on).show_ids.is_empty(), "already shown");
        }
        let off = Still { shows: false };
        assert_eq!(layer.pass(0.1, &off).hide_ids, [id], "shown, so hidden");
        assert!(layer.pass(0.1, &off).hide_ids.is_empty());
    }

    /// `OffscreenIndicatorFloaty::Update` (0x00765210) shows through the same mark: an arrow that keeps showing is shown once.
    #[test]
    fn show_0x007647e0_an_arrow_is_shown_once() {
        let mut layer = FloatyLayer::default();
        layer.signal_damage(3, false);
        let scene = Still { shows: true };
        let id = layer.pass(0.1, &scene).create_ids[0];
        assert_eq!(layer.pass(0.1, &scene).show_ids, [id]);
        for _ in 0..3 {
            assert!(layer.pass(0.1, &scene).show_ids.is_empty(), "already shown");
        }
    }

    /// 0x007647E4-0x007647ED: each show queues the floaty's own id (+0x14), after those already queued, once a show: a
    /// floaty hidden and shown again is queued again.
    #[test]
    fn show_0x007647e0_queues_its_own_id_each_show() {
        let mut layer = FloatyLayer::default();
        layer.show_floaty_icon(5, "PlotGiver");
        layer.show_floaty_icon(7, "PlotGiver");
        let on = Still { shows: true };
        let made = layer.pass(0.1, &on).create_ids;
        assert_eq!(layer.pass(0.1, &on).show_ids, made, "each its own id, in order");
        layer.pass(0.1, &Still { shows: false });
        assert_eq!(layer.pass(0.1, &on).show_ids, made, "shown again, queued again");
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
        fn in_sight(&self, _owner: u32, _at: Vec3) -> bool {
            true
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

    /// 0x00764AF5-0x00764B00: a new bar's last sent is the value -1.0 and the held byte 0, so its first update sends even a
    /// zero progress not held, and a held one; only a progress of exactly -1.0 not held is not sent.
    #[test]
    fn action_bar_floaty_init_0x00764ae0_the_last_sent_starts_at_minus_1_not_held() {
        let mut layer = FloatyLayer::default();
        let id = made_bar(&mut layer);
        assert_eq!(
            layer.floaties[&id].bar,
            ActionBarSent {
                value: -1.0,
                held: false
            }
        );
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
        let mut layer = FloatyLayer::default();
        let id = made_bar(&mut layer);
        assert_eq!(layer.pass(0.1, &bar_scene(-1.0, true)).bars, [(id, -1.0, true)]);
        let mut layer = FloatyLayer::default();
        made_bar(&mut layer);
        assert!(
            layer.pass(0.1, &bar_scene(-1.0, false)).bars.is_empty(),
            "the same as Init's: nothing"
        );
    }

    /// 0x00764B05-0x00764B09: made with announce set (AddFloaty's `Init(1, owner, id)`), a bar queues its create once, with
    /// its id and the action-bar symbol, the kind less one.
    #[test]
    fn action_bar_floaty_init_0x00764ae0_queues_its_create_with_the_action_bar_symbol() {
        let mut layer = FloatyLayer::default();
        let scene = bar_scene(0.25, false);
        layer.ensure_bar(7);
        let id = layer.bars[&7];
        let b = layer.pass(0.1, &scene);
        assert_eq!(b.create_ids, [id]);
        assert_eq!(b.create_symbols, [Kind::ActionBar.symbol()]);
        assert_eq!(Kind::ActionBar.symbol(), 3);
        let b = layer.pass(0.1, &scene);
        assert!(b.create_ids.is_empty(), "queued once");
    }

    /// 0x00764AF0 (`Floaty::Init` 0x00764580): the bar has the owner it was given, is not shown until its own update shows
    /// it, and never runs out.
    #[test]
    fn action_bar_floaty_init_0x00764ae0_starts_as_a_base_floaty() {
        let mut layer = FloatyLayer::default();
        let scene = bar_scene(0.25, false);
        layer.ensure_bar(7);
        let id = layer.bars[&7];
        assert_eq!(layer.floaties[&id].owner, 7);
        assert_eq!(layer.floaties[&id].kind, Kind::ActionBar);
        let b = layer.pass(0.1, &scene);
        assert!(b.show_ids.is_empty(), "not shown the frame it is made");
        let b = layer.pass(0.1, &scene);
        assert_eq!(b.show_ids, [id], "shown by its update");
        for _ in 0..5 {
            let b = layer.pass(1000.0, &scene);
            assert!(b.destroy_ids.is_empty(), "never runs out");
        }
        assert_eq!(layer.bars.get(&7), Some(&id));
        assert!(layer.floaties.contains_key(&id));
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
        fn in_sight(&self, _owner: u32, _at: Vec3) -> bool {
            true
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
        let mut w = crate::world::World::default();
        let c = area_creatures(&mut w, 1)[0];
        crate::world::objects::scene::set_visible(
            &mut crate::scripting::delivery::functions(&mut w).game,
            c,
            false,
            0.1,
            0.1,
        );
        assert!(!w.model_state(c).unwrap().scene.shown());
        for party in [false, true] {
            for mode in MODES {
                for tactical in [false, true] {
                    assert_eq!(
                        creature_arrow(w.place(c).unwrap(), Some(1), party, mode, tactical),
                        arrow_kind_and_shows(party, mode, tactical),
                        "{party} {mode:?} {tactical}"
                    );
                }
            }
        }
        assert_eq!(
            creature_arrow(w.place(c).unwrap(), Some(1), false, GameMode::Combat, false),
            (ARROW_OTHER, true)
        );
        assert_eq!(
            creature_arrow(w.place(c).unwrap(), Some(1), true, GameMode::Combat, true),
            (ARROW_PARTY, true)
        );
        assert_eq!(
            creature_arrow(w.place(c).unwrap(), Some(2), false, GameMode::Combat, false),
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

    /// `~CCObject` (0x0069A140) erases every floaty a destroyed object owns from the floaty layer
    /// (`ObjectMap::EraseAllWithValue` 0x0063DD70, the call at 0x0069A1C3). Each one is hidden and destroyed, and another
    /// object's floaty stays.
    #[test]
    fn ccobject_destructor_0x0069a140_erases_the_destroyed_objects_floaties() {
        let (mut h, ids) = host(2);
        let (gone, kept) = (ids[0], ids[1]);
        let mut layer = FloatyLayer::default();
        let options = Choices::default();
        layer.play_line(&h, 1, 0, false, 0, gone, "Hm.");
        layer.play_line(&h, 2, 0, false, 0, kept, "Well.");
        let owned = |layer: &FloatyLayer, owner: u32| -> Vec<u32> {
            layer
                .floaties
                .iter()
                .filter(|(_, f)| f.owner == owner)
                .map(|(id, _)| *id)
                .collect()
        };
        let theirs = owned(&layer, gone);
        assert_eq!(theirs.len(), 1, "fixture: the line's floaty");
        let others = owned(&layer, kept);
        h.w.destroy(gone);
        layer.markers(&h, false, &options);
        assert!(owned(&layer, gone).is_empty());
        assert!(layer.batch.destroy_ids.contains(&theirs[0]));
        assert!(layer.batch.hide_ids.contains(&theirs[0]));
        assert_eq!(owned(&layer, kept), others);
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
    fn area_creatures(w: &mut crate::world::World, n: usize) -> Vec<u32> {
        (0..n)
            .map(|i| w.add(ObjectType::Creature, &format!("c{i}"), "", 1, crate::math::Vec3::ZERO))
            .collect()
    }

    /// 0x00725250-0x00725284 into `ShowFloatyIcon`: an object that has its icon has it remade at the show, the old one
    /// hidden and destroyed and a new one under a new id, queued with its name, though the icon is the same.
    #[test]
    fn on_show_0x00725200_an_icon_is_remade_under_a_new_id() {
        let mut w = crate::world::World::default();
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
        let mut w = crate::world::World::default();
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

    /// A host in the explore mode whose one creature of area 1 passes every test of `CCCreature::UpdateInteractionMarker`
    /// (0x006A52C0) but the first: shown, active, alive, seen by the party, at the camera and at the layout's point, with the
    /// hero (the controlled creature) in that area.
    fn marker_host() -> (Host, u32) {
        let (mut h, ids) = host(1);
        let c = ids[0];
        let hero = h.w.hero();
        h.w.put_in_area(hero, 1);
        *h.w.layout_origin_mut() = Some(Vec3::ZERO);
        crate::test_support::set_health(&mut h.w, c, 5.0);
        h.w.creature_data_mut(c).seen_by_party = true;
        h.w.switch_mode_at_once(GameMode::Explore, true);
        (h, c)
    }

    /// The highlighted byte (+0x42D) set on `id` alone, as `UpdateHighlightedObject` (0x0070D6E0) leaves it with `id` the
    /// cursor object; none set with none.
    fn hover(h: &mut Host, id: Option<u32>) {
        for o in h.w.ids() {
            if let Some(m) = h.w.model_state_mut(o) {
                m.highlighted = Some(o) == id;
            }
        }
    }

    /// 0x006A52C0: with the tests passed the plate is made (`CreateStatsFloaty` 0x0069E4F0), and only where there is none
    /// (+0xC64), so the next update keeps the same one; when a test fails it is removed (`DestroyStatsFloaty` 0x0069E520).
    #[test]
    fn update_interaction_marker_0x006a52c0_makes_the_plate_once_and_destroys_it() {
        let (mut h, c) = marker_host();
        let mut layer = FloatyLayer::default();
        hover(&mut h, Some(c));
        layer.markers(&h, false, &Choices::default());
        let first = layer.find(c, Kind::Stats).expect("hovered: a plate");
        layer.markers(&h, false, &Choices::default());
        assert_eq!(layer.find(c, Kind::Stats), Some(first), "the same plate");
        assert_eq!(layer.stats.len(), 1);
        layer.batch = Batch::default();
        hover(&mut h, None);
        layer.markers(&h, false, &Choices::default());
        assert_eq!(layer.find(c, Kind::Stats), None, "neither target, hover nor force");
        assert_eq!(layer.batch.destroy_ids, [first]);
        layer.markers(&h, true, &Choices::default());
        assert!(layer.find(c, Kind::Stats).is_some(), "force alone makes it");
    }

    /// 0x006A52C0: a plate the creature has goes when it becomes inactive or has a deactivation pending (0x006A52F0), dies
    /// (0x006A530D) or is no longer seen by the party (slot 0x1A0, 0x006A5355), though it is still hovered.
    #[test]
    fn update_interaction_marker_0x006a52c0_a_failed_test_destroys_the_plate() {
        let fails: [fn(&mut Host, u32); 4] = [
            |h, c| h.w.activity_mut(c).unwrap().active = false,
            |h, c| h.w.activity_mut(c).unwrap().deactivating = true,
            |h, c| crate::test_support::set_health(&mut h.w, c, 0.0),
            |h, c| h.w.creature_data_mut(c).seen_by_party = false,
        ];
        for (i, fail) in fails.iter().enumerate() {
            let (mut h, c) = marker_host();
            let mut layer = FloatyLayer::default();
            hover(&mut h, Some(c));
            layer.markers(&h, false, &Choices::default());
            assert!(layer.find(c, Kind::Stats).is_some(), "case {i}: made");
            fail(&mut h, c);
            layer.markers(&h, false, &Choices::default());
            assert_eq!(layer.find(c, Kind::Stats), None, "case {i}: destroyed");
        }
    }

    /// 0x006A5374-0x006A53BF: past the stats part, whatever its answer, a creature whose progress is not 0.0 gets its
    /// action bar (kind 4, +0xC68) once; the bar stays when the progress is back to 0 and not held (no removal here).
    #[test]
    fn update_interaction_marker_0x006a52c0_the_action_bar_is_made_once_and_kept() {
        let (mut h, c) = marker_host();
        let mut layer = FloatyLayer::default();
        layer.markers(&h, false, &Choices::default());
        assert_eq!(layer.find(c, Kind::ActionBar), None, "no progress, no bar");
        h.w.progress_mut(c).unwrap().value = 0.25;
        layer.markers(&h, false, &Choices::default());
        let bar = layer.find(c, Kind::ActionBar).expect("a bar with no plate");
        assert_eq!(layer.find(c, Kind::Stats), None);
        layer.markers(&h, false, &Choices::default());
        assert_eq!(layer.find(c, Kind::ActionBar), Some(bar), "made once");
        *h.w.progress_mut(c).unwrap() = SubActionProgress::default();
        layer.markers(&h, false, &Choices::default());
        assert_eq!(layer.find(c, Kind::ActionBar), Some(bar), "kept at 0");
    }

    /// 0x006A5388-0x006A53A5: the held byte (+0x14) alone makes the bar, and a NaN progress counts as not 0 (`JP` at
    /// 0x006A5393 takes the unordered compare).
    #[test]
    fn update_interaction_marker_0x006a52c0_held_or_nan_progress_makes_the_bar() {
        let held = SubActionProgress {
            held: true,
            ..SubActionProgress::default()
        };
        let nan = SubActionProgress {
            value: f32::NAN,
            ..SubActionProgress::default()
        };
        for (name, progress) in [("held", held), ("NaN", nan)] {
            let (mut h, c) = marker_host();
            *h.w.progress_mut(c).unwrap() = progress;
            let mut layer = FloatyLayer::default();
            layer.markers(&h, false, &Choices::default());
            assert!(layer.find(c, Kind::ActionBar).is_some(), "{name}");
        }
    }

    /// 0x0070D343-0x0070D34A: with no controlled creature (`GetControlledCreature` null) no object's marker is called: the
    /// key held gives no plate, and a creature's progress no action bar.
    #[test]
    fn update_interaction_markers_0x0070d340_no_controlled_creature_no_markers() {
        let (mut h, c) = marker_host();
        h.w.progress_mut(c).unwrap().value = 0.25;
        let mut layer = FloatyLayer::default();
        layer.markers(&h, true, &Choices::default());
        assert!(layer.find(c, Kind::Stats).is_some(), "fixture: controlled, a plate");
        h.w.party_state_mut().selection.put(&[]);
        let mut layer = FloatyLayer::default();
        hover(&mut h, Some(c));
        layer.markers(&h, true, &Choices::default());
        assert_eq!(layer.find(c, Kind::Stats), None);
        assert_eq!(layer.find(c, Kind::ActionBar), None);
    }

    /// 0x0070D360, 0x0070D3B5: the walk is over the controlled creature's area's list (+0x690): a creature of another area,
    /// passing every other test, has no marker call.
    #[test]
    fn update_interaction_markers_0x0070d340_walks_only_the_controlled_creatures_area() {
        let (mut h, c) = marker_host();
        let other = h.w.add(ObjectType::Creature, "far", "", 2, Vec3::ZERO);
        crate::world::objects::scene::set_visible(
            &mut crate::scripting::delivery::functions(&mut h.w).game,
            other,
            true,
            0.0,
            0.0,
        );
        crate::test_support::set_health(&mut h.w, other, 5.0);
        h.w.creature_data_mut(other).seen_by_party = true;
        let mut layer = FloatyLayer::default();
        layer.markers(&h, true, &Choices::default());
        assert!(layer.find(c, Kind::Stats).is_some(), "the area's creature");
        assert_eq!(layer.find(other, Kind::Stats), None, "another area's");
    }

    /// 0x0070D36B-0x0070D395 into slot 0x1A8 (0x0070D3E8-0x0070D3F2): the highlight key's `IsDown` is the marker's force
    /// argument: held, an unhovered, untargeted creature has its plate; released, it has none.
    #[test]
    fn update_interaction_markers_0x0070d340_the_highlight_key_forces_the_creatures_plate() {
        let (h, c) = marker_host();
        let mut layer = FloatyLayer::default();
        layer.markers(&h, false, &Choices::default());
        assert_eq!(layer.find(c, Kind::Stats), None, "released");
        layer.markers(&h, true, &Choices::default());
        assert!(layer.find(c, Kind::Stats).is_some(), "held");
    }

    /// 0x0070D3DD-0x0070D3E4: an id that names no object is passed over and the walk goes on to the next.
    #[test]
    fn update_interaction_markers_0x0070d340_a_gone_object_is_passed_over() {
        let (mut h, ids) = host(3);
        let hero = h.w.hero();
        h.w.put_in_area(hero, 1);
        *h.w.layout_origin_mut() = Some(Vec3::ZERO);
        for &id in &ids {
            crate::test_support::set_health(&mut h.w, id, 5.0);
            h.w.creature_data_mut(id).seen_by_party = true;
        }
        h.w.switch_mode_at_once(GameMode::Explore, true);
        h.w.destroy(ids[1]);
        let mut layer = FloatyLayer::default();
        layer.markers(&h, true, &Choices::default());
        assert!(layer.find(ids[0], Kind::Stats).is_some());
        assert_eq!(layer.find(ids[1], Kind::Stats), None);
        assert!(layer.find(ids[2], Kind::Stats).is_some(), "the walk goes on");
    }

    /// A host with one shown creature of area 1, tagged "npc", made a plot giver (+0x25A) and, by its tag in the journal's
    /// destinations, a plot destination (+0x259).
    fn plot_host() -> (Host, u32) {
        let (mut h, ids) = host(1);
        let c = ids[0];
        let o = h.w.get_mut(c).unwrap();
        o.tag = "npc".into();
        h.w.standing_mut(c).unwrap().map_marker.plot_giver = true;
        h.w.plots_mut().journal.destinations.push(("npc".into(), Vec::new()));
        (h, c)
    }

    fn icon_now(h: &Host, c: u32, plot_assist: bool) -> &'static str {
        plot_icon_of(h, h.w.get(c).unwrap(), c, plot_assist)
    }

    /// `CCObject::UpdatePlotMarker` (0x006979A0): an object whose visible byte (+0x1AC) is clear gets the empty icon (the CMP
    /// at 0x006979E0), a destination and a giver though it is.
    #[test]
    fn update_plot_marker_0x006979a0_a_hidden_object_gets_no_icon() {
        let (mut h, c) = plot_host();
        assert_eq!(icon_now(&h, c, true), "PlotDestination");
        crate::world::objects::scene::set_visible(
            &mut crate::scripting::delivery::functions(&mut h.w).game,
            c,
            false,
            0.0,
            0.0,
        );
        assert_eq!(icon_now(&h, c, true), "");
    }

    /// 0x006979A0: with PlotAssist off (ClientOptions +0xA8, `JZ` at 0x00697A07) no object gets an icon.
    #[test]
    fn update_plot_marker_0x006979a0_plot_assist_off_gives_no_icon() {
        let (h, c) = plot_host();
        assert_eq!(icon_now(&h, c, false), "");
    }

    /// 0x006979A0: a party member (`CCParty::IsInParty` 0x00631830, `JNZ` at 0x00697A2C) gets the empty icon, a destination
    /// and a giver though it is.
    #[test]
    fn update_plot_marker_0x006979a0_a_party_member_gets_no_icon() {
        let (mut h, c) = plot_host();
        h.members = vec![c];
        assert_eq!(icon_now(&h, c, true), "");
    }

    /// 0x006979A0: the destination byte (+0x259) is tested first (0x00697A2E): a destination that is also a giver gets
    /// `PlotDestination`.
    #[test]
    fn update_plot_marker_0x006979a0_a_destination_wins_over_a_giver() {
        let (h, c) = plot_host();
        assert_eq!(icon_now(&h, c, true), "PlotDestination");
    }

    /// 0x006979A0: a giver that is no destination gets `PlotGiver` (+0x25A, 0x00697A3D); an object that is neither gets
    /// the empty icon (`JZ` at 0x00697A44).
    #[test]
    fn update_plot_marker_0x006979a0_a_giver_gets_plot_giver_and_neither_none() {
        let (mut h, c) = plot_host();
        h.w.plots_mut().journal.destinations.clear();
        assert_eq!(icon_now(&h, c, true), "PlotGiver");
        h.w.standing_mut(c).unwrap().map_marker.plot_giver = false;
        assert_eq!(icon_now(&h, c, true), "");
    }

    /// 0x006979A0 hands its icon to `ShowFloatyIcon` (0x0063FCF0, called at 0x00697A61) whatever it is, the empty string
    /// too: an object given `PlotGiver` loses it when its marker is updated with PlotAssist off, both at the layer's show
    /// and through the markers.
    #[test]
    fn update_plot_marker_0x006979a0_the_empty_icon_takes_the_old_one_away() {
        let (mut h, c) = plot_host();
        h.w.plots_mut().journal.destinations.clear();
        let mut layer = FloatyLayer::default();
        layer.on_show(&h.w, Some(1), |o, id| plot_icon_of(&h, o, id, true));
        assert_eq!(icons_of(&layer, c).len(), 1);
        assert_eq!(layer.batch.icon_names, ["PlotGiver"]);
        layer.on_show(&h.w, Some(1), |o, id| plot_icon_of(&h, o, id, false));
        assert!(icons_of(&layer, c).is_empty(), "at the show");

        let on = Choices {
            plot_assist: true,
            ..Choices::default()
        };
        let mut layer = FloatyLayer::default();
        layer.markers(&h, false, &on);
        assert_eq!(icons_of(&layer, c).len(), 1);
        layer.markers(&h, false, &Choices::default());
        assert!(icons_of(&layer, c).is_empty(), "through the markers");
    }

    /// 0x0072522F-0x00725239: only the controlled creature's area's objects are given their markers: another area's keep
    /// their icons and are given none.
    #[test]
    fn on_show_0x00725200_other_areas_objects_are_left_alone() {
        let mut w = crate::world::World::default();
        let here = area_creatures(&mut w, 1)[0];
        let there = w.add(ObjectType::Creature, "far", "", 2, crate::math::Vec3::ZERO);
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
        let mut w = crate::world::World::default();
        let all = area_creatures(&mut w, 4);
        let placeable = w.add(ObjectType::Placeable, "chest", "", 1, crate::math::Vec3::ZERO);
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
        let mut w = crate::world::World::default();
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
        assert!((hit.x + hit.z).abs() < 1e-4, "{hit:?}");
        assert!(hit.x > 0.0);
        assert_eq!(edge_crossing(from, Vec3::new(1.0, 1.0, -10.0), &planes), None);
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
        let mut tree = Tree::default();
        stage_size(&mut tree, "GUI.UpdateFloatyLayerStageSize 1920 1080");
        assert_eq!(tree.floaty_stage, Some((1920.0, 1080.0)));
    }

    /// 0x0060684D-0x00606856: the two words are moved as they are, width to width and height to height: no rounding,
    /// no scaling, no swap.
    #[test]
    fn update_floaty_layer_stage_size_0x00606840_the_size_is_copied_as_it_is() {
        let mut tree = Tree::default();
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
        let mut tree = Tree::default();
        stage_size(&mut tree, "GUI.UpdateFloatyLayerStageSize 1920 1080");
        stage_size(&mut tree, "GUI.UpdateFloatyLayerStageSize 1024 768");
        assert_eq!(tree.floaty_stage, Some((1024.0, 768.0)));
    }

    /// `Math::Plane::IntersectSegment` (0x004D4300): only a dot of exactly 0 crosses nowhere. A segment that leans across the
    /// plane by less than a billionth still crosses it, at the place the division gives.
    #[test]
    fn intersect_segment_0x004d4300_only_a_dot_of_zero_crosses_nowhere() {
        let planes = [(Vec3::Z, 0.0)];
        let hit = edge_crossing(Vec3::new(0.0, 0.0, -2.5e-10), Vec3::new(1.0, 0.0, 2.5e-10), &planes).unwrap();
        assert!((hit.x - 0.5).abs() < 1e-6, "{hit:?}");
        assert_eq!(
            edge_crossing(Vec3::new(0.0, 0.0, 1.0), Vec3::new(1.0, 0.0, 1.0), &planes),
            None,
            "along the plane"
        );
    }

    /// `GetOffscreenIndicatorPosition` (0x006960C0): of the planes a line crosses, the crossing nearest its start is kept.
    #[test]
    fn get_offscreen_indicator_position_0x006960c0_keeps_the_crossing_nearest_the_start() {
        // Two walls ahead along x, at 2 and at 5.
        let planes = [(Vec3::X, -5.0), (Vec3::X, -2.0)];
        let hit = edge_crossing(Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0), &planes).unwrap();
        assert_eq!(hit, Vec3::new(2.0, 0.0, 0.0));
        // The clamp: a wall past the line's end is not crossed.
        assert_eq!(edge_crossing(Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), &planes), None);
    }

    /// The four sides of a view 4 m wide and high around the z axis, faced inward: x = ±2 and y = ±2.
    fn sides() -> [(Vec3, f32); 4] {
        [
            (Vec3::new(-1.0, 0.0, 0.0), 2.0),
            (Vec3::new(1.0, 0.0, 0.0), 2.0),
            (Vec3::new(0.0, -1.0, 0.0), 2.0),
            (Vec3::new(0.0, 1.0, 0.0), 2.0),
        ]
    }

    /// 0x006960C0: a line from the pivot to a point inside the view crosses none of its sides (best still FLT_MAX at
    /// 0x00696448), so no crossing is given and the first projection, the point's own, stays the answer.
    #[test]
    fn get_offscreen_indicator_position_0x006960c0_no_crossing_keeps_the_point() {
        assert_eq!(edge_crossing(Vec3::ZERO, Vec3::new(1.0, -1.5, 30.0), &sides()), None);
    }

    /// 0x006960C0: the crossing is measured from the line's start, the pivot (slots 0x30 + 0x34), not its end: of two walls
    /// a line from x = 10 back to 0 crosses, the one at 5 is kept.
    #[test]
    fn get_offscreen_indicator_position_0x006960c0_measures_from_the_pivot() {
        let planes = [(Vec3::X, -2.0), (Vec3::X, -5.0)];
        let hit = edge_crossing(Vec3::new(10.0, 0.0, 0.0), Vec3::ZERO, &planes).unwrap();
        assert_eq!(hit, Vec3::new(5.0, 0.0, 0.0));
    }

    /// 0x006960C0 keeps the nearest crossing whatever the planes' order (each replaced only by a strictly nearer one,
    /// 0x00696425): the near wall listed first or last.
    #[test]
    fn get_offscreen_indicator_position_0x006960c0_the_nearest_crossing_whatever_the_order() {
        let near = (Vec3::X, -2.0);
        let far = (Vec3::X, -5.0);
        let to = Vec3::new(10.0, 0.0, 0.0);
        assert_eq!(
            edge_crossing(Vec3::ZERO, to, &[near, far]),
            Some(Vec3::new(2.0, 0.0, 0.0))
        );
        assert_eq!(
            edge_crossing(Vec3::ZERO, to, &[far, near]),
            Some(Vec3::new(2.0, 0.0, 0.0))
        );
    }

    /// `IntersectSegment` (0x004D4300) with the clamp on (PUSH 1 at 0x006963C8): a crossing at either end of the segment
    /// (t of 0 or 1) counts; one past either end (the clamped t unequal to t, 0x004D43E7) does not.
    #[test]
    fn intersect_segment_0x004d4300_the_clamp_takes_the_ends_and_nothing_past_them() {
        let wall = [(Vec3::X, -1.0)];
        let to_the_wall = edge_crossing(Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), &wall);
        assert_eq!(to_the_wall, Some(Vec3::new(1.0, 0.0, 0.0)), "t = 1");
        let from_the_wall = edge_crossing(Vec3::new(1.0, 0.0, 0.0), Vec3::new(3.0, 0.0, 0.0), &wall);
        assert_eq!(from_the_wall, Some(Vec3::new(1.0, 0.0, 0.0)), "t = 0");
        assert_eq!(
            edge_crossing(Vec3::new(2.0, 0.0, 0.0), Vec3::new(3.0, 0.0, 0.0), &wall),
            None,
            "t < 0"
        );
        assert_eq!(
            edge_crossing(Vec3::ZERO, Vec3::new(0.5, 0.0, 0.0), &wall),
            None,
            "t > 1"
        );
    }

    /// `IntersectSegment` (0x004D4300): the crossing is from + (to - from) * t, t = -(n.from + d) / n.(to - from), the
    /// point on the segment itself, which 0x0069648E projects. A side the line leaves by is found with its y and z.
    #[test]
    fn get_offscreen_indicator_position_0x006960c0_the_crossing_is_on_the_line() {
        let hit = edge_crossing(Vec3::ZERO, Vec3::new(4.0, 1.0, 8.0), &sides()).unwrap();
        assert_eq!(hit, Vec3::new(2.0, 0.5, 4.0));
    }

    /// A frame over a world: the party and the rooms the test gives, every place on the stage at its own x and y, 10 m away.
    #[derive(Default)]
    struct Host {
        w: World,
        members: Vec<u32>,
        room_level: bool,
        rooms: HashMap<u32, i32>,
        heights: HashMap<i32, f32>,
        /// The objects whose slot 0x19C (`CanGlow`) answers false; every other answers true.
        unlit: Vec<u32>,
        /// The places `IsObjectOnScreen` refuses; every other is on the screen.
        off_screen: Vec<Vec3>,
        /// The rooms' states (+0x100) the test gives; a room without one has none.
        room_states: HashMap<i32, crate::world::rooms::RoomSeen>,
        /// Every ray cast is blocked.
        blocked: bool,
        /// The rays asked: from, to, mask.
        rays: std::cell::RefCell<Vec<(Vec3, Vec3, u32)>>,
    }

    impl Frame for Host {
        fn world(&self) -> &World {
            &self.w
        }
        fn members(&self) -> &[u32] {
            &self.members
        }
        fn area(&self) -> Option<u32> {
            Some(1)
        }
        fn data(&self) -> Option<&dyn Data> {
            None
        }
        fn tactical(&self) -> bool {
            false
        }
        fn name(&self, owner: u32) -> String {
            format!("name {owner}")
        }
        fn world_to_stage(&self, at: Vec3) -> Option<(f32, f32, bool)> {
            Some((at.x, at.y, true))
        }
        fn distance(&self, _at: Vec3) -> f32 {
            10.0
        }
        fn on_screen(&self, at: Vec3) -> bool {
            !self.off_screen.contains(&at)
        }
        fn offscreen_indicator_position(&self, at: Vec3) -> (i32, i32) {
            (at.x as i32, at.z as i32)
        }
        fn eye(&self) -> Vec3 {
            Vec3::ZERO
        }
        fn can_glow(&self, id: u32) -> bool {
            !self.unlit.contains(&id)
        }
        fn room_level(&self) -> bool {
            self.room_level
        }
        fn room_of(&self, object: u32) -> Option<i32> {
            self.rooms.get(&object).copied()
        }
        fn room_state(&self, room: i32) -> Option<crate::world::rooms::RoomSeen> {
            self.room_states.get(&room).copied()
        }
        fn ray_clear(&self, from: Vec3, to: Vec3, mask: u32) -> bool {
            self.rays.borrow_mut().push((from, to, mask));
            !self.blocked
        }
        fn apr_base_height(&self, appearance: i32, _female: bool) -> Option<f32> {
            self.heights.get(&appearance).copied()
        }
    }

    /// A host with `n` creatures of area 1, shown.
    fn host(n: usize) -> (Host, Vec<u32>) {
        let mut h = Host::default();
        let ids = area_creatures(&mut h.w, n);
        for &id in &ids {
            crate::world::objects::scene::set_visible(
                &mut crate::scripting::delivery::functions(&mut h.w).game,
                id,
                true,
                0.0,
                0.0,
            );
        }
        (h, ids)
    }

    /// A host whose controlled creature (the hero) stands in an area with a layout at the origin, and a shown creature of
    /// that area at the layout's point.
    fn near_focus_host() -> (Host, u32) {
        let mut h = Host::default();
        let hero = h.w.hero();
        let area = h.w.add(
            ObjectType::Area,
            "area",
            "",
            crate::scripting::value::OBJECT_INVALID,
            Vec3::ZERO,
        );
        h.w.put_in_area(hero, area);
        *h.w.layout_origin_mut() = Some(Vec3::ZERO);
        let c = h.w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
        crate::world::objects::scene::set_visible(
            &mut crate::scripting::delivery::functions(&mut h.w).game,
            c,
            true,
            0.0,
            0.0,
        );
        (h, c)
    }

    /// `ScriptCommand::DISPLAYFLOATYMESSAGE` (0x00662180) run by the hero's script, and the layer taking what it asked.
    fn display_floaty_message(
        h: &mut Host,
        object: u32,
        text: &str,
        style: i32,
        colour: i32,
        duration: f32,
    ) -> FloatyLayer {
        use crate::scripting::value::Value;
        let hero = h.w.hero();
        let args = [
            Value::Object(object),
            Value::String(std::sync::Arc::from(text)),
            Value::Int(style),
            Value::Int(colour),
            Value::Float(duration),
        ];
        crate::game::combat::tests::call(
            &mut h.w,
            hero,
            crate::scripting::commands::names::DISPLAY_FLOATY_MESSAGE,
            &args,
        );
        let requests = std::mem::take(&mut h.w.interface_mut().floaties);
        let mut layer = FloatyLayer::default();
        layer.requests_taken(&*h, &Choices::default(), requests);
        layer
    }

    /// 0x00662180: an object near the camera focus (0x007C4AE0 true) is sent the message built of the arguments as given
    /// (0x0064F5D0 at 0x006622B9, `Messages::Send` at 0x006622C8), which a creature shows as a message floaty.
    #[test]
    fn display_floaty_message_0x00662180_an_object_near_the_focus_shows_the_message() {
        let (mut h, c) = near_focus_host();
        let layer = display_floaty_message(&mut h, c, "Hello", 0, 7, 3.0);
        assert!(layer.find(c, Kind::Message).is_some());
        assert_eq!(layer.batch.message_strings, ["Hello"]);
        assert_eq!(layer.batch.message_styles, [0]);
        assert_eq!(layer.batch.message_colours, [7]);
        assert_eq!(layer.batch.message_durations, [3.0]);
    }

    /// 0x00662180: no object of the id (`GetObjectById` null, `JZ` at 0x0066228A) sends nothing, and the command does not
    /// fail (0 at 0x006622EB: the script runs to its end).
    #[test]
    fn display_floaty_message_0x00662180_no_object_sends_nothing() {
        let (mut h, _) = near_focus_host();
        let layer = display_floaty_message(&mut h, 0x7FFF_0000, "Hello", 0, 7, 3.0);
        assert!(layer.batch.message_ids.is_empty());
        assert!(layer.floaties.is_empty());
    }

    /// 0x00662180: an object `IsObjectNearCameraFocus` (0x007C4AE0) refuses (`JZ` at 0x00662297), 50 m from the layout's
    /// point in 2-D or not shown, is sent nothing.
    #[test]
    fn display_floaty_message_0x00662180_an_object_away_from_the_focus_is_sent_nothing() {
        let (mut h, c) = near_focus_host();
        h.w.place_mut(c).unwrap().position = Vec3::new(30.0, 40.0, 0.0);
        let layer = display_floaty_message(&mut h, c, "Hello", 0, 7, 3.0);
        assert!(layer.find(c, Kind::Message).is_none(), "50 m away");
        h.w.place_mut(c).unwrap().position = Vec3::ZERO;
        crate::world::objects::scene::set_visible(
            &mut crate::scripting::delivery::functions(&mut h.w).game,
            c,
            false,
            0.0,
            0.0,
        );
        let layer = display_floaty_message(&mut h, c, "Hello", 0, 7, 3.0);
        assert!(layer.find(c, Kind::Message).is_none(), "not shown");
    }

    /// [`near_focus_host`] with a shown placeable of the hero's area at the layout's point.
    fn near_focus_placeable() -> (Host, u32) {
        let (mut h, _) = near_focus_host();
        let hero = h.w.hero();
        let area = h.w.place(hero).unwrap().area;
        let p = h.w.add(ObjectType::Placeable, "chest", "", area, Vec3::ZERO);
        crate::world::objects::scene::set_visible(
            &mut crate::scripting::delivery::functions(&mut h.w).game,
            p,
            true,
            0.0,
            0.0,
        );
        (h, p)
    }

    /// `CCPlaceable::HandleMessage_DisplayFloatyMessage` (0x0074BE30, `PUSH 0x4` at 0x0074BE3F): whatever style the message
    /// carries, the placeable's floaty is a description.
    #[test]
    fn handle_message_display_floaty_message_0x0074be30_a_placeables_message_is_a_description() {
        for style in [0, STYLE_HIT, STYLE_CRITICAL, STYLE_AMBIENT, STYLE_DESCRIPTION] {
            let (mut h, p) = near_focus_placeable();
            let layer = display_floaty_message(&mut h, p, "Locked", style, 7, 3.0);
            let id = layer.find(p, Kind::Message).expect("the placeable's floaty");
            assert_eq!(layer.floaties[&id].style, STYLE_DESCRIPTION, "sent as {style}");
            assert_eq!(layer.batch.message_styles, [STYLE_DESCRIPTION], "sent as {style}");
        }
    }

    /// 0x0074BE30: the message's text (+8, 0x0074BE41), colour (+0x28, 0x0074BE37) and duration (+0x2C, 0x0074BE34) are
    /// passed on as they are, with the placeable as the owner (`PUSH ECX` at 0x0074BE45).
    #[test]
    fn handle_message_display_floaty_message_0x0074be30_passes_the_text_colour_and_duration() {
        let (mut h, p) = near_focus_placeable();
        let layer = display_floaty_message(&mut h, p, "Locked", 0, 0x00AB_CDEF, 4.5);
        let id = layer.find(p, Kind::Message).expect("the placeable's floaty");
        assert_eq!(layer.floaties[&id].owner, p);
        assert_eq!(layer.batch.message_strings, ["Locked"]);
        assert_eq!(layer.batch.message_colours, [0x00AB_CDEF]);
        assert_eq!(layer.batch.message_durations, [4.5]);
    }

    /// 0x0074BE30 has no test before its `AddMessageFloaty` (0x0063FAF0): a hit sent to a placeable is shown with both damage
    /// number options off, where a creature's (0x006A73E0) is dropped. Being a description, a second while the first stands
    /// is refused (`HasDescriptionFloaty` 0x0063C320).
    #[test]
    fn handle_message_display_floaty_message_0x0074be30_no_option_filters_a_placeables_message() {
        let (mut h, p) = near_focus_placeable();
        let options = Choices::default();
        assert!(!options.party_numbers && !options.hostile_numbers);
        let layer = display_floaty_message(&mut h, p, "Hit", STYLE_HIT, 7, 3.0);
        assert!(layer.find(p, Kind::Message).is_some(), "a placeable's hit is shown");

        let (mut h, c) = near_focus_host();
        let layer = display_floaty_message(&mut h, c, "Hit", STYLE_HIT, 7, 3.0);
        assert!(
            layer.find(c, Kind::Message).is_none(),
            "a creature's hit is not, the options off"
        );

        let (mut h, p) = near_focus_placeable();
        let mut layer = display_floaty_message(&mut h, p, "One", 0, 7, 3.0);
        let requests = vec![FloatyRequest::Message {
            object: p,
            text: "Two".into(),
            style: 0,
            colour: 7,
            duration: 3.0,
        }];
        layer.requests_taken(&h, &Choices::default(), requests);
        let mine = layer
            .floaties
            .values()
            .filter(|f| f.owner == p && f.kind == Kind::Message)
            .count();
        assert_eq!(mine, 1, "one description at a time");
    }

    /// `CCCreature::HandleMessage_DisplayFloatyMessage` (0x006A73E0): with the hostiles' damage numbers on, a creature's hit
    /// is shown by its cached IsHostile byte (+0x4E8, `if (!isHostile.Get()) return true;`), not by its group's hostility
    /// worked out now: of a group hostile to the party's with the byte clear it is dropped, of the party's group with the
    /// byte set it is shown.
    #[test]
    fn handle_message_display_floaty_message_0x006a73e0_the_cached_hostile_byte_decides() {
        use crate::game::party::membership::PARTY_GROUP;
        /// A group the test makes hostile to the party's.
        const FOE_GROUP: i32 = 1;
        let shown = |group: i32, cached: bool| {
            let (mut h, c) = near_focus_host();
            h.w.set_hostile(PARTY_GROUP, FOE_GROUP, true);
            h.w.standing_mut(c).unwrap().allegiance.group = group;
            h.w.creature_data_mut(c).hostility.is_hostile = cached;
            let requests = vec![FloatyRequest::Message {
                object: c,
                text: "12".into(),
                style: STYLE_HIT,
                colour: 7,
                duration: 3.0,
            }];
            let options = Choices {
                hostile_numbers: true,
                ..Choices::default()
            };
            let mut layer = FloatyLayer::default();
            layer.requests_taken(&h, &options, requests);
            layer.find(c, Kind::Message).is_some()
        };
        assert!(!shown(FOE_GROUP, false), "a hostile group, the byte clear");
        assert!(shown(PARTY_GROUP, true), "the party's group, the byte set");
    }

    /// Where the damager of [`signal_damage_host`] stands: off the screen.
    const DAMAGER_AT: Vec3 = Vec3::new(50.0, 0.0, 0.0);

    /// A host whose party member (the target) is on the screen and whose creature (the damager) is off it, its cached
    /// IsHostile byte set; every gate of `ScriptCommand::SIGNALDAMAGE` (0x00662310) passed.
    fn signal_damage_host() -> (Host, u32, u32) {
        let (mut h, ids) = host(2);
        let (target, damager) = (ids[0], ids[1]);
        crate::game::party::membership::set_follower_state(&mut h.w, target, crate::game::party::membership::ACTIVE);
        h.members = vec![target];
        h.w.place_mut(damager).unwrap().position = DAMAGER_AT;
        h.off_screen = vec![DAMAGER_AT];
        set_cached_hostile(&mut h, damager, true);
        (h, target, damager)
    }

    fn set_cached_hostile(h: &mut Host, c: u32, hostile: bool) {
        h.w.creature_data_mut(c).hostility.is_hostile = hostile;
    }

    /// SignalDamage (oDamager, oTarget) run by the hero's script and the layer taking what it asked: whether the damager's
    /// arrow is there after.
    fn signal(h: &mut Host, damager: u32, target: u32) -> bool {
        use crate::scripting::value::Value;
        let hero = h.w.hero();
        crate::game::combat::tests::call(
            &mut h.w,
            hero,
            crate::scripting::commands::names::SIGNAL_DAMAGE,
            &[Value::Object(damager), Value::Object(target)],
        );
        let requests = std::mem::take(&mut h.w.interface_mut().floaties);
        let mut layer = FloatyLayer::default();
        layer.requests_taken(&*h, &Choices::default(), requests);
        layer.find(damager, Kind::Offscreen).is_some()
    }

    /// 0x006623C8: with every gate passed, the layer's SignalDamage (0x0063FB80) is given the damager, whose arrow is made.
    #[test]
    fn signaldamage_0x00662310_every_gate_passed_gives_the_damagers_arrow() {
        let (mut h, target, damager) = signal_damage_host();
        assert!(signal(&mut h, damager, target));
    }

    /// `JZ` at 0x00662389: a target whose in-party byte (+0x4F8) is clear gives no arrow.
    #[test]
    fn signaldamage_0x00662310_a_target_not_in_the_party_gives_no_arrow() {
        let (mut h, target, damager) = signal_damage_host();
        h.members.clear();
        assert!(!signal(&mut h, damager, target));
    }

    /// `JZ` at 0x00662398: the damager's cached IsHostile byte (+0x4E8) decides, not its group's hostility now: a damager of
    /// a group hostile to the party's with the byte clear gives none, one of the party's group with it set gives the arrow.
    #[test]
    fn signaldamage_0x00662310_the_damagers_cached_hostile_byte_decides() {
        let (mut h, target, damager) = signal_damage_host();
        h.w.standing_mut(damager).unwrap().allegiance.group = 1;
        set_cached_hostile(&mut h, damager, false);
        assert!(crate::game::combat::hostile_to_group(
            &h.w,
            crate::game::party::membership::PARTY_GROUP,
            damager
        ));
        assert!(!signal(&mut h, damager, target), "byte clear");
        h.w.standing_mut(damager).unwrap().allegiance.group = crate::game::party::membership::PARTY_GROUP;
        set_cached_hostile(&mut h, damager, true);
        assert!(!crate::game::combat::hostile_to_group(
            &h.w,
            crate::game::party::membership::PARTY_GROUP,
            damager
        ));
        assert!(signal(&mut h, damager, target), "byte set");
    }

    /// `JZ` at 0x006623AB: a target that is not on the screen (IsObjectOnScreen 0x007C4D20) gives no arrow.
    #[test]
    fn signaldamage_0x00662310_a_target_off_the_screen_gives_no_arrow() {
        let (mut h, target, damager) = signal_damage_host();
        let at = h.w.place(target).unwrap().position;
        h.off_screen.push(at);
        assert!(!signal(&mut h, damager, target));
    }

    /// `JNZ` at 0x006623BE: a damager on the screen gives no arrow.
    #[test]
    fn signaldamage_0x00662310_a_damager_on_the_screen_gives_no_arrow() {
        let (mut h, target, damager) = signal_damage_host();
        h.off_screen.clear();
        assert!(!signal(&mut h, damager, target));
    }

    /// `CCParty::Remove` (0x006377E0) destroys the removed member's offscreen-indicator floaty (`RemoveFloaty` 0x0069E4C0 at
    /// 0x0063793D); the members left keep theirs.
    #[test]
    fn remove_0x006377e0_takes_the_members_arrow_away() {
        let (mut h, ids) = host(2);
        let (a, b) = (ids[0], ids[1]);
        for o in [a, b] {
            crate::game::party::membership::set_follower_state(&mut h.w, o, crate::game::party::membership::ACTIVE);
        }
        h.members = crate::game::party::membership::members(&h.w);
        let mut layer = FloatyLayer::default();
        layer.markers(&h, false, &Choices::default());
        assert!(layer.find(a, Kind::Offscreen).is_some());
        crate::game::party::membership::set_follower_state(&mut h.w, a, crate::game::party::membership::AVAILABLE);
        h.members = crate::game::party::membership::members(&h.w);
        layer.markers(&h, false, &Choices::default());
        assert!(layer.find(a, Kind::Offscreen).is_none());
        assert!(layer.find(b, Kind::Offscreen).is_some());
    }

    /// A host with a placeable and two creatures of area 1, shown: the placeable's id, then the creatures'.
    fn placeable_host() -> (Host, u32, u32, u32) {
        let (mut h, ids) = host(2);
        let p = h.w.add(ObjectType::Placeable, "chest", "", 1, Vec3::ZERO);
        crate::world::objects::scene::set_visible(
            &mut crate::scripting::delivery::functions(&mut h.w).game,
            p,
            true,
            0.0,
            0.0,
        );
        (h, p, ids[0], ids[1])
    }

    /// 0x0074CA4F: outside a level of rooms the placeable is in range whatever the rooms and the party.
    #[test]
    fn is_within_camera_range_0x0074ca20_outside_a_room_level_every_placeable() {
        let (mut h, p, a, _) = placeable_host();
        assert!(is_within_camera_range(&h, p), "no party, no rooms");
        h.members = vec![a];
        h.rooms = HashMap::from([(p, 4), (a, 7)]);
        assert!(is_within_camera_range(&h, p), "the member in another room");
    }

    /// 0x0074CA5E: on a level of rooms, no party is not in range; nor is a party whose members stand in no room
    /// (`GatherMemberRooms` 0x00635FD0 gathers none).
    #[test]
    fn is_within_camera_range_0x0074ca20_no_party_or_no_member_room_is_out() {
        let (mut h, p, a, _) = placeable_host();
        h.room_level = true;
        h.rooms = HashMap::from([(p, 4)]);
        assert!(!is_within_camera_range(&h, p), "no party");
        h.members = vec![a];
        assert!(!is_within_camera_range(&h, p), "the member in no room");
    }

    /// `IsObjectInMemberRoom` (0x00637460, 0x006374D7): the placeable's own room (+0x150) among the members' is in range;
    /// another room, or none, is not.
    #[test]
    fn is_within_camera_range_0x0074ca20_its_own_room_among_the_members() {
        let (mut h, p, near, far) = placeable_host();
        h.room_level = true;
        h.members = vec![far];
        h.rooms = HashMap::from([(p, 4), (near, 4), (far, 7)]);
        assert!(!is_within_camera_range(&h, p), "the member in another room");
        h.members.push(near);
        assert!(is_within_camera_range(&h, p), "a second member in its room");
        h.rooms.remove(&p);
        assert!(!is_within_camera_range(&h, p), "a placeable in no room");
    }

    /// `IsObjectInMemberRoom` (0x006374DF-0x00637527): through slot 0x24 (`AsPlaceable`, the placeable itself) its
    /// RoomID1 (+0x6A8) or RoomID2 (+0x6AC) among the members' rooms is in range, its own room none of theirs or none.
    #[test]
    fn is_within_camera_range_0x0074ca20_either_room_id_among_the_members() {
        let (mut h, p, a, _) = placeable_host();
        h.room_level = true;
        h.members = vec![a];
        h.rooms = HashMap::from([(p, 4), (a, 7)]);
        let set = |h: &mut Host, one: i32, two: i32| {
            if let Some(h) = h.w.placeable_mut(p) {
                h.rooms.room_1 = one;
            }
            if let Some(h) = h.w.placeable_mut(p) {
                h.rooms.room_2 = two;
            }
        };
        set(&mut h, 7, 3);
        assert!(is_within_camera_range(&h, p), "RoomID1");
        set(&mut h, 3, 7);
        assert!(is_within_camera_range(&h, p), "RoomID2");
        set(&mut h, 3, 5);
        assert!(!is_within_camera_range(&h, p), "neither");
        set(&mut h, 7, 3);
        h.rooms.remove(&p);
        assert!(is_within_camera_range(&h, p), "in no room, RoomID1 a member's");
    }

    /// `GatherMemberRooms` (0x00635FD0) holds no -1, so a RoomID of -1 matches none, though a member stands in no room.
    #[test]
    fn is_within_camera_range_0x0074ca20_a_room_id_of_minus_one_matches_none() {
        let (mut h, p, a, b) = placeable_host();
        h.room_level = true;
        h.members = vec![a, b];
        h.rooms = HashMap::from([(a, 7)]);
        if let Some(h) = h.w.placeable_mut(p) {
            h.rooms.room_1 = -1;
        }
        if let Some(h) = h.w.placeable_mut(p) {
            h.rooms.room_2 = -1;
        }
        assert!(!is_within_camera_range(&h, p));
    }

    /// A placeable at `x` metres from the camera, hovered, in the explore mode; whether its marker (0x0074CA80) is made.
    fn placeable_marked_at(x: f32) -> bool {
        let (mut h, p, _, _) = placeable_host();
        h.w.place_mut(p).unwrap().position = Vec3::new(x, 0.0, 0.0);
        h.w.switch_mode_at_once(GameMode::Explore, true);
        let mut layer = FloatyLayer::default();
        hover(&mut h, Some(p));
        layer.markers(&h, false, &Choices::default());
        layer.find(p, Kind::Stats).is_some()
    }

    /// 0x0074CA3C-0x0074CA46 (`s_range` 0x00C0CBC0): a placeable is in range to 50 m from the camera, that distance
    /// included, and not past it.
    #[test]
    fn is_within_camera_range_0x0074ca20_a_placeable_is_in_range_to_50_m() {
        assert!(placeable_marked_at(0.0), "fixture: at the camera");
        assert!(placeable_marked_at(PLACEABLE_RANGE), "at 50 m");
        assert!(!placeable_marked_at(PLACEABLE_RANGE + 0.5), "past 50 m");
    }

    /// 0x0074CA23 (`CCObject::IsWithinCameraRange` 0x00694DF0, 60 m at 0x00B03BF8): past 60 m a placeable is not in range.
    #[test]
    fn is_within_camera_range_0x0074ca20_past_60_m_a_placeable_is_out() {
        assert!(!placeable_marked_at(CAMERA_RANGE + 0.5));
    }

    /// A host in the explore mode whose one placeable of area 1, at the camera, passes every test of
    /// `CCPlaceable::UpdateInteractionMarker` (0x0074CA80) but the hover and the key.
    fn placeable_marker_host() -> (Host, u32) {
        let (mut h, p, _, _) = placeable_host();
        h.w.switch_mode_at_once(GameMode::Explore, true);
        (h, p)
    }

    /// One marker pass over the host, with the key and the hover (the highlighted byte, +0x42D) given; whether the placeable
    /// then has its stats floaty.
    fn marked(layer: &mut FloatyLayer, h: &mut Host, key: bool, hovered: Option<u32>, p: u32) -> bool {
        hover(h, hovered);
        layer.markers(h, key, &Choices::default());
        layer.find(p, Kind::Stats).is_some()
    }

    /// 0x0074CA80-0x0074CA91: the highlight key held or the pointer over it (+0x42D) lets the rest be tested; neither, no
    /// floaty.
    #[test]
    fn update_interaction_marker_0x0074ca80_needs_the_key_or_the_hover() {
        let (mut h, p) = placeable_marker_host();
        assert!(!marked(&mut FloatyLayer::default(), &mut h, false, None, p), "neither");
        assert!(marked(&mut FloatyLayer::default(), &mut h, true, None, p), "the key");
        assert!(
            marked(&mut FloatyLayer::default(), &mut h, false, Some(p), p),
            "the hover"
        );
    }

    /// The hover the placeable's marker reads (+0x42D, 0x0074CA80-0x0074CA91) is what `UpdateHighlightedObject` (0x0070D6E0)
    /// leaves: its floaty while it is the cursor object, none once the cursor is on nothing, and again none with the
    /// cursor on another object.
    #[test]
    fn update_interaction_marker_0x0074ca80_reads_the_byte_update_highlighted_object_sets() {
        let (mut h, p) = placeable_marker_host();
        let mut layer = FloatyLayer::default();
        crate::input::pick::update_highlighted_object(&mut h.w, Some(p));
        layer.markers(&h, false, &Choices::default());
        assert!(layer.find(p, Kind::Stats).is_some(), "the cursor object");
        crate::input::pick::update_highlighted_object(&mut h.w, None);
        layer.markers(&h, false, &Choices::default());
        assert_eq!(layer.find(p, Kind::Stats), None, "the cursor left it");
        let hero = h.w.hero();
        crate::input::pick::update_highlighted_object(&mut h.w, Some(p));
        crate::input::pick::update_highlighted_object(&mut h.w, Some(hero));
        layer.markers(&h, false, &Choices::default());
        assert_eq!(layer.find(p, Kind::Stats), None, "another object");
    }

    /// 0x0074CA9B-0x0074CA9F: slot 0x19C (`CCPlaceable::CanGlow` 0x0074BCF0) answering false gives no floaty, hovered though.
    #[test]
    fn update_interaction_marker_0x0074ca80_a_placeable_that_cannot_glow_has_none() {
        let (mut h, p) = placeable_marker_host();
        h.unlit = vec![p];
        assert!(!marked(&mut FloatyLayer::default(), &mut h, true, Some(p), p));
    }

    /// 0x0074CAAB-0x0074CAAF: out of camera range (slot 0x1A0, 0x0074CA20: here a room level the placeable's room is no
    /// member's) gives no floaty.
    #[test]
    fn update_interaction_marker_0x0074ca80_out_of_camera_range_has_none() {
        let (mut h, p) = placeable_marker_host();
        assert!(
            marked(&mut FloatyLayer::default(), &mut h, false, Some(p), p),
            "fixture"
        );
        h.room_level = true;
        assert!(!marked(&mut FloatyLayer::default(), &mut h, false, Some(p), p));
    }

    /// 0x0074CAB1-0x0074CAB8: a placeable whose interactive byte (+0x42C) is 0 has no floaty.
    #[test]
    fn update_interaction_marker_0x0074ca80_a_placeable_not_interactive_has_none() {
        let (mut h, p) = placeable_marker_host();
        h.w.standing_mut(p).unwrap().interaction.interactive = false;
        assert!(!marked(&mut FloatyLayer::default(), &mut h, false, Some(p), p));
    }

    /// 0x0074CABA-0x0074CAC1: a door (BaseType +0x638 of 1) has no floaty; another BaseType has.
    #[test]
    fn update_interaction_marker_0x0074ca80_a_door_has_none() {
        let (mut h, p) = placeable_marker_host();
        if let Some(h) = h.w.placeable_mut(p) {
            h.base_type = Some(crate::world::objects::door::DOOR_BASE_TYPE);
        }
        assert!(
            !marked(&mut FloatyLayer::default(), &mut h, false, Some(p), p),
            "a door"
        );
        if let Some(h) = h.w.placeable_mut(p) {
            h.base_type = Some(2);
        }
        assert!(
            marked(&mut FloatyLayer::default(), &mut h, false, Some(p), p),
            "another BaseType"
        );
    }

    /// 0x0074CACC-0x0074CAD9: an inactive placeable (slot 0x6C), or one whose deactivation is pending (+0x421), has none.
    #[test]
    fn update_interaction_marker_0x0074ca80_an_inactive_or_deactivating_placeable_has_none() {
        let (mut h, p) = placeable_marker_host();
        h.w.activity_mut(p).unwrap().active = false;
        assert!(
            !marked(&mut FloatyLayer::default(), &mut h, false, Some(p), p),
            "inactive"
        );
        h.w.activity_mut(p).unwrap().active = true;
        h.w.activity_mut(p).unwrap().deactivating = true;
        assert!(
            !marked(&mut FloatyLayer::default(), &mut h, false, Some(p), p),
            "deactivating"
        );
    }

    /// 0x0074CADB-0x0074CAE2: a placeable not shown in the world (+0x1AC) has none.
    #[test]
    fn update_interaction_marker_0x0074ca80_a_placeable_not_in_the_world_has_none() {
        let (mut h, p) = placeable_marker_host();
        crate::world::objects::scene::set_visible(
            &mut crate::scripting::delivery::functions(&mut h.w).game,
            p,
            false,
            0.0,
            0.0,
        );
        assert!(!marked(&mut FloatyLayer::default(), &mut h, false, Some(p), p));
    }

    /// 0x0074CAE4-0x0074CAEB: with its floaty made (+0x6C4), the next pass keeps the same one and adds none.
    #[test]
    fn update_interaction_marker_0x0074ca80_keeps_the_floaty_it_has() {
        let (mut h, p) = placeable_marker_host();
        let mut layer = FloatyLayer::default();
        assert!(marked(&mut layer, &mut h, false, Some(p), p));
        let first = layer.find(p, Kind::Stats);
        layer.batch = Batch::default();
        assert!(marked(&mut layer, &mut h, false, Some(p), p));
        assert_eq!(layer.find(p, Kind::Stats), first);
        assert!(layer.batch.create_ids.is_empty(), "none added");
    }

    /// 0x0074CB06-0x0074CB1D: a failed test removes the floaty it has (`RemoveFloaty` 0x0063DD00) and forgets it; with
    /// none, nothing is removed.
    #[test]
    fn update_interaction_marker_0x0074ca80_a_failed_test_removes_the_floaty() {
        let (mut h, p) = placeable_marker_host();
        let mut layer = FloatyLayer::default();
        assert!(marked(&mut layer, &mut h, false, Some(p), p));
        let first = layer.find(p, Kind::Stats).unwrap();
        layer.batch = Batch::default();
        assert!(!marked(&mut layer, &mut h, false, None, p));
        assert_eq!(layer.batch.destroy_ids, [first]);
        layer.batch = Batch::default();
        assert!(!marked(&mut layer, &mut h, false, None, p));
        assert!(layer.batch.destroy_ids.is_empty(), "none to remove");
    }

    /// `Floaty::Update` (0x00764820) raises the owner's place by its height and 0.1 m (0x00AE7D70); a creature's height is its
    /// apr_base cell as found, a 0 too (0x00748AAA), and the preset where the row has none.
    #[test]
    fn update_0x00764820_raises_the_place_by_the_height_and_a_tenth() {
        let (mut h, ids) = host(1);
        let at = |h: &Host| raised(h, ids[0]).unwrap().z;
        assert_eq!(at(&h), crate::gui::floaty_stats::APPEARANCE_HEIGHT + ABOVE);
        h.heights.insert(0, 0.0);
        assert_eq!(at(&h), ABOVE, "a found 0 is the height");
        h.heights.insert(0, 3.0);
        assert_eq!(at(&h), 3.0 + ABOVE);
        // Hidden: out of the world, no place.
        crate::world::objects::scene::set_visible(
            &mut crate::scripting::delivery::functions(&mut h.w).game,
            ids[0],
            false,
            0.0,
            0.0,
        );
        assert_eq!(raised(&h, ids[0]), None);
    }

    /// A scene the test steers: every owner at its id's x, put on the stage at that x plus `shift`; in front, in sight
    /// and in a showing mode as the cells say; `far` metres from the camera. The sight tests asked are kept.
    struct Sight {
        front: std::cell::Cell<bool>,
        sight: std::cell::Cell<bool>,
        mode: std::cell::Cell<bool>,
        far: std::cell::Cell<f32>,
        shift: std::cell::Cell<f32>,
        asked: std::cell::RefCell<Vec<u32>>,
    }

    impl Sight {
        fn new() -> Self {
            Self {
                front: std::cell::Cell::new(true),
                sight: std::cell::Cell::new(true),
                mode: std::cell::Cell::new(true),
                far: std::cell::Cell::new(10.0),
                shift: std::cell::Cell::new(0.0),
                asked: Default::default(),
            }
        }
    }

    impl Scene for Sight {
        fn place(&self, owner: u32) -> Option<Vec3> {
            Some(Vec3::new(owner as f32, 0.0, 0.0))
        }
        fn world_to_stage(&self, at: Vec3) -> Option<(f32, f32, bool)> {
            Some((at.x + self.shift.get(), 50.0, self.front.get()))
        }
        fn distance(&self, _at: Vec3) -> f32 {
            self.far.get()
        }
        fn mode_shows(&self) -> bool {
            self.mode.get()
        }
        fn in_sight(&self, owner: u32, _at: Vec3) -> bool {
            self.asked.borrow_mut().push(owner);
            self.sight.get()
        }
        fn stats(&self, _owner: u32) -> Stats {
            Stats::default()
        }
        fn arrow(&self, _owner: u32) -> Option<(i32, bool, (i32, i32))> {
            None
        }
        fn progress(&self, _owner: u32) -> Option<SubActionProgress> {
            None
        }
    }

    /// An icon for owner 5, past the pass it was made in; its id.
    fn sight_icon(layer: &mut FloatyLayer, scene: &Sight) -> u32 {
        layer.show_floaty_icon(5, "PlotGiver");
        layer.pass(0.1, scene).create_ids[0]
    }

    /// The stage place a pass sent for a floaty: x, y and the distance.
    fn sent_stage(b: &Batch, id: u32) -> Option<(f32, f32, f32)> {
        let i = b.update_ids.iter().position(|&u| u == id)?;
        let v = &b.update_values[i * 5..i * 5 + 3];
        Some((v[0], v[1], v[2]))
    }

    /// 0x00764833: each update starts with the dirty byte (+0x21) cleared, so a stage place sent once is not sent again.
    #[test]
    fn update_0x00764820_clears_the_dirty_mark_each_update() {
        let scene = Sight::new();
        let mut layer = FloatyLayer::default();
        let id = sight_icon(&mut layer, &scene);
        assert_eq!(layer.pass(0.1, &scene).update_ids, [id], "first stage place");
        assert!(layer.floaties[&id].dirty, "marked by the stage place's change");
        assert!(layer.pass(0.1, &scene).update_ids.is_empty());
        assert!(!layer.floaties[&id].dirty, "cleared by the next update");
    }

    /// 0x0076483E-0x00764864: a lifetime above 0 is counted down by dt, and the floaty expires once it is below 0; the
    /// pass removes it with no stage place sent.
    #[test]
    fn update_0x00764820_a_lifetime_below_0_expires() {
        let scene = Sight::new();
        let mut layer = FloatyLayer::default();
        let id = layer.add_message_floaty(5, "Hm.", 0, WHITE, 0.0, None).unwrap();
        layer.pass(0.1, &scene);
        assert_eq!(layer.floaties[&id].lifetime, MESSAGE_EXTRA);
        layer.pass(1.5, &scene);
        assert_eq!(layer.floaties[&id].lifetime, MESSAGE_EXTRA - 1.5);
        let b = layer.pass(1.0, &scene);
        assert!(!layer.floaties.contains_key(&id), "expired and removed");
        assert_eq!(b.destroy_ids, [id]);
        assert_eq!(sent_stage(&b, id), None);
    }

    /// 0x0076482F-0x0076483C: a lifetime at or below 0 is not counted, so one counted down to exactly 0 never expires.
    #[test]
    fn update_0x00764820_a_lifetime_at_0_never_runs_out() {
        let scene = Sight::new();
        let mut layer = FloatyLayer::default();
        let id = layer.add_message_floaty(5, "Hm.", 0, WHITE, 0.0, None).unwrap();
        layer.pass(0.1, &scene);
        layer.pass(MESSAGE_EXTRA, &scene);
        assert_eq!(layer.floaties[&id].lifetime, 0.0, "not below 0: not expired");
        layer.pass(100.0, &scene);
        assert_eq!(layer.floaties[&id].lifetime, 0.0, "not counted");
        assert!(!layer.floaties[&id].expired);
    }

    /// 0x00764877-0x007648AB: a floaty fixed at a place (+0x22, a hit's) is put on the stage there; any other at its owner's place.
    #[test]
    fn update_0x00764820_a_fixed_floaty_stays_at_its_place() {
        let scene = Sight::new();
        let mut layer = FloatyLayer::default();
        let hit = layer
            .add_message_floaty(5, "12", STYLE_HIT, WHITE, 0.0, Some(Vec3::new(30.0, 0.0, 0.0)))
            .unwrap();
        let line = layer.add_message_floaty(6, "Hm.", 0, WHITE, 0.0, None).unwrap();
        layer.pass(0.1, &scene);
        let b = layer.pass(0.1, &scene);
        assert_eq!(sent_stage(&b, hit), Some((30.0, 50.0, 10.0)));
        assert_eq!(sent_stage(&b, line), Some((6.0, 50.0, 10.0)));
    }

    /// 0x007648FE: a place behind the camera (`WorldToStage`'s flag false) is not shown, and a shown floaty is hidden.
    #[test]
    fn update_0x00764820_a_place_behind_the_camera_hides() {
        let scene = Sight::new();
        let mut layer = FloatyLayer::default();
        let id = sight_icon(&mut layer, &scene);
        assert_eq!(layer.pass(0.1, &scene).show_ids, [id]);
        scene.front.set(false);
        assert_eq!(layer.pass(0.1, &scene).hide_ids, [id]);
        assert!(!layer.floaties[&id].shown);
    }

    /// 0x0076490D, 0x0076491C: slot 2 (`IsKind`) with 1 or 2 is true for a stats plate and a message, which show in
    /// front with no sight test asked.
    #[test]
    fn update_0x00764820_stats_and_messages_need_no_sight() {
        let scene = Sight::new();
        scene.sight.set(false);
        let mut layer = FloatyLayer::default();
        layer.set_stats_floaty(4, true);
        let plate = layer.stats[&4];
        let line = layer.add_message_floaty(6, "Hm.", 0, WHITE, 0.0, None).unwrap();
        layer.pass(0.1, &scene);
        let b = layer.pass(0.1, &scene);
        assert_eq!(b.show_ids, [plate, line]);
        assert!(scene.asked.borrow().is_empty());
    }

    /// 0x00764922-0x0076497F: an icon out of sight is not shown, and one shown is hidden as it goes out of sight.
    #[test]
    fn update_0x00764820_an_icon_out_of_sight_hides() {
        let scene = Sight::new();
        scene.sight.set(false);
        let mut layer = FloatyLayer::default();
        let id = sight_icon(&mut layer, &scene);
        let b = layer.pass(0.1, &scene);
        assert!(b.show_ids.is_empty());
        assert_eq!(*scene.asked.borrow(), [5], "the icon's owner asked");
        scene.sight.set(true);
        assert_eq!(layer.pass(0.1, &scene).show_ids, [id]);
        scene.sight.set(false);
        assert_eq!(layer.pass(0.1, &scene).hide_ids, [id]);
    }

    /// The sight test is the icon's and the action bar's alike (`ActionBarFloaty::Update` 0x00764B20 runs the base's first).
    #[test]
    fn update_0x00764820_an_action_bar_needs_sight() {
        let scene = Sight::new();
        scene.sight.set(false);
        let mut layer = FloatyLayer::default();
        layer.ensure_bar(7);
        let id = layer.bars[&7];
        layer.pass(0.1, &scene);
        assert!(layer.pass(0.1, &scene).show_ids.is_empty());
        assert_eq!(*scene.asked.borrow(), [7], "the bar's owner asked");
        scene.sight.set(true);
        assert_eq!(layer.pass(0.1, &scene).show_ids, [id]);
    }

    /// 0x0076492F: an owner in a room not in view (+0x100 other than [`crate::world::rooms::RoomSeen::InView`]) is out of sight with no
    /// ray cast.
    #[test]
    fn update_0x00764820_a_room_not_in_view_gives_no_sight() {
        use crate::world::rooms::{RoomSeen::InView, RoomSeen::NeverSeen, RoomSeen::SeenBefore};
        let (mut h, ids) = host(1);
        h.rooms.insert(ids[0], 3);
        let at = Vec3::new(1.0, 2.0, 3.0);
        for (state, sees) in [(NeverSeen, false), (SeenBefore, false), (InView, true)] {
            h.room_states.insert(3, state);
            h.rays.borrow_mut().clear();
            assert_eq!(FrameScene(&h).in_sight(ids[0], at), sees, "state {state:?}");
            assert_eq!(
                h.rays.borrow().len(),
                usize::from(sees),
                "a ray only for a room in view"
            );
        }
    }

    /// 0x00764938-0x0076497F: with no room, or in one in view, the ray from the camera's place to the floaty's under
    /// 0x3024 decides.
    #[test]
    fn update_0x00764820_the_ray_from_the_camera_decides_sight() {
        use crate::world::rooms::RoomSeen::InView;
        let (mut h, ids) = host(1);
        let at = Vec3::new(1.0, 2.0, 3.0);
        assert!(FrameScene(&h).in_sight(ids[0], at), "no room, a clear ray");
        assert_eq!(*h.rays.borrow(), [(h.eye(), at, SIGHT_MASK)]);
        h.blocked = true;
        assert!(!FrameScene(&h).in_sight(ids[0], at), "no room, a blocked ray");
        h.rooms.insert(ids[0], 3);
        h.room_states.insert(3, InView);
        assert!(!FrameScene(&h).in_sight(ids[0], at), "in view, a blocked ray");
        h.blocked = false;
        assert!(FrameScene(&h).in_sight(ids[0], at), "in view, a clear ray");
    }

    /// 0x00764983-0x007649A0: only the explore, combat and party picker modes show a floaty; in another a shown one is hidden.
    #[test]
    fn update_0x00764820_another_mode_hides() {
        let scene = Sight::new();
        scene.mode.set(false);
        let mut layer = FloatyLayer::default();
        let id = sight_icon(&mut layer, &scene);
        assert!(layer.pass(0.1, &scene).show_ids.is_empty());
        scene.mode.set(true);
        assert_eq!(layer.pass(0.1, &scene).show_ids, [id]);
        scene.mode.set(false);
        assert_eq!(layer.pass(0.1, &scene).hide_ids, [id]);
    }

    /// 0x007649B1-0x007649B9: a floaty that should show is shown once (`Show` 0x007647E0), not again while it stays shown.
    #[test]
    fn update_0x00764820_shows_once() {
        let scene = Sight::new();
        let mut layer = FloatyLayer::default();
        let id = sight_icon(&mut layer, &scene);
        assert_eq!(layer.pass(0.1, &scene).show_ids, [id]);
        assert!(layer.pass(0.1, &scene).show_ids.is_empty());
        assert!(layer.floaties[&id].shown);
    }

    /// 0x007649C8-0x007649D0: a floaty that should not show is hidden only if it was shown, once.
    #[test]
    fn update_0x00764820_hides_only_a_shown_floaty() {
        let scene = Sight::new();
        scene.front.set(false);
        let mut layer = FloatyLayer::default();
        let id = sight_icon(&mut layer, &scene);
        assert!(layer.pass(0.1, &scene).hide_ids.is_empty(), "never shown");
        scene.front.set(true);
        layer.pass(0.1, &scene);
        scene.front.set(false);
        assert_eq!(layer.pass(0.1, &scene).hide_ids, [id]);
        assert!(layer.pass(0.1, &scene).hide_ids.is_empty(), "already hidden");
    }

    /// 0x00764A10-0x00764A32 (`Vector3::NotEquals3` 0x00764500): a shown floaty's x, y and distance from the camera are kept
    /// and it is marked dirty when any of them changed; unchanged, it is not.
    #[test]
    fn update_0x00764820_a_changed_stage_place_marks_dirty() {
        let scene = Sight::new();
        let mut layer = FloatyLayer::default();
        let id = sight_icon(&mut layer, &scene);
        assert_eq!(sent_stage(&layer.pass(0.1, &scene), id), Some((5.0, 50.0, 10.0)));
        assert_eq!(sent_stage(&layer.pass(0.1, &scene), id), None, "unchanged");
        scene.shift.set(2.0);
        assert_eq!(sent_stage(&layer.pass(0.1, &scene), id), Some((7.0, 50.0, 10.0)));
        scene.far.set(20.0);
        assert_eq!(sent_stage(&layer.pass(0.1, &scene), id), Some((7.0, 50.0, 20.0)));
        assert_eq!(layer.floaties[&id].stage, (7.0, 50.0, 20.0));
    }

    /// 0x007649D5: the stage place is taken only while shown, after the hide: a floaty hidden this update keeps the place it
    /// had and is not dirty, so the place it comes back at is sent.
    #[test]
    fn update_0x00764820_a_hidden_floaty_keeps_its_stage_place() {
        let scene = Sight::new();
        let mut layer = FloatyLayer::default();
        let id = sight_icon(&mut layer, &scene);
        layer.pass(0.1, &scene);
        scene.front.set(false);
        scene.shift.set(3.0);
        let b = layer.pass(0.1, &scene);
        assert_eq!(b.hide_ids, [id]);
        assert_eq!(sent_stage(&b, id), None, "not dirty");
        assert_eq!(layer.floaties[&id].stage, (5.0, 50.0, 10.0), "kept");
        scene.front.set(true);
        assert_eq!(sent_stage(&layer.pass(0.1, &scene), id), Some((8.0, 50.0, 10.0)));
    }

    /// `CAmbientDialogManager::PlayLine` (0x006FE4A0): a line is its speaker's ambient message, the entry's line before it
    /// removed; a voiced line shows only with the subtitles above 1; `EndEntry` (0x006FF020) removes the line's floaty.
    #[test]
    fn play_line_0x006fe4a0_replaces_the_entrys_line_and_end_entry_removes_it() {
        const ENTRY: u64 = 77;
        let (h, ids) = host(1);
        let speaker = ids[0];
        let mut layer = FloatyLayer::default();
        let lines = |layer: &FloatyLayer| -> Vec<u32> {
            layer
                .floaties
                .iter()
                .filter(|(_, f)| f.kind == Kind::Message)
                .map(|(id, _)| *id)
                .collect()
        };
        layer.play_line(&h, ENTRY, 0, false, 0, speaker, "Hm.");
        let first = lines(&layer);
        assert_eq!(first.len(), 1);
        assert_eq!(layer.floaties[&first[0]].style, STYLE_AMBIENT);
        // The same line again: left as it is.
        layer.play_line(&h, ENTRY, 0, false, 0, speaker, "Hm.");
        assert_eq!(lines(&layer), first);
        // The next line: the one before it goes.
        layer.play_line(&h, ENTRY, 1, false, 0, speaker, "Well.");
        let second = lines(&layer);
        assert_eq!(second.len(), 1);
        assert_ne!(second, first);
        // A voiced line with the subtitles at 1: the old line goes and none is shown.
        layer.play_line(&h, ENTRY, 2, true, 1, speaker, "Spoken.");
        assert!(lines(&layer).is_empty());
        layer.play_line(&h, ENTRY, 3, true, 2, speaker, "Spoken and shown.");
        assert_eq!(lines(&layer).len(), 1);
        // Still playing: kept. Ended: removed.
        layer.end_entries(|e| e == ENTRY);
        assert_eq!(lines(&layer).len(), 1);
        layer.end_entries(|_| false);
        assert!(lines(&layer).is_empty());
        assert!(layer.barks.is_empty());
    }

    /// `CAmbientDialogManager::EndEntry` (0x006FF020): an ended entry's line floaty (+0x20 not -1) is removed
    /// (`RemoveFloaty` at 0x006FF080), and the other entries' lines, still playing, stay.
    #[test]
    fn end_entry_0x006ff020_removes_only_the_ended_entrys_floaty() {
        let (h, ids) = host(2);
        let mut layer = FloatyLayer::default();
        layer.play_line(&h, 1, 0, false, 0, ids[0], "One.");
        layer.play_line(&h, 2, 0, false, 0, ids[1], "Two.");
        let shown_of = |layer: &FloatyLayer, speaker: u32| {
            layer
                .floaties
                .values()
                .filter(|f| f.kind == Kind::Message && f.owner == speaker)
                .count()
        };
        assert_eq!(shown_of(&layer, ids[0]), 1);
        assert_eq!(shown_of(&layer, ids[1]), 1);
        layer.end_entries(|e| e == 2);
        assert_eq!(shown_of(&layer, ids[0]), 0);
        assert_eq!(shown_of(&layer, ids[1]), 1);
        assert!(!layer.barks.contains_key(&1));
        assert!(layer.barks.contains_key(&2));
    }

    /// `EndEntry` (0x006FF020) of an entry with no floaty (+0x20 is -1: a voiced line with the subtitles at 1 shows none,
    /// 0x006FF076 `JZ`) removes no floaty; and with no entry ended (the id held by none, 0x006FF059 `JZ`) nothing changes.
    #[test]
    fn end_entry_0x006ff020_with_no_floaty_or_no_entry_removes_nothing() {
        let (h, ids) = host(2);
        let mut layer = FloatyLayer::default();
        layer.play_line(&h, 1, 0, false, 0, ids[0], "Shown.");
        layer.play_line(&h, 2, 0, true, 1, ids[1], "Voiced, not shown.");
        let before: Vec<u32> = layer.floaties.keys().copied().collect();
        // Nothing ended.
        layer.end_entries(|_| true);
        assert_eq!(layer.floaties.keys().copied().collect::<Vec<_>>(), before);
        assert_eq!(layer.barks.len(), 2);
        // The entry with no floaty ended: no floaty goes.
        layer.end_entries(|e| e == 1);
        assert_eq!(layer.floaties.keys().copied().collect::<Vec<_>>(), before);
        assert!(!layer.barks.contains_key(&2));
    }

    /// `OffscreenIndicatorFloaty::Update` (0x00765210) over a frame: only a creature has an arrow, and its place is the
    /// owner's raised by its height alone (0x00696152), not the tenth above it the other floaties have.
    #[test]
    fn update_0x00765210_the_arrow_points_at_the_creatures_height() {
        let (mut h, ids) = host(1);
        h.heights.insert(0, 2.0);
        h.members = vec![ids[0]];
        let scene = FrameScene(&h);
        let (kind, _, (_, z)) = scene.arrow(ids[0]).unwrap();
        assert_eq!(kind, ARROW_PARTY);
        assert_eq!(z, 2);
        assert_eq!(scene.arrow(u32::MAX), None, "no such owner");
        assert_eq!(scene.stats(ids[0]).name, format!("name {}", ids[0]));
    }

    /// The layer's scene coming up runs its `OnShow` (0x00725200) once: each object of the area is given its plot icon then,
    /// and not again while the scene stays up.
    #[test]
    fn on_show_0x00725200_runs_once_as_the_scene_comes_up() {
        let (mut h, ids) = host(1);
        h.w.standing_mut(ids[0]).unwrap().map_marker.plot_giver = true;
        let mut layer = FloatyLayer::default();
        layer.scene_shown(false, &h, true);
        assert!(icons_of(&layer, ids[0]).is_empty());
        layer.scene_shown(true, &h, true);
        let made = icons_of(&layer, ids[0]);
        assert_eq!(made.len(), 1);
        layer.scene_shown(true, &h, true);
        assert_eq!(icons_of(&layer, ids[0]), made, "not made again while it stays up");
    }

    /// 0x005238A1-0x005238A8: once made, the layer is kept and handed back to every caller: a floaty one caller adds is
    /// there for the next, and the id counter carries on rather than starting over.
    #[test]
    fn get_0x00523880_every_caller_shares_the_one_layer() {
        let mut layer = FloatyLayer::default();
        let first = layer.add_message_floaty(4, "Hello", 0, 0xFFFFFF, 2.0, None);
        assert_eq!(first, Some(1));
        let second = layer.add_message_floaty(5, "Again", 0, 0xFFFFFF, 2.0, None);
        assert_eq!(second, Some(2), "the counter carries on");
        let b = layer.pass(0.1, &Plate::new(true));
        assert_eq!(b.message_ids, [1, 2], "both callers' floaties are in the one layer");
    }

    /// 0x0063E400 through 0x005238C6: the layer made at the first call is empty: no floaties, nothing queued, and the
    /// counter not yet advanced, so the first floaty gets id 1.
    #[test]
    fn get_0x00523880_the_first_layer_is_empty() {
        let mut layer = FloatyLayer::default();
        assert_eq!(layer.stats_owners().count(), 0);
        assert!(layer.pass(0.1, &Plate::new(true)).is_empty(), "nothing queued");
        assert_eq!(layer.add_message_floaty(4, "Hello", 0, 0xFFFFFF, 2.0, None), Some(1));
    }

    /// 0x0063C11A-0x0063C12E: with a stage told, the pixel is over the screen's size and times the stage's.
    #[test]
    fn world_to_stage_0x0063c0a0_scales_the_pixel_from_the_screen_to_the_stage() {
        let screen = (1920.0, 1080.0);
        let stage = Some((1024.0, 768.0));
        assert_eq!(
            world_to_stage((960.0, 540.0), true, stage, screen),
            (512.0, 384.0, true)
        );
        assert_eq!(
            world_to_stage((1920.0, 1080.0), true, stage, screen),
            (1024.0, 768.0, true)
        );
        assert_eq!(world_to_stage((0.0, 0.0), true, stage, screen), (0.0, 0.0, true));
    }

    /// 0x0063C0FD: the scaling follows the projection with no test of its flag: a place behind the camera is scaled too,
    /// and the flag goes back as the projection gave it.
    #[test]
    fn world_to_stage_0x0063c0a0_scales_behind_the_camera_and_keeps_the_flag() {
        let screen = (1920.0, 1080.0);
        let stage = Some((1024.0, 768.0));
        assert_eq!(
            world_to_stage((960.0, 540.0), false, stage, screen),
            (512.0, 384.0, false)
        );
        assert_eq!(world_to_stage((960.0, 540.0), true, None, screen), (960.0, 540.0, true));
        assert_eq!(
            world_to_stage((960.0, 540.0), false, None, screen),
            (960.0, 540.0, false)
        );
    }

    /// 0x0063C0FD, 0x0063C103: no stage told, or a width or a height at 0 or below, each on its own, leaves the pixel.
    #[test]
    fn world_to_stage_0x0063c0a0_no_stage_or_a_side_not_above_0_leaves_the_pixel() {
        let screen = (1920.0, 1080.0);
        let px = (960.0, 540.0);
        assert_eq!(world_to_stage(px, true, None, screen), (960.0, 540.0, true));
        for stage in [
            (0.0, 768.0),
            (1024.0, 0.0),
            (-1024.0, 768.0),
            (1024.0, -768.0),
            (0.0, 0.0),
        ] {
            assert_eq!(
                world_to_stage(px, true, Some(stage), screen),
                (960.0, 540.0, true),
                "stage {stage:?}"
            );
        }
    }

    /// FIDIV (0x0063C11C, 0x0063C127) before FIMUL (0x0063C120, 0x0063C12E): a pixel at the screen's edge divides to
    /// exactly 1, so it lands exactly on the stage's edge for every size; a ratio taken first would round off it.
    #[test]
    fn world_to_stage_0x0063c0a0_divides_before_it_multiplies() {
        for screen in 1..=2000 {
            let s = screen as f32;
            for stage in [7.0, 640.0, 1000.0, 1023.0] {
                assert_eq!(
                    world_to_stage((s, s), true, Some((stage, stage)), (s, s)),
                    (stage, stage, true),
                    "screen {screen}, stage {stage}"
                );
            }
        }
    }

    /// A scene with no camera: every place without a stage position, the rest as [`Still`]'s.
    struct Blind(Still);

    impl Scene for Blind {
        fn place(&self, owner: u32) -> Option<Vec3> {
            self.0.place(owner)
        }
        fn world_to_stage(&self, _at: Vec3) -> Option<(f32, f32, bool)> {
            None
        }
        fn distance(&self, at: Vec3) -> f32 {
            self.0.distance(at)
        }
        fn in_sight(&self, _owner: u32, _at: Vec3) -> bool {
            true
        }
        fn mode_shows(&self) -> bool {
            true
        }
        fn stats(&self, owner: u32) -> Stats {
            self.0.stats(owner)
        }
        fn arrow(&self, owner: u32) -> Option<(i32, bool, (i32, i32))> {
            self.0.arrow(owner)
        }
        fn progress(&self, owner: u32) -> Option<SubActionProgress> {
            self.0.progress(owner)
        }
    }

    /// 0x0063C0C4: with no camera nothing is written, so the floaty has no place and is not shown, where the same floaty
    /// with a camera is.
    #[test]
    fn world_to_stage_0x0063c0a0_no_camera_gives_no_place() {
        let mut layer = FloatyLayer::default();
        let id = layer.add_message_floaty(4, "Hello", 0, 0xFFFFFF, 5.0, None).unwrap();
        let blind = Blind(Still { shows: true });
        layer.pass(0.1, &blind);
        assert!(layer.pass(0.1, &blind).show_ids.is_empty());
        assert!(layer.pass(0.1, &blind).show_ids.is_empty());
        assert_eq!(
            layer.pass(0.1, &Still { shows: true }).show_ids,
            [id],
            "with a camera it shows"
        );
    }

    /// Owner 5's plot icon, made and past the frame it was made in, shown: its id.
    fn shown_icon(layer: &mut FloatyLayer) -> u32 {
        layer.show_floaty_icon(5, "PlotGiver");
        let scene = Still { shows: true };
        layer.pass(0.1, &scene);
        let b = layer.pass(0.1, &scene);
        assert_eq!(b.show_ids.len(), 1, "fixture: the icon shows");
        b.show_ids[0]
    }

    /// 0x0063CDEF: the release queues the floaty's destroy (`QueueDestroy` 0x007647D0), once, after RemoveFloaty's hide
    /// (0x0063DD48).
    #[test]
    fn release_floaty_0x0063cde0_queues_the_destroy_once() {
        let mut layer = FloatyLayer::default();
        let id = shown_icon(&mut layer);
        layer.show_floaty_icon(5, "");
        let b = layer.pass(0.1, &Still { shows: true });
        assert_eq!(b.hide_ids, [id]);
        assert_eq!(b.destroy_ids, [id]);
    }

    /// 0x0063CE01: the re-Init is given announce 0, so it queues no create (0x00764A66, 0x00764B05, 0x00764C78); the release
    /// sends nothing for the id but its hide and destroy.
    #[test]
    fn release_floaty_0x0063cde0_queues_nothing_else() {
        let mut layer = FloatyLayer::default();
        let id = shown_icon(&mut layer);
        layer.show_floaty_icon(5, "");
        let b = layer.pass(0.1, &Still { shows: true });
        assert!(!b.create_ids.contains(&id));
        assert!(!b.show_ids.contains(&id));
        assert!(!b.update_ids.contains(&id));
        assert!(!b.icon_ids.contains(&id));
    }

    /// The released floaty is out of the layer: no later frame updates, shows or hides it, a second removal finds nothing
    /// to release (0x0063DD2D), and its id is never given again (the counter 0x00C343C4 only goes up).
    #[test]
    fn release_floaty_0x0063cde0_the_floaty_is_gone_for_good() {
        let mut layer = FloatyLayer::default();
        let id = shown_icon(&mut layer);
        let scene = Still { shows: true };
        layer.show_floaty_icon(5, "");
        layer.pass(0.1, &scene);
        for _ in 0..3 {
            assert!(layer.pass(0.1, &scene).is_empty(), "nothing more for it");
        }
        layer.show_floaty_icon(5, "");
        assert!(layer.pass(0.1, &scene).is_empty(), "a second removal releases nothing");
        layer.show_floaty_icon(5, "PlotGiver");
        let b = layer.pass(0.1, &scene);
        assert_eq!(b.create_ids.len(), 1);
        assert_ne!(b.create_ids[0], id, "the id is not given again");
    }

    /// 0x0063CE01 and `Floaty::Init` 0x00764580: nothing of a released floaty is carried into the next one, even the owner's
    /// next of the same kind: it is not shown until its own update shows it, and its place is sent afresh.
    #[test]
    fn release_floaty_0x0063cde0_the_next_floaty_starts_fresh() {
        let mut layer = FloatyLayer::default();
        let first = shown_icon(&mut layer);
        layer.show_floaty_icon(5, "");
        let scene = Still { shows: true };
        layer.pass(0.1, &scene);
        layer.show_floaty_icon(5, "PlotGiver");
        let b = layer.pass(0.1, &scene);
        let next = b.create_ids[0];
        assert_ne!(next, first);
        assert!(b.show_ids.is_empty(), "not shown in the frame it is made");
        let b = layer.pass(0.1, &scene);
        assert_eq!(b.show_ids, [next], "shown afresh");
        assert_eq!(b.update_ids, [next], "its place sent afresh");
    }

    /// A scene that puts every owner where the test says, on screen at that place's x and y, 0 m away.
    struct Origin {
        at: std::cell::Cell<Vec3>,
    }

    impl Scene for Origin {
        fn place(&self, _owner: u32) -> Option<Vec3> {
            Some(self.at.get())
        }
        fn world_to_stage(&self, at: Vec3) -> Option<(f32, f32, bool)> {
            Some((at.x, at.y, true))
        }
        fn distance(&self, _at: Vec3) -> f32 {
            0.0
        }
        fn in_sight(&self, _owner: u32, _at: Vec3) -> bool {
            true
        }
        fn mode_shows(&self) -> bool {
            true
        }
        fn stats(&self, owner: u32) -> Stats {
            Still { shows: true }.stats(owner)
        }
        fn arrow(&self, owner: u32) -> Option<(i32, bool, (i32, i32))> {
            Still { shows: true }.arrow(owner)
        }
        fn progress(&self, owner: u32) -> Option<SubActionProgress> {
            Still { shows: true }.progress(owner)
        }
    }

    /// 0x00764591, 0x00764596: each floaty is its owner's (+0x10) and filed under its own id (+0x14): the place sent for
    /// each id is its own owner's.
    #[test]
    fn floaty_init_0x00764580_owned_by_its_object_under_its_own_id() {
        let mut layer = FloatyLayer::default();
        layer.show_floaty_icon(5, "PlotGiver");
        layer.show_floaty_icon(7, "PlotGiver");
        let scene = Still { shows: true };
        let b = layer.pass(0.1, &scene);
        assert_eq!(b.icon_ids, b.create_ids, "each icon is named under its own id");
        let (five, seven) = (b.create_ids[0], b.create_ids[1]);
        assert_ne!(five, seven);
        let b = layer.pass(0.1, &scene);
        assert_eq!(b.update_ids, [five, seven]);
        assert_eq!(b.update_values[0], 500.0, "owner 5's place");
        assert_eq!(b.update_values[5], 700.0, "owner 7's place");
    }

    /// 0x00764599: a floaty starts not shown: nothing in the frame it is made, a show at its first update, and one that its
    /// update never shows is never hidden.
    #[test]
    fn floaty_init_0x00764580_starts_not_shown() {
        let mut layer = FloatyLayer::default();
        layer.show_floaty_icon(5, "PlotGiver");
        let scene = Still { shows: true };
        assert!(
            layer.pass(0.1, &scene).show_ids.is_empty(),
            "not shown in the frame it is made"
        );
        assert_eq!(layer.pass(0.1, &scene).show_ids.len(), 1, "shown by its first update");

        let mut layer = FloatyLayer::default();
        layer.show_floaty_icon(5, "PlotGiver");
        let behind = Still { shows: false };
        for _ in 0..3 {
            let b = layer.pass(0.1, &behind);
            assert!(b.show_ids.is_empty());
            assert!(b.hide_ids.is_empty(), "never shown, so never hidden");
        }
    }

    /// 0x00764584-0x0076458E: the lifetime starts at -1.0 (0x00AE2E00), never running out: a floaty whose kind gives it
    /// none (an icon, a stats floaty) is kept however long the frames.
    #[test]
    fn floaty_init_0x00764580_never_runs_out_by_itself() {
        let mut layer = FloatyLayer::default();
        layer.show_floaty_icon(5, "PlotGiver");
        let scene = Still { shows: true };
        layer.pass(0.1, &scene);
        for _ in 0..5 {
            let b = layer.pass(1000.0, &scene);
            assert!(b.destroy_ids.is_empty(), "never expires");
            assert!(b.hide_ids.is_empty());
        }
    }

    /// 0x0076459C, 0x0076459F: a floaty starts neither expired nor dirty: in the frame it is made it is not removed and no
    /// place is sent for it.
    #[test]
    fn floaty_init_0x00764580_starts_not_expired_and_not_dirty() {
        let mut layer = FloatyLayer::default();
        layer.show_floaty_icon(5, "PlotGiver");
        let b = layer.pass(0.1, &Still { shows: true });
        assert_eq!(b.create_ids.len(), 1);
        assert!(b.destroy_ids.is_empty(), "not expired");
        assert!(b.hide_ids.is_empty());
        assert!(b.update_ids.is_empty(), "not dirty: no place sent");
    }

    /// 0x007645A2: a floaty starts with no fixed place: it follows its owner wherever the owner goes.
    #[test]
    fn floaty_init_0x00764580_follows_its_owner() {
        let mut layer = FloatyLayer::default();
        layer.show_floaty_icon(5, "PlotGiver");
        let scene = Origin {
            at: std::cell::Cell::new(Vec3::new(3.0, 4.0, 0.0)),
        };
        layer.pass(0.1, &scene);
        let b = layer.pass(0.1, &scene);
        assert_eq!(b.update_values[..2], [3.0, 4.0]);
        scene.at.set(Vec3::new(8.0, 9.0, 0.0));
        let b = layer.pass(0.1, &scene);
        assert_eq!(b.update_values[..2], [8.0, 9.0], "moved with its owner");
    }

    /// 0x007645A5-0x007645AE: the stack offset (+0x24) and the stage place (+0x40..+0x48) start at 0: a floaty first
    /// placed at the stage's origin 0 m away with offset 0 sends no place, and one whose offset is not 0 does.
    #[test]
    fn floaty_init_0x00764580_starts_with_no_offset_or_place_sent() {
        let scene = Origin {
            at: std::cell::Cell::new(Vec3::ZERO),
        };
        let mut layer = FloatyLayer::default();
        layer.show_floaty_icon(5, "PlotGiver");
        layer.pass(0.1, &scene);
        let b = layer.pass(0.1, &scene);
        assert_eq!(b.show_ids.len(), 1, "shown");
        assert!(
            b.update_ids.is_empty(),
            "the place equals Init's zeros: nothing to send"
        );

        let mut layer = FloatyLayer::default();
        let id = layer.add_message_floaty(5, "Hello", 0, 0xFFFFFF, 5.0, None).unwrap();
        layer.pass(0.1, &scene);
        let b = layer.pass(0.1, &scene);
        assert_eq!(b.update_ids, [id], "its offset 1 is not Init's 0");
        assert_eq!(b.update_offsets, [1]);
    }

    /// 0x0063DD48-0x0063DD60: a held floaty is hidden, released (its destroy) and erased: no later frame updates it.
    #[test]
    fn remove_floaty_0x0063dd00_hides_destroys_and_erases_it() {
        let mut layer = FloatyLayer::default();
        let id = shown_icon(&mut layer);
        layer.show_floaty_icon(5, "");
        let b = layer.pass(0.1, &Still { shows: true });
        assert_eq!(b.hide_ids, [id]);
        assert_eq!(b.destroy_ids, [id]);
        let b = layer.pass(0.1, &Still { shows: false });
        assert!(b.hide_ids.is_empty(), "erased: not updated to a hide");
        assert!(b.is_empty());
    }

    /// `Floaty::Hide` (0x00764800) clears the shown byte (+0x18): a floaty hidden and then back on screen is shown again.
    #[test]
    fn hide_0x00764800_clears_the_shown_mark() {
        let mut layer = FloatyLayer::default();
        layer.show_floaty_icon(5, "PlotGiver");
        let on = Still { shows: true };
        let off = Still { shows: false };
        let id = layer.pass(0.1, &on).create_ids[0];
        layer.pass(0.1, &on);
        assert!(layer.floaties[&id].shown, "fixture: shown");
        layer.pass(0.1, &off);
        assert!(!layer.floaties[&id].shown);
        assert_eq!(layer.pass(0.1, &on).show_ids, [id], "shown again");
    }

    /// `Floaty::Hide` (0x00764800) files the id (+0x14) in the hide batch on the pass the floaty goes off screen.
    #[test]
    fn hide_0x00764800_queues_the_id_in_the_same_pass() {
        let mut layer = FloatyLayer::default();
        layer.show_floaty_icon(5, "PlotGiver");
        layer.show_floaty_icon(6, "PlotGiver");
        let on = Still { shows: true };
        layer.pass(0.1, &on);
        let b = layer.pass(0.1, &on);
        assert_eq!(b.show_ids.len(), 2, "fixture: both shown");
        let b = layer.pass(0.1, &Still { shows: false });
        let mut hidden = b.hide_ids.clone();
        hidden.sort();
        let mut shown = layer.floaties.keys().copied().collect::<Vec<_>>();
        shown.sort();
        assert_eq!(hidden, shown);
    }

    /// `Floaty::Hide` (0x00764800) queues with no test of the shown byte: a floaty removed before it ever showed still
    /// sends its hide.
    #[test]
    fn remove_floaty_0x0063dd00_hides_one_never_shown() {
        let mut layer = FloatyLayer::default();
        layer.show_floaty_icon(5, "PlotGiver");
        let b = layer.pass(0.1, &Still { shows: false });
        let id = b.create_ids[0];
        assert!(b.show_ids.is_empty(), "fixture: never shown");
        layer.show_floaty_icon(5, "");
        let b = layer.pass(0.1, &Still { shows: false });
        assert_eq!(b.hide_ids, [id]);
        assert_eq!(b.destroy_ids, [id]);
    }

    /// 0x0063DD2D: an id the layer does not hold is left alone: no hide, no destroy.
    #[test]
    fn remove_floaty_0x0063dd00_an_id_not_held_does_nothing() {
        let mut layer = FloatyLayer::default();
        layer.show_floaty_icon(5, "");
        assert!(layer.pass(0.1, &Still { shows: true }).is_empty(), "none ever made");
        shown_icon(&mut layer);
        layer.show_floaty_icon(5, "");
        layer.pass(0.1, &Still { shows: true });
        layer.show_floaty_icon(5, "");
        assert!(layer.pass(0.1, &Still { shows: true }).is_empty(), "already removed");
        layer.show_floaty_icon(crate::scripting::value::OBJECT_INVALID, "");
        assert!(layer.pass(0.1, &Still { shows: true }).is_empty(), "an invalid owner's");
    }

    /// 0x0063DD60: one erase by id: the owner's other floaties and another owner's stay and keep updating.
    #[test]
    fn remove_floaty_0x0063dd00_removes_only_that_floaty() {
        let mut layer = FloatyLayer::default();
        layer.show_floaty_icon(5, "PlotGiver");
        let message = layer.add_message_floaty(5, "Hello", 0, 0xFFFFFF, 5.0, None).unwrap();
        layer.show_floaty_icon(6, "PlotGiver");
        let scene = Still { shows: true };
        let made = layer.pass(0.1, &scene).create_ids;
        let (icon5, icon6) = (made[0], made[2]);
        assert_eq!(made, [icon5, message, icon6], "fixture");
        assert_eq!(layer.pass(0.1, &scene).show_ids, [icon5, message, icon6]);
        layer.show_floaty_icon(5, "");
        let b = layer.pass(0.1, &scene);
        assert_eq!(b.hide_ids, [icon5]);
        assert_eq!(b.destroy_ids, [icon5]);
        let b = layer.pass(0.1, &Still { shows: false });
        assert_eq!(b.hide_ids, [message, icon6], "the rest still update");
    }

    /// 0x0063E7C9: a floaty still in the create list is passed over: not shown, not placed, its lifetime not counted down
    /// even by a long frame; the next update places it.
    #[test]
    fn update_0x0063e5b0_skips_a_floaty_made_this_frame() {
        let mut layer = FloatyLayer::default();
        let scene = Still { shows: true };
        let id = layer.add_message_floaty(7, "Hello", 0, WHITE, 1.0, None).unwrap();
        let b = layer.pass(100.0, &scene);
        assert_eq!(b.create_ids, [id]);
        assert!(b.show_ids.is_empty());
        assert!(b.update_ids.is_empty());
        assert!(b.destroy_ids.is_empty(), "not counted down: not expired");
        let b = layer.pass(0.1, &scene);
        assert_eq!(b.show_ids, [id]);
        assert_eq!(b.update_ids, [id]);
    }

    /// 0x0063E724-0x0063E964: the walk is the map's, by ascending id, whatever the owners.
    #[test]
    fn update_0x0063e5b0_updates_in_ascending_ids() {
        let mut layer = FloatyLayer::default();
        let scene = Still { shows: true };
        for owner in [9, 3, 6] {
            layer.show_floaty_icon(owner, "PlotGiver");
        }
        let made = layer.pass(0.1, &scene).create_ids;
        assert_eq!(made, [1, 2, 3]);
        let b = layer.pass(0.1, &scene);
        assert_eq!(b.show_ids, [1, 2, 3]);
        assert_eq!(b.update_ids, [1, 2, 3]);
    }

    /// 0x0063E6B4-0x0063E6D7 and 0x0063E93F-0x0063E95C: each owner's messages stack from N (the oldest) to 1 (the newest),
    /// each owner on its own; a floaty that is no message has offset 0.
    #[test]
    fn update_0x0063e5b0_stacks_each_owners_messages_oldest_highest() {
        let mut layer = FloatyLayer::default();
        let scene = Still { shows: true };
        let a = layer.add_message_floaty(7, "a", 0, WHITE, 5.0, None).unwrap();
        let b = layer.add_message_floaty(7, "b", 0, WHITE, 5.0, None).unwrap();
        layer.show_floaty_icon(7, "PlotGiver");
        let other = layer.add_message_floaty(8, "c", 0, WHITE, 5.0, None).unwrap();
        let c = layer.add_message_floaty(7, "d", 0, WHITE, 5.0, None).unwrap();
        let icon = layer.pass(0.1, &scene).create_ids[2];
        let sent = layer.pass(0.1, &scene);
        assert_eq!(sent.update_ids, [a, b, icon, other, c]);
        assert_eq!(sent.update_offsets, [3, 2, 0, 1, 1]);
    }

    /// 0x0063E88D-0x0063E928: a place is sent with its id, its five values (x, y, the distance, `CalcDistanceScale` and
    /// `CalcNearScale` of the distance) and its offset; with nothing changed, nothing is sent.
    #[test]
    fn update_0x0063e5b0_sends_a_place_only_when_dirty_or_moved_in_the_stack() {
        let mut layer = FloatyLayer::default();
        let scene = Still { shows: true };
        let id = layer.add_message_floaty(7, "Hello", 0, WHITE, 5.0, None).unwrap();
        layer.pass(0.1, &scene);
        let b = layer.pass(0.1, &scene);
        assert_eq!(b.update_ids, [id]);
        assert_eq!(
            b.update_values,
            [700.0, 50.0, 10.0, distance_scale(10.0), near_alpha(10.0)]
        );
        assert_eq!(b.update_offsets, [1]);
        let b = layer.pass(0.1, &scene);
        assert!(b.update_ids.is_empty(), "nothing changed");
        assert!(b.update_values.is_empty());
        assert!(b.update_offsets.is_empty());
    }

    /// 0x0063E84B: an expired floaty is removed as the walk reaches it, so its hide comes in id order before the later
    /// floaties' own hides of the same update.
    #[test]
    fn update_0x0063e5b0_removes_an_expired_floaty_in_the_walk() {
        let mut layer = FloatyLayer::default();
        let hit = layer.add_message_floaty(7, "12", STYLE_HIT, 0xFF, 0.0, None).unwrap();
        let line = layer.add_message_floaty(7, "Hello", 0, WHITE, 5.0, None).unwrap();
        layer.show_floaty_icon(9, "PlotGiver");
        let icon = layer.pass(0.1, &Still { shows: true }).create_ids[2];
        assert_eq!(layer.pass(0.1, &Still { shows: true }).show_ids, [hit, line, icon]);
        let b = layer.pass(1.2, &Still { shows: false });
        assert_eq!(b.hide_ids, [hit, line, icon]);
        assert_eq!(b.destroy_ids, [hit]);
    }

    /// 0x0063E841: an expired message takes its owner's count down as it goes, so the newer messages keep the offset counted
    /// without it in that update; the older ones were counted with it and drop at the next.
    #[test]
    fn update_0x0063e5b0_an_expired_message_leaves_the_stack() {
        let mut layer = FloatyLayer::default();
        let scene = Still { shows: true };
        let old = layer.add_message_floaty(7, "a", 0, WHITE, 5.0, None).unwrap();
        let hit = layer.add_message_floaty(7, "12", STYLE_HIT, 0xFF, 0.0, None).unwrap();
        let new = layer.add_message_floaty(7, "b", 0, WHITE, 5.0, None).unwrap();
        layer.pass(0.1, &scene);
        let b = layer.pass(0.1, &scene);
        assert_eq!(b.update_ids, [old, hit, new]);
        assert_eq!(b.update_offsets, [3, 2, 1]);
        let b = layer.pass(1.2, &scene);
        assert_eq!(b.destroy_ids, [hit]);
        assert!(
            b.update_ids.is_empty(),
            "the oldest still counted 3, the newest still 1"
        );
        let b = layer.pass(0.1, &scene);
        assert_eq!(b.update_ids, [old]);
        assert_eq!(b.update_offsets, [2]);
    }

    /// 0x0063E971-0x0063F6C9: the groups in the engine's order, each only when its first list has something.
    #[test]
    fn update_0x0063e5b0_sends_the_groups_in_order_and_only_with_something() {
        let mut layer = FloatyLayer::default();
        layer.show_floaty_icon(5, "PlotGiver");
        layer.add_message_floaty(7, "Hello", 0, WHITE, 5.0, None);
        let b = layer.pass(0.1, &Still { shows: true });
        let names: Vec<&str> = b.arrays().iter().map(|(n, _)| *n).collect();
        assert_eq!(
            names,
            [
                "FloatyLayer.BatchCreateIDs",
                "FloatyLayer.BatchCreateSymbolIDs",
                "FloatyLayer.BatchUpdateMessageIDs",
                "FloatyLayer.BatchUpdateMessageStrings",
                "FloatyLayer.BatchUpdateMessageStyles",
                "FloatyLayer.BatchUpdateMessageColours",
                "FloatyLayer.BatchUpdateMessageDurations",
                "FloatyLayer.BatchUpdateIconIDs",
                "FloatyLayer.BatchUpdateIconNames",
            ]
        );
        let b = layer.pass(0.1, &Still { shows: true });
        let names: Vec<&str> = b.arrays().iter().map(|(n, _)| *n).collect();
        assert_eq!(
            names,
            [
                "FloatyLayer.BatchShowIDs",
                "FloatyLayer.BatchUpdateIDs",
                "FloatyLayer.BatchUpdatePositionsScalesAlphas",
                "FloatyLayer.BatchUpdateOffsets",
            ]
        );
    }

    /// 0x0063F967: `ProcessBatchUpdates` follows when any array was set; with no array (nothing queued, or only the direct
    /// calls: a status line, an action bar) there is none to set and no call.
    #[test]
    fn update_0x0063e5b0_no_arrays_no_process_call() {
        let mut layer = FloatyLayer::default();
        assert!(layer.pass(0.1, &Still { shows: true }).arrays().is_empty());
        let direct = Batch {
            status: vec![("Saved".into(), WHITE)],
            bars: vec![(1, 0.5, false)],
            ..Batch::default()
        };
        assert!(direct.arrays().is_empty(), "direct calls are no arrays");
        layer.show_floaty_icon(5, "PlotGiver");
        assert!(!layer.pass(0.1, &Still { shows: true }).arrays().is_empty());
    }

    /// 0x0063F97D-0x0063FAA1: the lists are emptied after the update: each entry is sent once.
    #[test]
    fn update_0x0063e5b0_empties_the_lists_after_sending() {
        let mut layer = FloatyLayer::default();
        let scene = Still { shows: true };
        layer.add_message_floaty(7, "Hello", 0, WHITE, 5.0, None);
        layer.show_floaty_icon(5, "PlotGiver");
        assert!(!layer.pass(0.1, &scene).is_empty());
        layer.pass(0.1, &scene);
        assert!(layer.pass(0.1, &scene).is_empty(), "sent once each");
    }

    /// 0x0063E5FA: until the movie is found nothing is updated and nothing emptied: what was queued meanwhile (a create, a
    /// message, a removal) comes whole in the first update, and a batch not yet taken keeps the next ones after it.
    #[test]
    fn update_0x0063e5b0_keeps_the_lists_until_the_movie_takes_them() {
        let mut layer = FloatyLayer::default();
        let line = layer.add_message_floaty(7, "Hello", 0, WHITE, 5.0, None).unwrap();
        layer.show_floaty_icon(5, "PlotGiver");
        layer.show_floaty_icon(5, "");
        let b = layer.pass(0.1, &Still { shows: true });
        assert_eq!(b.create_ids, [line, line + 1]);
        assert_eq!(b.message_ids, [line]);
        assert_eq!(b.hide_ids, [line + 1]);
        assert_eq!(b.destroy_ids, [line + 1]);
        let mut kept = b.clone();
        let next = layer.pass(0.1, &Still { shows: true });
        kept.append(next.clone());
        assert_eq!(kept.create_ids, b.create_ids);
        assert_eq!(kept.show_ids, next.show_ids);
        assert_eq!(kept.update_ids, next.update_ids);
    }
}
