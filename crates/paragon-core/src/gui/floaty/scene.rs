use crate::game::cast::SubActionProgress;
use crate::game::party::selection;
use crate::gui::GameMode;
use crate::gui::floaty_stats::{self, arrow_kind_and_shows, creature_height, plot_icon};
use crate::math::Vec3;
use crate::world::World;
use crate::world::game::Data;
use crate::world::objects;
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
    pub(crate) fn if_changed(self, sent: [i32; 4]) -> Option<Self> {
        (self.numbers() != sent).then_some(self)
    }

    pub(super) fn numbers(&self) -> [i32; 4] {
        [self.flags, self.current, self.total, self.rank]
    }
}

/// What a frame's floaties need of the world and the camera, for the layer's update.
pub trait Scene {
    /// The owner's place raised by its height and 0.1 m, in the game's axes; none where it is gone.
    fn place(&self, owner: u32) -> Option<Vec3>;
    /// Stage coordinates and the in-front flag from [`super::world_to_stage`], or none without a camera.
    fn world_to_stage(&self, at: Vec3) -> Option<(f32, f32, bool)>;
    /// The place's distance from the camera.
    fn distance(&self, at: Vec3) -> f32;
    /// The mode lets a floaty show (0x00764983: explore, combat, party picker).
    fn mode_shows(&self) -> bool;
    /// An icon's or an action bar's sight of its place (`Floaty::Update` 0x00764922-0x0076497F): the owner in no room
    /// or in a room in view (+0x41C, its +0x100 at 1), and the ray from the camera to the place clear.
    fn in_sight(&self, owner: u32, at: Vec3) -> bool;
    /// Return a plate only when its flags, current health, total health or rank differ from `sent`.
    fn stats_if_changed(&self, owner: u32, sent: [i32; 4]) -> Option<Stats>;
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
    fn data(&self) -> &dyn Data;
    /// The camera is in its tactical view.
    fn tactical(&self) -> bool;
    /// The owner's localized name, possibly empty.
    fn name(&self, owner: &Object) -> String;
    /// Project onto the floaty stage. Indicators use the view edge where the line from the pivot crosses it.
    fn project(&self, at: Vec3, indicator: bool) -> Option<(f32, f32, bool)>;
    /// The place's distance from the camera.
    fn distance(&self, at: Vec3) -> f32;
    /// [`crate::camera::is_object_on_screen`] of a place by the host's camera, no offset or margins.
    fn on_screen(&self, at: Vec3) -> bool;
    /// The camera's place.
    fn eye(&self) -> Vec3;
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
        return objects::get_height(f.world(), f.data(), o.id, true);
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

/// The owner's place raised by its height and 0.1 m (`Floaty::Update` 0x00764820); none where it is gone or in another
/// area. Does not gate on the visible byte (+0x1AC), matching `Floaty::Update`.
pub fn raised(f: &impl Frame, owner: u32) -> Option<Vec3> {
    let (o, at) = (f.world().get(owner)?, f.world().place(owner)?);
    (Some(at.area) == f.area()).then(|| at.position + Vec3::Z * (height(f, o) + ABOVE))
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
        self.0.project(at, false)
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

    fn stats_if_changed(&self, owner: u32, sent: [i32; 4]) -> Option<Stats> {
        floaty_stats::update_stats(self.0, owner, sent)
    }

    fn progress(&self, owner: u32) -> Option<SubActionProgress> {
        self.0.world().progress(owner).copied()
    }

    fn arrow(&self, owner: u32) -> Option<(i32, bool, (i32, i32))> {
        let f = self.0;
        let w = f.world();
        let o = w.get(owner).filter(|o| o.kind == ObjectType::Creature)?;
        let place = w.place(owner)?;
        let (kind, shows) = arrow_kind_and_shows(
            f.members().contains(&owner),
            w.game_mode_controller().mode(),
            f.tactical(),
            Some(place.area) == f.area(),
        );
        // The owner's place raised by its height (0x00696152; the fit to the running game's arrow says the same).
        let at = place.position + Vec3::Z * height(f, o);
        let pixel = f.project(at, true).map_or((0, 0), |(x, y, _)| (x as i32, y as i32));
        Some((kind, shows, pixel))
    }
}
