use crate::game::cast::SubActionProgress;
use crate::game::party::selection;
use crate::gui::GameMode;
use crate::gui::floaty_stats::{self, arrow_kind_and_shows, creature_height, plot_icon};
use crate::math::Vec3;
use crate::world::World;
use crate::world::game::Data;
use crate::world::objects;
use crate::world::state::object::place::Place;
use crate::world::state::object::{Object, ObjectType};

/// `Floaty::Update`: above the owner's height (0x00AE7D70).
pub(super) const ABOVE: f32 = 0.1;
/// `Floaty::Update`: the mask of the ray from the camera to an icon's or an action bar's place (pushed at 0x0076496D).
pub(super) const SIGHT_MASK: u32 = 0x3024;

/// What the stats floaty shows (`StatsFloaty::Update` 0x00764E40): the flags (`Floaty.FLOATY_STATS_*`), the name, the
/// health's current and total, the rank. Sent when the flags, either health or the rank changed; never for the name
/// alone.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub flags: i32,
    pub name: String,
    pub current: i32,
    pub total: i32,
    pub rank: i32,
}

impl Stats {
    pub(super) fn numbers(&self) -> [i32; 4] {
        [self.flags, self.current, self.total, self.rank]
    }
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
    /// An icon's or an action bar's sight of its place (`Floaty::Update` 0x00764922-0x0076497F): the owner in no room
    /// or in a room in view (+0x41C, its +0x100 at 1), and the ray from the camera to the place clear.
    fn in_sight(&self, owner: u32, at: Vec3) -> bool;
    /// The owner's stats for its stats floaty.
    fn stats(&self, owner: u32) -> Stats;
    /// Return stats when their flags, current health, total health, or rank differ from `sent`, in that order.
    /// A scene can defer reading the name until then.
    fn stats_if_changed(&self, owner: u32, sent: [i32; 4]) -> Option<Stats> {
        let stats = self.stats(owner);
        (stats.numbers() != sent).then_some(stats)
    }
    /// The owner's arrow (0x00765210): none for an owner not a creature; else its type (0 a party member, 1 another),
    /// whether it shows and its screen place.
    fn arrow(&self, owner: u32) -> Option<(i32, bool, (i32, i32))>;
    /// The owner's sub-action progress (creature +0xB64); none for an owner that is gone (`ActionBarFloaty::Update`
    /// 0x00764B42).
    fn progress(&self, owner: u32) -> Option<SubActionProgress>;
}

/// What the frame's floaties ask of the host: the world as it is this frame, the party, the camera's projection and
/// tests, and what the install says of an object. Places are in the game's axes.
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
    /// `GetOffscreenIndicatorPosition` (0x006960C0) of a place: its pixel, or the pixel of where the line to it from
    /// the camera's pivot crosses a side of the view ([`super::edge_crossing`]).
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
    /// A room's state (its +0x100: [`crate::world::rooms::RoomSeen::NeverSeen`], `InView` or `SeenBefore`); none where
    /// the area hides no rooms.
    fn room_state(&self, room: i32) -> Option<crate::world::rooms::RoomSeen>;
    /// `World::IsRayClear` (0x00648DA0) with no radius: the ray between two places meets nothing under `mask`; false
    /// where there is no world to cast in (`g_clientExoApp` +0x10C null, 0x00764961).
    fn ray_clear(&self, from: Vec3, to: Vec3, mask: u32) -> bool;
    /// An appearance's apr_base `Height` cell, `Height_F` for a woman's; none where the row has none.
    fn apr_base_height(&self, appearance: i32, female: bool) -> Option<f32>;
}

/// `CCPlaceable::IsWithinCameraRange` (0x0074CA20)'s last test, after its two distances: outside a room-level area
/// (`IsCurrentAreaRoomLevel`, 0x0074CA48) true; in one, false with no party (`GetParty`), else
/// `CCParty::IsObjectInMemberRoom` (0x00637460, [`selection::is_object_in_member_room`]).
pub fn is_within_camera_range(f: &impl Frame, placeable: u32) -> bool {
    if !f.room_level() {
        return true;
    }
    if f.members().is_empty() {
        return false;
    }
    selection::is_object_in_member_room(f.world(), f.members(), |o| f.room_of(o), placeable)
}

