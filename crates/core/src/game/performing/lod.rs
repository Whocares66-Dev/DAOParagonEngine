//! Scene distance bands, rebuild timing, and visibility fades.

use crate::math::Vec3;
use crate::world::World;

/// A man's size, which the band distance takes a creature's over (the float at 0x00C33B10, `FDIV` at 0x006171BA): made
/// at start-up (0x00AD06E0) as the root of the double at 0x00B03C18 (the float 3.5525 widened) rounded to a float,
/// 1.8848077 (0x3FF14161), not the 1.8848 its square was written from.
pub(super) const MAN_SIZE: f32 = 1.884_807_7;

/// The band distance's factor for a creature's size over a man's (0x006170F0, [`MAN_SIZE`]; DAOLib dev/PARTY.md): x1.5
/// under 0.7, x0.5 over 2, none for no size.
fn size_factor(size: f32) -> f32 {
    if size <= 1e-6 {
        return 1.0;
    }
    let ratio = size / MAN_SIZE;
    if ratio < 0.7 {
        1.5
    } else if ratio > 2.0 {
        0.5
    } else {
        1.0
    }
}

/// The LodManager's countdown (`LodManager::Update` 0x00619060: the float it takes dt off at each call, due when it
/// falls below 0, then reloaded from `_s_reclassifyIntervalSeconds` 0x00B03C10, a third of a second,
/// [`crate::rendering::lod_band::BAND_PERIOD`]). Not due, the exe only classifies distances in its time slice. The
/// timer is asked for at once by writing -1 ([`BandCountdown::ask`]: `CCObject::SetActive(1)` 0x00698DD5,
/// `CCParty::Add` 0x00637786, `AddNonPartyFollower` 0x00634378, `GameMode::Enter` 0x00694B99; each a float store
/// of -1.0, the double at 0x00AE2E00). It starts at 0.0 (the constructor 0x00618CC0, `FSTP [+0x24]` at 0x00618D18), due
/// on the first call that takes time.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct BandCountdown(f32);

impl BandCountdown {
    /// One `LodManager::Update` call with `dt` seconds: whether the pass is due now (the timer then reloads).
    pub fn update(&mut self, dt: f32) -> bool {
        self.0 -= dt;
        if self.0 < 0.0 {
            self.0 = crate::rendering::lod_band::BAND_PERIOD;
            return true;
        }
        false
    }

    /// The pass runs at the next update: the timer is written -1.
    pub fn ask(&mut self) {
        self.0 = -1.0;
    }
}

/// The viewer's jump: `_s_viewerJumpDistanceSquared` (0x00AFFDF0), the double compared at 0x005CA329 ([`ChunkOrigin`]).
const JUMP_DISTANCE_SQUARED: f64 = 900.0;

/// The point the band pass measures from: the area's ChunkManager's +0x550 (`LodManager::UpdateOrigin` 0x006170B0 reads
/// it when a pass is due). In explore and combat it is the explore controller's focus (ctl+0xC0), which
/// `ChunkManager::Update` 0x005CA1B0 copies from the active viewer inside the module's update; `GameMode::Update`
/// 0x00694640 runs the camera (slot 0x58, which sets this frame's focus), then `LodManager::Update`, then the module's
/// update. So a pass reads the focus the previous frame's copy left: call [`ChunkOrigin::point`] for the pass, then
/// [`ChunkOrigin::copy_focus`] with this frame's focus. A conversation's camera and a cutscene's LOD position are
/// written to the same place by their own writers (0x0068D4B0, 0x007D3A10) and the host keeps them apart.
///
/// The game has one viewer: the explore controller's (+0xB0, its record built only by
/// `CameraControllerExplore::CameraControllerExplore` 0x0076F890, which `GameModeController::Initialize` 0x00641870
/// makes once). `SyncZoomToScene` 0x0076FD70 and `SnapToTarget` 0x0076FCE0 register it with the current area's manager
/// (`ChunkManager::SetViewer` 0x005C97F0), the former marking it active (ctl+0xD0, the viewer's +0x20, 0x0076FDB8), and
/// `ChunkManager::Update` 0x005CA1B0 copies the first active viewer's point (its +0x10, ctl+0xC0, the focus):
/// [`ChunkOrigin::copy_focus`] is that copy, so the registration has no state of its own here. SetViewer's own jump
/// test (0x005C9877, the same 30 m as Update's) never fires: the list is emptied (0x005C98DB) before the viewer is
/// pushed (0x005C98E6), so it only ever holds that one viewer, and the test measures it against itself, or is skipped
/// on a new area's empty list.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ChunkOrigin(Option<Vec3>);

