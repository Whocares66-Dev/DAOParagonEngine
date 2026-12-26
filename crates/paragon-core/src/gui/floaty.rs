//! The floaty layer (#356): the game's `floatylayer.gfx` given what the engine gives it, the names and health bars over
//! heads, the damage numbers and floaty text, the barks' lines, the plot icons and the arrows at the screen's edge.
//! Read in the GOG exe, two readings reconciled each: the layer's update (`GUI::GUIFloatyLayer::Update` 0x0063E5B0) and
//! where the floaties come from (the six floaty classes, the script commands, the creatures' and placeables' markers,
//! the barks).
//!
//! - **A floaty** is the layer's object with an owner, an id the movie knows and a kind (+0x28): 1 stats (a name plate
//!   with
//!   its health bar), 2 message, 3 icon, 4 action bar, 5 off-screen arrow, 6 debug text; the movie's symbol is the kind
//!   less one (`Floaty::Init`, 0x00764A40 to 0x00764C60). Ids come from one counter that only goes up (`AddFloaty`
//!   0x0063E530, 0x00C343C4). Making one queues its create (`QueueCreate` 0x007647B0); removing one queues its hide,
//!   then its destroy (`RemoveFloaty` 0x0063DD00, `ReleaseFloaty` 0x0063CDE0). [`FloatyLayer`] holds them.
//! - **Each frame** a floaty's update (slot 4) counts its lifetime down (none at -1), projects its owner's place raised
//!   by its
//!   height and 0.1 m (or the place it was fixed at), and shows it while on screen in the explore, combat or party
//!   picker mode, an icon or an action bar only with its owner's room in view and the ray from the camera to the place
//!   clear; its stage place and distance, when they change, mark it dirty (`Floaty::Update` 0x00764820). The stats
//!   floaty then sends its flags, name, health and rank when one of the numbers changed (0x00764E40); the arrow sends
//!   its type and the place where the line from the camera crosses the view's edge (0x00765210, 0x006960C0).
//! - **The layer's pass** (0x0063E5B0) counts each owner's messages, updates every floaty not made this frame, removes
//!   the
//!   expired, and re-sends a floaty's place, scale and alpha when it is dirty or its stack offset changed: an owner's N
//!   messages stack N (the oldest) down to 1 (the newest). The scale is 1 to 5 m and two thirds from 30 m; the alpha 1.
//!   The lists are then given to the movie as its `FloatyLayer.Batch*` arrays, a group only when its first list has
//!   something, and `FloatyLayer.ProcessBatchUpdates()` once (the host's delivery of [`Batch::arrays`]).
//! - **Who makes them**: the scripts' `DisplayFloatyMessage`, `ShowFloatyIcon`, `SignalDamage` and
//!   `DisplayStatusMessage`
//!   ([`FloatyLayer::requests_taken`]); each creature's and placeable's interaction marker, every explore frame (slot
//!   106, `CCCreature::UpdateInteractionMarker` 0x006A52C0, `CCPlaceable::UpdateInteractionMarker` 0x0074CA80); the
//!   party's arrows (`CCParty::Add` 0x00637560); the plot icons (`CCObject::UpdatePlotMarker` 0x006979A0); the barks
//!   (`CAmbientDialogManager::PlayLine` 0x006FE4A0) ([`FloatyLayer::markers`], [`FloatyLayer::play_line`]).
//!
//! Read in the exe: the hover (+0x42D, `SetHighlighted`) is the cursor object and a creature's body bag with it
//! (`UpdateHighlightedObject` 0x0070D6E0, explore +0xCC, [`crate::input::pick::update_highlighted_object`]), not the
//! glow's mouse-over (+0x42F, `SetHoverObject` 0x0070C040); the object's "in the world" byte (+0x1AC) is its visible
//! byte (`CCObject::SetVisible` 0x0069A950 at 0x0069A985; `UpdatePlotMarker` 0x006979A0 tests it), its going out the
//! removal of its floaties (`~CCObject` 0x0069A1C3); a placeable's +0x638 is its BaseType, 1 for a door, which has no
//! marker (0x0074CABA); a placeable's height (+0x6C8, `GetHeight` 0x00750F80) is written by `InitFields`,
//! `OnModelReady`, `FinishLoad` and the copy (`crate::world::objects::get_height` says how, and where the model's box
//! is not at hand); the area's floaty point (layout +0x550) is the ChunkManager's origin (`World::layout_origin`,
//! `crate::gui::floaty_stats::is_object_near_camera_focus`); `IsInCombat` is `[[+0xC60]] == 1`, the combat word
//! `GetCombatState` (0x0065DDD0) returns, the creature's `combat_state`; the arrow's start is the explore controller's
//! focus plus its pivot offset (0x006960C0: slots 0x30 and 0x34). Not ported: a placeable's room test on a room level
//! (`CCParty::IsObjectInMemberRoom`).