/// Slot 0x1B0 with 0 (`CCCreature` 0x006A1A30): the appearance object's +0x64 (+0x7B0), as its sizing stored it
/// ([`crate::world::creature::appearance::height`]): its apr_base row's Height, Height_F where it was a woman's at that
/// call (`CAppearance::SizeFromAprBase` 0x00748A40); a creature never sized reads its row's at its gender now. Measured
/// in the running game from the message clips' places and the arrow's: an elf woman 1.55, a human man 1.75, an ogre
/// 3.03 (`SetHeight` 0x007484E0 is the only writer of +0x64 but the copy 0x0074A610, and `SizeFromAprBase` its only
/// other source). Without a row, 1.8. A placeable's is its +0x6C8 (`CCPlaceable::GetHeight` 0x00750F80), the top height
/// its model loaded with (`crate::world::objects::get_height`: placeable_types' Height; a type with none reads 0, the
/// model's bounding box not being at hand here).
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

/// The object's visible byte (+0x1AC, which `CCObject::SetVisible` 0x0069A950 writes at 0x0069A985 and
/// `UpdatePlotMarker` 0x006979A0 tests first), in the controlled creature's area (the area whose objects the explore
/// update walks): the object of id `id`, none for one that is gone.
pub fn in_world(f: &impl Frame, id: u32) -> bool {
    let w = f.world();
    w.model_state(id).is_some_and(|o| o.scene.shown()) && w.place(id).is_some_and(|at| Some(at.area) == f.area())
}

/// The owner's place raised by its height and 0.1 m (`Floaty::Update` 0x00764820); none where it is gone or out of the
/// world.
pub fn raised(f: &impl Frame, owner: u32) -> Option<Vec3> {
    let (o, at) = (f.world().get(owner)?, f.world().place(owner)?);
    in_world(f, owner).then(|| at.position + Vec3::Z * (height(f, o) + ABOVE))
}

/// [`plot_icon`] of an object as this frame has it: a destination by its tag in the journal's plot destinations, a
/// giver by its `plot_giver`.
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

    /// 0x00764922-0x0076497F: a room not in view (+0x100 other than 1, 0x0076492F) gives no sight; with no room, or in
    /// one in view, the ray from the camera's place (slot 0x38, 0x00764952) to the floaty's place decides (0x00764978).
    /// A room with no state kept is in view: a terrain or layout chunk's +0x100 is 1 from its making (`CExteriorChunk`
    /// 0x005CF84D) and nothing hides it.
    fn in_sight(&self, owner: u32, at: Vec3) -> bool {
        let f = self.0;
        let room_in_view = f
            .room_of(owner)
            .and_then(|r| f.room_state(r))
            .is_none_or(crate::world::rooms::is_room_in_view);
        room_in_view && f.ray_clear(f.eye(), at, SIGHT_MASK)
    }

    fn stats(&self, owner: u32) -> Stats {
        let mut stats = self.stats_numbers(owner);
        stats.name = self.0.name(owner);
        stats
    }

    fn stats_if_changed(&self, owner: u32, sent: [i32; 4]) -> Option<Stats> {
        let mut stats = self.stats_numbers(owner);
        if stats.numbers() == sent {
            return None;
        }
        stats.name = self.0.name(owner);
        Some(stats)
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

impl<F: Frame> FrameScene<'_, F> {
    fn stats_numbers(&self, owner: u32) -> Stats {
        let w = self.0.world();
        let creature = w.get(owner).is_some_and(|o| o.kind == ObjectType::Creature);
        let class_has_mana = creature && floaty_stats::class_has_mana(w, self.0.data(), owner);
        let n = floaty_stats::stats_floaty_numbers(w, owner, self.0.members().contains(&owner), class_has_mana);
        Stats {
            flags: n.flags,
            current: n.current,
            total: n.total,
            rank: n.rank,
            name: String::new(),
        }
    }
}

/// `OffscreenIndicatorFloaty::Update` (0x00765210): a creature owner's arrow type and whether it shows, by
/// [`arrow_kind_and_shows`]. No visible byte (+0x1AC) is read from 0x00765255 to 0x007652E6, nor in
/// `GetOffscreenIndicatorPosition` (0x006960C0): a hidden creature's arrow shows by the same rules. Only an owner in
/// the controlled creature's area, the one whose objects the exe has, shows.
pub(super) fn creature_arrow(o: &Place, area: Option<u32>, party: bool, mode: GameMode, tactical: bool) -> (i32, bool) {
    let (kind, shows) = arrow_kind_and_shows(party, mode, tactical);
    (kind, shows && Some(o.area) == area)
}