impl ChunkOrigin {
    /// The module update's copy of the controller's focus. Returns whether the viewer jumped: in explore (`explore`,
    /// game mode 0, 0x005D5E70), the new point more than 30 m (900 squared, the double at 0x00AFFDF0, 3-D
    /// `DistanceSquared` 0x0045B080) from the old one, which sets the ChunkManager's jump state
    /// (0x005CA339..0x005CA351). The state pauses the game (`SetPaused(1)`), forces one `LodManager::Update` of 1000 s
    /// with a 1 ms classify budget (`_DAT_00C33C80` = 1) and ends, budget back to 0 and the pause let go, once no room
    /// is pending to load and the LodManager's pending byte (+0x15c) is 0 (0x005CA4C1..0x005CA51B). Paragon loads an
    /// area's rooms whole and the pending byte is never set here ([`LodManager::update`]), so the state ends in the
    /// same call that began it: the pause lasts no frame and the one thing left is the forced pass
    /// ([`LodManager::update`] with [`ChunkOrigin::JUMP_BUDGET_MS`]). A first copy has no old point to jump from.
    pub fn copy_focus(&mut self, focus: Vec3, explore: bool) -> bool {
        let old = self.0.replace(focus);
        explore
            && old.is_some_and(|o| {
                let d = o.distance_squared(focus);
                f64::from(d) > JUMP_DISTANCE_SQUARED
            })
    }

    /// The classify budget the jump's forced pass runs under (`_DAT_00C33C80` := 1, 0x005CA347), in milliseconds; 0
    /// outside it.
    pub const JUMP_BUDGET_MS: u32 = 1;

    /// What the next pass measures from; `None` before any copy.
    pub fn point(&self) -> Option<Vec3> {
        self.0
    }
}

/// The band distance of an object not measured (`LodManager::BandDistance` 0x006170F0's start, the float 1000.0 at
/// 0x00ADDCB0): one in no area or another area than the controlled creature's, or with no model. It is returned as it
/// is, no factor on it (the jumps to 0x00617257).
pub(super) const UNMEASURED_BAND_DISTANCE: f32 = 1000.0;

/// The factor on a dead creature's band distance where it is not an active party member (the double 1.2 at 0x00AFEBC0,
/// 0x00617229): a double, so the float distance is multiplied by 1.2 as a double has it and the product stored as a
/// float (`FMUL double ptr`, `FSTP float ptr` 0x0061722F), which is not always the float product by the float 1.2.
pub(super) const DEAD_BAND_FACTOR: f64 = 1.2;