mod batch;
mod capsule;
mod markers;
mod messages;
mod projection;
mod scene;
mod step;

use crate::game::cast::ActionBarSent;
use crate::math::Vec3;
use std::collections::{BTreeMap, HashMap};

pub use batch::{Batch, BatchArray};
pub use capsule::{capsule_flags, capsule_icon};
pub use messages::{STYLE_AMBIENT, STYLE_CRITICAL, STYLE_DESCRIPTION, STYLE_HIT};
pub use projection::{edge_crossing, stage_size, world_to_stage};
pub use scene::{Frame, FrameScene, Scene, Stats, height, in_world, is_within_camera_range, plot_icon_of, raised};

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

/// `OnSignalDamage` (0x00764760): a hostile's arrow's lifetime (0x00C0D620).
const SIGNAL_SECONDS: f32 = 2.0;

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
    /// `Floaty::Init` (0x00764580) leaves the lifetime at -1.0 (never); `MessageFloaty::Init` (0x00764A80) then makes
    /// it 4.0 s until `SetMessage` gives its own, and `IconFloaty::Init` (0x00764AB0) and
    /// `OffscreenIndicatorFloaty::Init` (0x00764C30) add nothing but the create's queueing (`FloatyLayer::add_floaty`).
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

/// The options the floaties read: the damage numbers' (ClientOptions +0xD8, +0xE8), PlotAssist (+0xA8) and the
/// subtitles (+0x78).
#[derive(Clone, Copy, Debug, Default)]
pub struct Choices {
    pub party_numbers: bool,
    pub hostile_numbers: bool,
    pub plot_assist: bool,
    pub subtitles: i32,
}

/// The floaty layer (`GUI::GUIFloatyLayer`, made by `FloatyLayer::Get` 0x00523880): its floaties by id, the id counter,
/// the lists queued for the movie, and what keeps a floaty's id (a creature's stats +0xC64 and arrow +0xC6C, a
/// placeable's stats +0x6C4, a bark's entry +0x20).
#[derive(Default)]
pub struct FloatyLayer {
    floaties: BTreeMap<u32, Floaty>,
    message_counts: HashMap<u32, i32>,
    /// `g_nextFloatyId` (0x00C343C4), pre-incremented.
    next: u32,
    batch: Batch,
    stats: HashMap<u32, u32>,
    arrows: HashMap<u32, u32>,
    /// Each creature's action bar floaty (+0xC68), made once its progress shows and kept till the creature goes.
    bars: HashMap<u32, u32>,
    /// The plot icon each object was last given (`UpdatePlotMarker`), and the area they were given in.
    plot: HashMap<u32, &'static str>,
    plot_area: Option<u32>,
    /// Whether the layer's scene was up at the last update, so its show ([`FloatyLayer::on_show`]) is seen once.
    scene_up: bool,
    /// Each bark's line and its message floaty, by the bark's entry as the host names it.
    barks: HashMap<u64, Option<u32>>,
    /// Active UI presentation mode: [`Pc`](crate::gui::controller::UiMode::Pc) drives PC `FloatyStats` nameplates,
    /// while [`Console`](crate::gui::controller::UiMode::Console) drives console `FloatyCapsule` exclusively and never
    /// emits PC `FloatyStats`.
    ui_mode: crate::gui::controller::UiMode,
    /// Live console `FloatyCapsule` (`gp_floatylayer.gfx`) over the currently targeted NPC/object.
    capsule: capsule::ConsoleCapsule,
}