/// `LodManager::BandDistance` 0x006170F0, an object's distance for the band pass from the pass's point `eye`
/// ([`update_origin`]), `model` where its model is drawn (the model holder's slot 0x60 on +0x70 and
/// `AnimBase::GetPosition` 0x00A5D9B0; `None` for no model):
/// - [`UNMEASURED_BAND_DISTANCE`] for an object in no area (+0x254 -1, 0x0061711A), in another area than the controlled
///   creature's (`CCPlayer::GetControlledCreatureAreaId` 0x0069D320, 0x0061713A) or with no model (0x0061714D).
/// - Else the 3-D distance to the model (`Vector4f::Distance` 0x004519D0). A creature's (slot 0x10) is then scaled by
///   its size ([`size_factor`] of `size`, its appearance's, 0 for none known: [creature +0x7B0] +0x68), and by
///   [`DEAD_BAND_FACTOR`] where it is dead (slot 0x1D0) and not an active party member
///   (`CCCreature::IsActivePartyMember` 0x006A2CE0, 0x0061721C: a follower left in the pool but not in the party gets
///   it). A door's (`door`: a placeable, slot 0x24, whose BaseType +0x638 is 1) is halved (0x00617240).
///
/// Not ported, as play does not reach them: the manager's own factor on the distance (+0x20, skipped where +0x29 is
/// set, 0x00617176) is the 1.0 the constructor stores (`FLD1`, 0x00618D0D) and nothing writes it after; the force
/// argument that skips the area tests (0x006170F9) is 0 from both ported callers (`RebuildBands` 0x00618E76,
/// `UpdateObjectBand` 0x00618AB3; `BandOfObject` 0x006173C0, the third, is not ported); and the world always has its
/// player (0x0061712D).
pub fn band_distance(world: &World, id: u32, eye: Vec3, model: Option<Vec3>, size: f32, door: bool) -> f32 {
    let (Some(o), Some(place)) = (world.get(id), world.place(id)) else {
        return UNMEASURED_BAND_DISTANCE;
    };
    if place.area == crate::scripting::value::OBJECT_INVALID
        || place.area != crate::game::party::player::controlled_area(world)
    {
        return UNMEASURED_BAND_DISTANCE;
    }
    let Some(model) = model else {
        return UNMEASURED_BAND_DISTANCE;
    };
    let mut d = eye.distance(model);
    if o.kind == crate::world::state::object::ObjectType::Creature {
        d *= size_factor(size);
        if world.creature_dead(id) && !crate::game::party::membership::is_active_party_member(world, id) {
            d = (f64::from(d) * DEAD_BAND_FACTOR) as f32;
        }
    }
    if door {
        d *= 0.5;
    }
    d
}

/// What an object adds to a band's tally (`CCObject` +0x244): 1.0, the `FLD1` the constructor stores
/// (`CCObject::CCObject` 0x00699670, at 0x00699A8F); only the copy constructor writes it after (0x00751959, the
/// source's value).
pub(super) const OBJECT_BAND_COST: f32 = 1.0;

/// Each of bands 0 to 2's cap on its tally (`LodBand` +8, `SetBandEdge` 0x00616FF0's third argument), the same in every
/// mode (`GameMode::SetLodBandEdges` 0x006942E0, `GameModeCutscene::SetLodBandEdges` 0x00691E70): the float 10.0 at
/// 0x00AE72F8 for bands 0 and 2, 0 for band 1 (`FLDZ` at 0x006942FC and 0x00691E92). Band 3 has none (0x00618528).
pub(super) const BAND_CAP: [f32; 3] = [10.0, 0.0, 10.0];

/// The outermost band, which has no cap: the band `UpdateObjectBand` (0x00618A90) puts an object beyond band 2's outer
/// edge in (`PutInBand(.., 3, ..)`), and the one `PutInBand` (0x006184E0) takes any object in (`CMP EBX, 0x3` at
/// 0x00618528).
const FAR_BAND: i32 = 3;

/// What a band pass needs of the frame.
#[derive(Clone, Copy, Debug)]
pub struct PassContext {
    /// Game mode 0 (`GetGameMode` == 0, `UpdateObjectBand` 0x00618A90).
    pub explore: bool,
    /// The cutscene's band edges (0x00616FF0).
    pub cutscene: bool,
    /// The frame's real seconds and game seconds, for the fades `PutInBand` starts.
    pub dt: f32,
    pub game_dt: f32,
}

/// One object of the band pass as `RebuildBands` 0x00618DC0 meets it: its `BandDistance` ([`band_distance`]) and its
/// LOD class (`CCObject` +0x240: 0 a party member, 2 as constructed, 1 once removed from the party or given an
/// appearance: `CCObject::CCObject` 0x00699AB2, `CCParty::Add` 0x00637760, `CCParty::Remove` 0x0063791A,
/// `CCCreature::SetAppearance` 0x006C1551).
#[derive(Clone, Copy, Debug)]
pub struct Candidate {
    pub id: u32,
    pub distance: f32,
    pub class: usize,
}