impl FloatyLayer {
    /// Sets the active UI mode (`Pc` vs `Console`), clearing any active PC `FloatyStats` plates when
    /// entering console mode so PC floaties never coexist with console `FloatyCapsule`.
    pub fn set_ui_mode(&mut self, mode: crate::gui::controller::UiMode) {
        if self.ui_mode == mode {
            return;
        }
        self.ui_mode = mode;
        if mode == crate::gui::controller::UiMode::Console {
            for (_, id) in std::mem::take(&mut self.stats) {
                self.remove_floaty(id);
            }
        }
    }
    /// `AddFloaty` (0x0063E530): the next id, the floaty made (`GUIFloatyLayer::CreateFloaty` 0x0063E4A0: the pool of
    /// its kind, 1 to 6, the kind stored at +0x28; any other kind makes none) and its create queued (`Init(1, owner,
    /// id)`), then filed by its id (0x004DB640). An owner whose id (+0x4) is OBJECT_INVALID gets none and 0, the
    /// counter left as it was (0x0063E547).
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

    /// `RemoveFloaty` (0x0063DD00): hidden whatever it was (0x0063DD48), then destroyed (`ReleaseFloaty`;
    /// `Floaty::QueueDestroy` 0x007647D0 files its id in the destroy batch).
    fn remove_floaty(&mut self, id: u32) {
        if self.floaties.remove(&id).is_some() {
            self.batch.queue_destroy(id);
        }
    }

    /// `RemoveFloatiesOfOwner` (0x0063DD70), as an object goes (`~CCObject` 0x0069A1C3).
    fn remove_owner(&mut self, owner: u32) {
        self.floaties.retain(|&id, f| {
            if f.owner == owner {
                self.batch.queue_destroy(id);
                false
            } else {
                true
            }
        });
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

    /// `SignalDamage` (0x0063FB80): the damager's arrow found or made, and `OnSignalDamage` (0x00764760) gives a
    /// hostile one 2 s, again at each signal: `hostile` is the damager's cached IsHostile byte (+0x4E8, 0x00764767),
    /// and a damager without it keeps its arrow's lifetime as it was.
    pub fn signal_damage(&mut self, damager: u32, hostile: bool) {
        let id = self
            .find(damager, Kind::Offscreen)
            .unwrap_or_else(|| self.add_floaty(damager, Kind::Offscreen));
        if hostile && let Some(f) = self.floaties.get_mut(&id) {
            f.lifetime = SIGNAL_SECONDS;
        }
    }

    /// `ShowFloatyIcon` (0x0063FCF0): the owner's icon removed, and for a name a new one made with it (`SetIcon`
    /// 0x007651F0): a new id each call.
    pub fn show_floaty_icon(&mut self, owner: u32, icon: impl AsRef<str> + Into<String>) {
        if let Some(id) = self.find(owner, Kind::Icon) {
            self.remove_floaty(id);
        }
        if !icon.as_ref().is_empty() {
            let id = self.add_floaty(owner, Kind::Icon);
            // The name is set on the floaty found by `AddFloaty`'s id (the find at 0x0063FE11, the found path at
            // 0x0063FE42): the 0 of an invalid owner finds none, so no floaty is named.
            if !self.floaties.contains_key(&id) {
                return;
            }
            self.batch.icon_ids.push(id);
            self.batch.icon_names.push(icon.into());
        }
    }

    /// Part of `CCCreature::CreateStatsFloaty`: `CreateStatsFloaty` / `DestroyStatsFloaty` (0x0069E4F0, 0x0069E520; a
    /// placeable's in its 0x0074CA80).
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

    /// The action bar floaty `UpdateInteractionMarker` (0x006A52C0) adds once a creature's progress shows
    /// (`wants_action_bar`), +0xC68, kept till the creature goes (`~CCCreature` 0x006BB4B5).
    fn ensure_bar(&mut self, owner: u32) {
        if !self.bars.contains_key(&owner) {
            let id = self.add_floaty(owner, Kind::ActionBar);
            self.bars.insert(owner, id);
        }
    }

    /// Part of `CCCreature::CreateOffscreenIndicatorFloaty`: `CreateOffscreenIndicatorFloaty` /
    /// `DestroyOffscreenIndicatorFloaty` (0x0069E490, 0x0069E4C0), from `CCParty::Add` and `Remove`.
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
}

#[cfg(test)]
mod tests;