/// The LodManager (`g_lodManager` 0x00C33B20) as the band pass uses it: the countdown, and the three queues (`+0x2C`,
/// 16 bytes apart, one per LOD class) of (object, distance) that `UpdateObjectBand` fills and `ClassifyDistancesTimed`
/// empties. The enable byte at +0x28 gates the rebuild; the constructor sets it (0x00618D1F) and nothing else in the
/// exe writes it (no reference to 0x00C33B48, none in the class's code), so it is always on and is not modelled. Each
/// band's tally of the objects put in it this pass (`LodBand` +0xC) holds it to its cap ([`LodManager::put_in_band`]).
/// The bands' maps of acquired objects (`LodBand` +0x1C, their cost +0x10, `LodBand::Add` 0x00618950), which
/// `RebuildBands`' first loop measures again and `LodBand::EvictOverBudget` 0x00618370 trims, are the model loader's
/// and are not modelled.
#[derive(Debug, Clone, Default)]
pub struct LodManager {
    countdown: BandCountdown,
    queues: [Vec<(u32, f32)>; 3],
    /// Bands 0 to 3's tallies (`LodBand` +0xC, the bands 0x3C apart from `g_lodManager` +0x5C), zeroed at each rebuild.
    tallies: [f32; 4],
}

/// `LodManager::UpdateOrigin` 0x006170B0: the point a due pass measures from, the controlled creature's area's layout
/// point (`[area +0x658] + 0x550`, [`LayoutOrigin`]). None, and no rebuild, where there is no controlled creature's
/// area (`GetControlledCreatureArea` 0x005D6B30 null, the JZ at 0x006170C3) or it has no layout (+0x658 null, the JZ at
/// 0x006170CD).
pub fn update_origin(world: &World) -> Option<Vec3> {
    crate::game::party::selection::get_controlled_creature_area(world)?;
    world.layout_origin()
}

/// The point in the controlled creature's area layout (`[area +0x658] + 0x550`) that the band pass measures from
/// ([`update_origin`], `LodManager::UpdateOrigin` 0x006170B0) and `IsObjectNearCameraFocus` (0x007C4AE0) measures a
/// floaty's range from: the explore camera's focus, a conversation camera's or a cutscene's LOD position, whichever
/// wrote it last. None: no layout (the exe's null at 0x007C4B2D). The host's band pass writes it. One resource of the
/// Bevy world under [`World`], the level of detail's concern of what `WorldState` held (#532), reached through
/// [`World::layout_origin`] and [`World::layout_origin_mut`]; a world moved in or a module unloaded brings its own.
#[derive(Debug, Clone, Copy, Default, PartialEq, bevy_ecs::resource::Resource)]
pub struct LayoutOrigin(pub Option<Vec3>);

/// The LodManager's pass asked to run at its next update, not at the end of its third of a second: the exe writes its
/// timer (`_g_lodManager_bandPassTimer`, 0x00C33B44) -1 in `CCObject::SetActive(1)` (0x00698DD5), `CCParty::Add`
/// (0x00637786), `AddNonPartyFollower` (0x00634378) and `GameMode::Enter` (0x00694B99). Told to the host
/// ([`World::tell`]), whose band pass reads it each frame at `LodManager::Update`'s point and asks its countdown
/// ([`LodManager::ask`]): the -1 waits there for the next update, as the exe's timer does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, bevy_ecs::message::Message)]
pub struct BandPassAsked;

impl World {
    /// The layout's point the band pass measures from ([`LayoutOrigin`]).
    pub fn layout_origin(&self) -> Option<Vec3> {
        self.ecs().resource::<LayoutOrigin>().0
    }

    /// [`World::layout_origin`], to write it.
    pub fn layout_origin_mut(&mut self) -> &mut Option<Vec3> {
        &mut self.ecs_mut().resource_mut::<LayoutOrigin>().into_inner().0
    }

    /// Whether the band pass has been asked ([`BandPassAsked`]) since the world was made or the last
    /// [`World::forget_band_pass`]: what a test's world, which no host updates, has told.
    #[cfg(test)]
    pub(crate) fn band_pass_asked(&self) -> bool {
        self.told_iter::<BandPassAsked>().next().is_some()
    }

    /// The band pass's asks told so far let go, as a host's pass takes them.
    #[cfg(test)]
    pub(crate) fn forget_band_pass(&mut self) {
        self.forget_told::<BandPassAsked>();
    }

    /// This world with the band pass's asks of its making let go ([`World::forget_band_pass`]).
    #[cfg(test)]
    pub(crate) fn without_band_pass(mut self) -> Self {
        self.forget_band_pass();
        self
    }
}

impl LodManager {
    /// The timer written -1: the next update's pass is due ([`BandCountdown::ask`]).
    pub fn ask(&mut self) {
        self.countdown.ask();
    }

    /// `LodManager::Update` 0x00619060 with `dt` seconds. When the countdown is due it reloads, and if `candidates`
    /// (the host's `UpdateOrigin` 0x006170B0 and `BandDistance` over the list of scene-controlled objects; `None` when
    /// the controlled creature has no area layout) gives them, rebuilds the queues from them; then
    /// `ClassifyDistancesTimed` runs either way. `budget_ms` is its time cap (+0x160, 0 for none) read against `clock`,
    /// real milliseconds (`GetTickCount`). Returns whether the pass was due. What the exe's not-due path adds (a 10 ms
    /// slice over each object's slot 0x14c, the model's LOD loading, and the pending byte +0x15c it sets while a
    /// model's LOD slot is loading) is the model loader's pump and has no counterpart here: Paragon's figures have
    /// every level built, so the byte stays 0.
    pub fn update(
        &mut self,
        game: &mut crate::game::Game<'_>,
        dt: f32,
        cx: PassContext,
        candidates: impl FnOnce(&World) -> Option<Vec<Candidate>>,
        budget_ms: u32,
        clock: &mut dyn FnMut() -> u64,
    ) -> bool {
        let due = self.countdown.update(dt);
        if due && let Some(list) = candidates(game.world) {
            self.rebuild_bands(game, &list, cx);
        }
        self.classify_distances_timed(game, cx, budget_ms, clock);
        due
    }

    /// `RebuildBands` 0x00618DC0 after its per-band tally: the queues cleared, each object through `UpdateObjectBand`
    /// 0x00618A90, and each queue sorted by distance ascending (`LodLess`: `a.second < b.second`; ties keep the list's
    /// order here, which the exe's introsort leaves unspecified).
    fn rebuild_bands(&mut self, game: &mut crate::game::Game<'_>, list: &[Candidate], cx: PassContext) {
        // Each of the four bands' tally (and count) zeroed first (0x00616F80 on each band, CALL at 0x00618DD9).
        self.tallies = [0.0; 4];
        for q in &mut self.queues {
            q.clear();
        }
        let (_, mid) = crate::rendering::lod_band::band_edges(cx.cutscene);
        for c in list {
            if game.world.get(c.id).is_none() {
                continue;
            }
            if c.distance > mid + crate::rendering::lod_band::BAND_HYSTERESIS {
                self.put_in_band(game, c.id, c.distance, FAR_BAND, cx);
            } else if c.class == 0 && cx.explore {
                self.put_in_band(game, c.id, c.distance, 0, cx);
            } else {
                self.queues[c.class.min(2)].push((c.id, c.distance));
            }
        }
        for q in &mut self.queues {
            q.sort_by(|a, b| a.1.total_cmp(&b.1));
        }
    }

    /// `ClassifyDistancesTimed` 0x00618F80: each queue in turn, each entry through `BandOfDistance` 0x00618B60 (the
    /// band by its distance and the model's band, then `PutInBand`), the processed ones removed; with a budget the tick
    /// count is read after each entry and the work stops, there and in the queues after it, once more than `budget_ms`
    /// have passed since the call began. What is left waits for the next update.
    fn classify_distances_timed(
        &mut self,
        game: &mut crate::game::Game<'_>,
        cx: PassContext,
        budget_ms: u32,
        clock: &mut dyn FnMut() -> u64,
    ) {
        let start = clock();
        let mut stopped = false;
        for q in 0..3 {
            if stopped {
                return;
            }
            let mut done = 0;
            for i in 0..self.queues[q].len() {
                if stopped {
                    break;
                }
                let (id, distance) = self.queues[q][i];
                if game.world.get(id).is_some() {
                    let band = crate::rendering::lod_band::band_of(
                        distance,
                        crate::rendering::lod_band::band(game.world, id),
                        cx.cutscene,
                    );
                    self.put_in_band(game, id, distance, band, cx);
                }
                done += 1;
                if budget_ms != 0 {
                    stopped = clock().saturating_sub(start) > u64::from(budget_ms);
                }
            }
            self.queues[q].drain(..done);
        }
    }

    /// `LodManager::PutInBand` 0x006184E0 for one object, given its `BandDistance` and the band chosen. The object's
    /// cost ([`OBJECT_BAND_COST`]) is added to the band's tally; band 3 takes it whatever its tally, and a band of 0 to
    /// 2 takes it while the tally is at most its cap ([`BAND_CAP`], 0x0061856D), else the tally is put back and the
    /// next band is tried (0x00618572-0x00618587). So a pass puts at most 10 objects in band 0, none in band 1 and 10
    /// in band 2, the rest further out. (Before the test, a tally over the cap less the acquired objects' cost trims
    /// those (`LodBand::EvictOverBudget` 0x00618370), which is the model loader's and changes no tally.)
    ///
    /// Then a creature has the band stored (slot 0x144, [`crate::rendering::lod_band::set_band`]), and the object is
    /// shown or hidden by the distance, unless it is bound to the dialogue or cutscene running
    /// (`IsObjectInDialogOrCutscene`): a hidden one fades out of the scene and raises no animation event
    /// ([`crate::world::objects::scene::set_visible`], a shown one's effects applied again inside the call with the
    /// game's tables). `cx.dt` is the frame's real seconds, `cx.game_dt` its game seconds.
    pub fn put_in_band(
        &mut self,
        game: &mut crate::game::Game<'_>,
        id: u32,
        distance: f32,
        band: i32,
        cx: PassContext,
    ) {
        let world = &mut *game.world;
        let mut band = band;
        loop {
            let i = band as usize;
            let before = self.tallies[i];
            self.tallies[i] = OBJECT_BAND_COST + before;
            if band == FAR_BAND || self.tallies[i] <= BAND_CAP[i] {
                break;
            }
            self.tallies[i] = before;
            band += 1;
        }
        if world
            .get(id)
            .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature)
        {
            crate::rendering::lod_band::set_band(world, id, Some(band));
        }
        if world.activity(id).is_some_and(|o| o.active) && !world.object_in_dialog_or_cutscene(id) {
            let shown = crate::world::objects::scene::shown_at(world, id, distance);
            crate::world::objects::scene::set_visible(game, id, shown, cx.dt, cx.game_dt);
        }
    }

    /// The entries still waiting, by class.
    pub fn waiting(&self) -> [usize; 3] {
        [self.queues[0].len(), self.queues[1].len(), self.queues[2].len()]
    }
}

/// Whether an object's model fade must be written to its materials: it is at an alpha other than the one last written,
/// and not the plain 1 that was never faded (`CCObject::UpdateFade` 0x00695A90 gives `ApplyFade` 0x00695060 the alpha).
pub fn scene_fade_needs_write(alpha: f32, last: Option<f32>) -> bool {
    !(alpha >= 1.0 && last.is_none() || last == Some(alpha))
}
