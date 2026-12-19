//! The scene's light manager: which lights the scene has, and the choice of each drawn thing's lights
//! (`Renderer::LightManagerDefault`, one a scene, constructor 0x00464BE0).
//!
//! It holds the scene's lights in six lists by whom they are for and how they compete, each held to a capacity by the
//! graphics detail; three stamps (the lights changed, the layout changed, the frame); the frame's sun and the way the
//! shadows fall; and the light-subset switch a cutscene sets. What happens, in order:
//! 1. a model enters the scene: its lights join their lists ([`LightManager::add_model`], `AddLights` 0x00464E30), and
//!    the lights stamp rises if a level's static point light, an ambient light or a probe joined; it leaves: they leave
//!    ([`LightManager::remove_model`], `RemoveLights` 0x00465190), the stamp rising for any light;
//! 2. each frame, before the draw: the frame stamp rises, the shadows' way and the sun are worked out from the layout
//!    ([`LightManager::prepare_frame`], `PrepareFrame` 0x00462360 and `BeginUpdate` 0x00462800), and the lights' waves
//!    step ([`LightManager::advance_flicker`]);
//! 3. in the draw, for each visible thing (`ChooseLightsOf` 0x004654E0): a figure's state is chosen at most once a
//!    frame, all its groups each time ([`LightManager::choose_for_figure`], `ChooseForMoving` 0x00464560); any other
//!    thing's dynamic group each frame, and its static, probe and (for a prop) ambient groups only when it moved or the
//!    stamps changed ([`LightManager::choose_for_level`], `ChooseForLevel` 0x00464310);
//! 4. a cutscene as it starts to play sets the subset switch to its own light occlusion and, as it is torn down, back
//!    on; both raise the layout stamp, so every state chooses again at once ([`LightManager::begin_cut`],
//!    [`LightManager::end_cut`]).

mod renderable;
mod storage;

pub use renderable::{
    LIT_AS_FIGURE, LightsChoice, OWNER_PROP, RENDERABLE_CLOTH, RENDERABLE_KIND_8, RENDERABLE_MESH, choice_for,
};
pub use storage::{ListKind, SubsetRef};

use super::LightId;
use super::choice::{Candidate, LightGroup, MAX_GROUP_LIGHTS, Pace, insert_ranked};
use super::flicker::{Wave, WaveSeed};
use super::node::{Body, RoomLights, SceneLight};
use super::state::{LightState, SunRegister};
use super::sun::{DynShadow, STRAIGHT_DOWN, SceneLayout, Sun, sun_of};
use paragon_math::math::Vec3;
use storage::{LightStore, SubsetTable};

/// A light's flicker, as its blueprint gives it (`IntensityVariation`, `IntensityPeriod`, `IntensityPeriodDelta`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Flicker {
    pub variation: f32,
    pub period: f32,
    pub period_delta: f32,
}

/// A light as a model brings it into the scene: the node, and its blueprint's flicker.
#[derive(Clone, Debug, PartialEq)]
pub struct NewLight {
    pub light: SceneLight,
    pub flicker: Flicker,
}

/// Whether a figure's static choice keeps only the lights its subset lets in (`ChooseFor`'s last argument, 0x00463EDA):
/// an occludable light not listed in the subset scores nothing.
type Subset<'a> = Option<SubsetRef<'a>>;

/// The share of the figures' sun a figure in the sun's shade keeps (0x00AE7BD8).
pub const SHADED_SUN: f32 = 0.1;
/// How far apart on an axis, strictly, a figure's centre and the lamp must be for the low-detail sun to point from one
/// to the other (the float at 0x00AE7110).
const LOW_DETAIL_SUN_APART: f32 = 0.001;

/// The scene's light manager.
#[derive(Clone, Debug)]
pub struct LightManager {
    store: LightStore,
    seed: WaveSeed,
    detail: i32,
    /// The lights stamp (+0xD0), the layout stamp (+0xD4) and the frame stamp (+0xD8), each 1 from the constructor.
    lights_stamp: u32,
    layout_stamp: u32,
    frame: u32,
    layout: SceneLayout,
    rooms: RoomLights,
    /// The layout's light subsets (`LvlLightSubsetList`, field 3800, the layout's +0x4A0): each a sorted list of light
    /// ids, the sun let in where it starts with -1.
    subsets: SubsetTable,
    /// The light-subset switch (+0x121): on from the constructor (0x00464D88).
    subsets_on: bool,
    sun: Sun,
    shadow: Vec3,
    /// The scene's player position (+0x70): the zero vector from the scene's constructor (0x00539FE0).
    player: Vec3,
}

/// The stamps' first value (the constructor's 1, 0x00464C15).
const FIRST_STAMP: u32 = 1;

impl LightManager {
    /// A scene's manager at that graphics detail, with no lights and no layout.
    pub fn new(detail: i32) -> Self {
        Self {
            store: LightStore::default(),
            seed: WaveSeed::default(),
            detail,
            lights_stamp: FIRST_STAMP,
            layout_stamp: FIRST_STAMP,
            frame: FIRST_STAMP,
            layout: SceneLayout::None,
            rooms: RoomLights::default(),
            subsets: SubsetTable::default(),
            subsets_on: true,
            sun: sun_of(&SceneLayout::None, STRAIGHT_DOWN),
            shadow: STRAIGHT_DOWN,
            player: Vec3::ZERO,
        }
    }

    /// The area's layout: its kind and sun, the rooms' light lists and the light subsets.
    pub fn set_layout(&mut self, layout: SceneLayout, rooms: RoomLights, subsets: Vec<Vec<i32>>) {
        self.layout = layout;
        self.rooms = rooms;
        self.subsets = SubsetTable::from_vecs(subsets);
        self.sun = sun_of(&self.layout, self.shadow);
    }

    /// `ApplyQuality` (0x00462210), as the options change the graphics detail: the capacity each next choice holds a
    /// group to. A slot past a lowered capacity is no longer chosen and fades out.
    pub fn set_graphics_detail(&mut self, detail: i32) {
        self.detail = detail;
    }

    pub fn graphics_detail(&self) -> i32 {
        self.detail
    }

    /// `AddLights` (0x00464E30): a model's lights join the scene, each to its list ([`ListKind::of`]; a light that
    /// joins none is not kept), each point light with a variation above 0 given its wave (`Instantiate` 0x0055FAC0,
    /// drawing from the waves' generator in this order). Answers the ids the model's lights have, to take them out
    /// again.
    pub fn add_model(&mut self, lights: impl IntoIterator<Item = NewLight>) -> Vec<LightId> {
        let iter = lights.into_iter();
        let mut ids = Vec::with_capacity(iter.size_hint().0);
        let mut raises = false;
        for NewLight { light, flicker } in iter {
            let Some(list) = ListKind::of(&light) else {
                continue;
            };
            let wave = light
                .point()
                .and_then(|_| Wave::of(flicker.variation, flicker.period, flicker.period_delta, &mut self.seed));
            raises |= list.raises_lights_stamp();
            ids.push(self.store.insert(list, light, wave));
        }
        if raises {
            self.lights_changed();
        }
        ids
    }

    /// `RemoveLights` (0x00465190): a model's lights leave the scene; a slot that held one drops when its group's fades
    /// next run. The lights stamp rises whenever the model had a light.
    pub fn remove_model(&mut self, ids: &[LightId]) {
        if ids.is_empty() {
            return;
        }
        self.store.remove_batch(ids);
        self.lights_changed();
    }

    /// `MarkChanged` (0x00461F40).
    fn lights_changed(&mut self) {
        self.lights_stamp = self.lights_stamp.wrapping_add(1);
    }

    /// `MarkLayoutChanged` (0x00461F60): every state chooses again at once.
    fn layout_changed(&mut self) {
        self.layout_stamp = self.layout_stamp.wrapping_add(1);
    }

    pub fn light(&self, id: LightId) -> Option<&SceneLight> {
        self.store.get(id)
    }

    /// A light to write its values to: a clip's channel, a cutscene's action, the shown flag of its model.
    pub fn light_mut(&mut self, id: LightId) -> Option<&mut SceneLight> {
        self.store.get_mut(id)
    }

    /// The lights of a list, in the order they joined it.
    pub fn list(&self, kind: ListKind) -> &[LightId] {
        self.store.list(kind)
    }

    /// Whether the light has an authored flicker wave (`IntensityVariation > 0`).
    pub fn is_flickering(&self, id: LightId) -> bool {
        self.store.is_flickering(id)
    }

    /// Updates `shown` on every dynamic light (`LevelDynamic`, `FigureDynamic`) owned by a room using
    /// `room_shown(room)` (`CRoom::Show` 0x005D2360 sets or clears owner flag bit 1 on the room's scene objects;
    /// `LightList::ChooseFor` 0x00463E40 tests that flag for dynamic lists alone, leaving static lights, probes and
    /// ambient lights untouched). Roomless dynamic lights (`room: None`, such as attached VFX lights driven by their
    /// owner's visibility) are left unchanged. Returns whether any light's `shown` flag changed.
    pub fn sync_room_shown(&mut self, mut room_shown: impl FnMut(i32) -> bool) -> bool {
        let mut changed = false;
        self.store.for_each_dynamic_mut(|light| {
            if let Some(room) = light.room {
                let shown = room_shown(room);
                if light.shown != shown {
                    light.shown = shown;
                    changed = true;
                }
            }
        });
        changed
    }

    /// Part of `CutscenePlayer::Update` (0x007E3D30) as a cut goes to playing: the subset switch takes the cut's
    /// `CutsceneLightOcclusion`, and the layout stamp rises.
    pub fn begin_cut(&mut self, light_occlusion: bool) {
        self.subsets_on = light_occlusion;
        self.layout_changed();
    }

    /// The cut's teardown (`CutscenePlayer::~CutscenePlayer` 0x007E10A0): the switch on, and the layout stamp rises.
    pub fn end_cut(&mut self) {
        self.subsets_on = true;
        self.layout_changed();
    }

    /// The light-subset switch (+0x121): whether a figure's light subset counts.
    pub fn light_occlusion(&self) -> bool {
        self.subsets_on
    }

    /// The layout stamp (+0xD4), which a state compares with the one it last saw: a change makes every next choice at
    /// once.
    pub fn layout_stamp(&self) -> u32 {
        self.layout_stamp
    }

    /// The scene's player position (`ISceneInstance::SetPlayerPosition` 0x005387B0): the controlled creature's, which
    /// `PrepareFrame` reads back (`GetPlayerPosition` 0x005387D0).
    pub fn set_player_position(&mut self, at: Vec3) {
        self.player = at;
    }

    /// Each frame before the draw (`PrepareFrame` 0x00462360, `BeginUpdate` 0x00462800): the frame stamp rises
    /// (`NextFrame` 0x00461F80), the shadows' way is worked out from the layout and the focus room's dynamic shadow,
    /// and the sun from the layout.
    pub fn prepare_frame(&mut self, focus: Option<DynShadow>) {
        self.frame = self.frame.wrapping_add(1);
        self.shadow = match (self.layout, focus) {
            (SceneLayout::Terrain(sun), _) => sun.direction,
            (SceneLayout::Rooms, Some(DynShadow { enabled: true, vector })) if vector[3] == 1.0 => {
                // At 0x004623E8 w=1 denotes a place. NormalizedXYZ counts w in the four-lane length.
                let way = self.player - Vec3::new(vector[0], vector[1], vector[2]);
                way * (1.0 / (way.length_squared() + 1.0).sqrt())
            }
            (SceneLayout::Rooms, Some(DynShadow { enabled: true, vector })) => {
                let [x, y, z, _] = paragon_math::math::vec4::normalize_w(vector);
                Vec3::new(x, y, z)
            }
            _ => self.shadow,
        };
        self.sun = sun_of(&self.layout, self.shadow);
    }

    /// Every light's wave one update on (`Wave::update`, from each model's controllers): its flicker multiplier.
    pub fn advance_flicker(&mut self, dt: f32) {
        self.store.advance_flicker(dt, &mut self.seed);
    }

    /// The way the shadows fall (`GetShadowDirection` 0x00462290).
    pub fn shadow_direction(&self) -> Vec3 {
        self.shadow
    }

    /// The frame's sun (the manager's +0xF0 to +0x120).
    pub fn sun(&self) -> Sun {
        self.sun
    }

    /// The rooms' light lists from the current layout.
    pub fn rooms(&self) -> &RoomLights {
        &self.rooms
    }

    /// `LightSubsetOf` (0x004622C0) reads the model's index only when occlusion is enabled.
    /// A cut's explicit -1 suppresses the cell lookup. The host caches this index across attached meshes.
    pub fn light_subset_of(&self, held: Option<i32>, under: impl FnOnce() -> Option<usize>) -> Option<usize> {
        if !self.subsets_on {
            return None;
        }
        match held {
            Some(index) => usize::try_from(index).ok(),
            None => under(),
        }
    }

    /// Look up a resolved index in the current layout. An out-of-range index names an empty subset.
    pub fn subset(&self, index: usize) -> SubsetRef<'_> {
        self.subsets.get(index)
    }

    /// The candidates of a list for a body (`ChooseFor` 0x00463E40's scoring): every light of the list with its score;
    /// a dynamic light whose model is hidden scores nothing, and so does an occludable one the subset does not list.
    fn candidates<'a>(
        &'a self,
        kind: ListKind,
        body: &'a Body,
        subset: Subset<'a>,
    ) -> impl Iterator<Item = Candidate> + 'a {
        let dynamic = matches!(kind, ListKind::LevelDynamic | ListKind::FigureDynamic);
        self.store.list(kind).iter().filter_map(move |&id| {
            let light = self.store.get(id)?;
            let shut_out =
                (dynamic && !light.shown) || subset.is_some_and(|ids| light.occludable && !ids.contains(light.id));
            Some(Candidate {
                light: id,
                priority: light.priority,
                version: light.point().map_or(0, |p| p.version),
                score: if shut_out { 0.0 } else { light.score(body, &self.rooms) },
            })
        })
    }

    /// Top reaching (`score > 0`) lights of `kind` for `body` under `subset`, in `LightBefore` (0x00461EB0) rank
    /// order, capped at `kind.capacity(self.detail)`.
    pub fn ranked_top(&self, kind: ListKind, body: &Body, subset: Option<SubsetRef<'_>>) -> Vec<LightId> {
        let capacity = kind.capacity(self.detail);
        if capacity == 0 {
            return Vec::new();
        }
        let mut candidates = self.candidates(kind, body, subset).filter(|c| c.score > 0.0);
        let Some(first) = candidates.next() else {
            return Vec::new();
        };
        let mut top = [first; MAX_GROUP_LIGHTS];
        let mut filled = 1usize;
        for candidate in candidates {
            insert_ranked(&mut top, &mut filled, capacity, candidate);
        }
        top[..filled].iter().map(|c| c.light).collect()
    }

    /// One group's choice from one list (`ChooseFor` 0x00463E40), optionally returning its second-ranked light.
    fn choose(
        &self,
        group: &mut LightGroup,
        kind: ListKind,
        body: &Body,
        subset: Subset<'_>,
        pace: Pace,
        need_second: bool,
        dt: f32,
    ) -> Option<LightId> {
        group.choose(
            self.candidates(kind, body, subset),
            kind.capacity(self.detail),
            pace,
            need_second,
            |id| self.store.contains(id),
            dt,
        )
    }

    /// A group's fades run on with no choice (`LightList::AdvanceGroupFades` 0x00461F20).
    fn advance(&self, group: &mut LightGroup, dt: f32) {
        group.advance_fades(|id| self.store.contains(id), false, dt);
    }

    /// `SetSunOf` (0x00462470): the state's share of the sun eased toward 1, or toward [`SHADED_SUN`] where the sun can
    /// be occluded and the subset is empty or does not begin with -1; then the state given the sun, its colour's rgb
    /// times the share.
    fn set_sun_of(&self, state: &mut LightState, subset: Subset<'_>, colour: [f32; 4], at_once: bool, dt: f32) {
        let shaded = self.sun.occludable && subset.is_some_and(|s| !s.lets_sun_in());
        state.ease_sun(if shaded { SHADED_SUN } else { 1.0 }, at_once, dt);
        let share = state.sun_share();
        state.sun = SunRegister {
            direction: self.sun.direction,
            colour: [colour[0] * share, colour[1] * share, colour[2] * share, colour[3]],
        };
    }

    /// `ChooseForMoving` (0x00464560): a figure's lights for this frame, at most once a frame. `subset` is the light
    /// subset index its model carries (its cell's, [`super::subset`]). In order: the sun (the figures' colour, the
    /// share by the subset); the dynamic group from the figures' dynamic lights; the static group from the figures'
    /// static lights, those the subset shuts out scoring nothing; the probe group. At once where the layout stamp
    /// changed since the state last saw it. The ambient group is never chosen (its one caller, `ChooseLightsOf`
    /// 0x00465587, passes 0).
    ///
    /// At graphics detail 0, with two or more figure static lights and a black figure sun, the state's sun is the
    /// second light as the static choice ranked them, whether or not it scores (0x0046471D): its colour, and a way from
    /// it to the figure's centre (straight along +y where they are within 0.001 on every axis).
    pub fn choose_for_figure(&self, state: &mut LightState, body: &Body, subset: Option<usize>, dt: f32) {
        if state.seen_frame == Some(self.frame) {
            return;
        }
        state.seen_frame = Some(self.frame);
        let at_once = state.seen_layout != self.layout_stamp;
        let pace = if at_once { Pace::AtOnce } else { Pace::Fading };
        let subset = self.light_subset_of(None, || subset).map(|i| self.subset(i));
        self.set_sun_of(state, subset, self.sun.figure_colour, at_once, dt);
        self.choose(&mut state.dynamic, ListKind::FigureDynamic, body, None, pace, false, dt);
        let need_low_detail_sun = self.wants_low_detail_sun();
        let second_static = self.choose(
            &mut state.statics,
            ListKind::FigureStatic,
            body,
            subset,
            pace,
            need_low_detail_sun,
            dt,
        );
        self.choose(&mut state.probe, ListKind::Probes, body, None, pace, false, dt);
        if let Some(sun) = self.low_detail_sun(body, second_static) {
            state.sun = sun;
        }
        state.seen_lights = self.lights_stamp;
        state.seen_layout = self.layout_stamp;
    }

    fn wants_low_detail_sun(&self) -> bool {
        let [r, g, b, _] = self.sun.figure_colour;
        self.detail == 0 && [r, g, b] == [0.0; 3]
    }

    /// The low-detail sun of [`Self::choose_for_figure`] (0x0046471D to 0x004648BD), if this frame has one: from the
    /// figure static lights as their choice just ranked them (`figureStatic.references.At(1)`).
    fn low_detail_sun(&self, body: &Body, second_static: Option<LightId>) -> Option<SunRegister> {
        if !self.wants_low_detail_sun() {
            return None;
        }
        let light = self.store.get(second_static?)?;
        let way = body.centre - light.place;
        let apart = way.x.abs() > LOW_DETAIL_SUN_APART
            || way.y.abs() > LOW_DETAIL_SUN_APART
            || way.z.abs() > LOW_DETAIL_SUN_APART;
        let [r, g, b, _] = light.colour();
        Some(SunRegister {
            direction: if apart { way.normalized() } else { Vec3::Y },
            colour: [r, g, b, 1.0],
        })
    }

    /// `ChooseForLevel` (0x00464310): a level renderable's lights for this frame. In order: the sun (the level's
    /// colour; the subset only for a `prop`); the dynamic group, every call; the static and probe groups chosen when
    /// the renderable is not `still`, or the lights or layout stamp changed since the state last saw them, else only
    /// their fades run; for a prop, the ambient group chosen on the same stamps, else its fades run. At once where the
    /// layout stamp changed.
    pub fn choose_for_level(
        &self,
        state: &mut LightState,
        body: &Body,
        subset: Option<usize>,
        still: bool,
        prop: bool,
        dt: f32,
    ) {
        let at_once = state.seen_layout != self.layout_stamp;
        let pace = if at_once { Pace::AtOnce } else { Pace::Fading };
        let subset = self
            .light_subset_of(None, || subset.filter(|_| prop))
            .map(|i| self.subset(i));
        self.set_sun_of(state, subset, self.sun.level_colour, at_once, dt);
        let afresh = at_once || state.seen_lights != self.lights_stamp;
        self.choose(&mut state.dynamic, ListKind::LevelDynamic, body, None, pace, false, dt);
        if !still || afresh {
            self.choose(&mut state.statics, ListKind::LevelStatic, body, subset, pace, false, dt);
            self.choose(&mut state.probe, ListKind::Probes, body, None, pace, false, dt);
        } else {
            self.advance(&mut state.statics, dt);
            self.advance(&mut state.probe, dt);
        }
        if prop {
            if afresh {
                self.choose(&mut state.ambient, ListKind::Ambient, body, None, pace, false, dt);
            } else {
                self.advance(&mut state.ambient, dt);
            }
        }
        state.seen_lights = self.lights_stamp;
        state.seen_layout = self.layout_stamp;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lights::node::{Domain, LightKind, PointLight};
    use crate::lights::sun::LayoutSun;

    fn fill(at: Vec3, colour: [f32; 4]) -> NewLight {
        NewLight {
            light: SceneLight::new(
                LightKind::Point(PointLight::new(colour, 10.0, true, 0)),
                at,
                Domain::Figures,
                None,
            ),
            flicker: Flicker::default(),
        }
    }

    fn body(centre: Vec3) -> Body {
        Body {
            centre,
            radius: 0.5,
            room: None,
            second_room: None,
        }
    }

    fn black_sun() -> SceneLayout {
        SceneLayout::Terrain(LayoutSun {
            direction: Vec3::new(0.0, 0.0, -1.0),
            level_colour: [0.0, 0.0, 0.0, 1.0],
            figure_colour: [0.0, 0.0, 0.0, 1.0],
            occludable: false,
        })
    }

    /// `AddLights` (0x00464E30): only a level static point light, an ambient light or a probe raises the lights stamp;
    /// `RemoveLights` (0x00465190) raises it for any light.
    #[test]
    fn the_lights_stamp_rises_for_what_a_level_thing_may_hold() {
        let mut manager = LightManager::new(3);
        let start = manager.lights_stamp;
        let figure = manager.add_model([fill(Vec3::ZERO, [1.0; 4])]);
        assert_eq!(manager.lights_stamp, start, "a figure light");
        let mut dynamic = fill(Vec3::ZERO, [1.0; 4]);
        dynamic.light.domain = Domain::Level;
        dynamic.light.point_mut().unwrap().is_static = false;
        manager.add_model([dynamic]);
        assert_eq!(manager.lights_stamp, start, "a level dynamic light");
        let mut lamp = fill(Vec3::ZERO, [1.0; 4]);
        lamp.light.domain = Domain::Level;
        manager.add_model([lamp]);
        assert_eq!(manager.lights_stamp, start + 1, "a level static light");
        manager.remove_model(&figure);
        assert_eq!(manager.lights_stamp, start + 2, "any light leaving");
        manager.remove_model(&[]);
        assert_eq!(manager.lights_stamp, start + 2, "a model with none");
    }

    /// `ChooseForMoving` (0x00464560) at graphics detail 0 with two or more figure static lights and a black figure
    /// sun: the sun is the second light as the static choice ranked them, its colour with alpha 1 and its way from it
    /// to the figure's centre, along +y within 0.001 (0x0046471D to 0x004648BD). Any other detail, one light or a sun
    /// not black leaves the sun.
    #[test]
    fn at_the_lowest_detail_the_second_figure_light_is_the_sun() {
        let mut manager = LightManager::new(0);
        manager.set_layout(black_sun(), RoomLights::default(), Vec::new());
        manager.add_model([fill(Vec3::new(1.0, 0.0, 0.0), [9.0; 4])]);
        manager.prepare_frame(None);
        let mut one = LightState::default();
        manager.choose_for_figure(&mut one, &body(Vec3::ZERO), None, 0.0);
        assert_eq!(one.sun.colour, [0.0, 0.0, 0.0, 1.0], "one light: the layout's");
        manager.add_model([fill(Vec3::new(0.0, 0.0, 10.0), [1.0, 0.5, 0.25, 0.0])]);
        manager.prepare_frame(None);
        let mut figure = LightState::default();
        manager.choose_for_figure(&mut figure, &body(Vec3::ZERO), None, 0.0);
        assert_eq!(figure.sun.colour, [1.0, 0.5, 0.25, 1.0]);
        assert_eq!(figure.sun.direction, Vec3::new(0.0, 0.0, -1.0));
        // A second-ranked light by its version, within 0.001 of the figure on every axis: lit along +y.
        let mut near = LightManager::new(0);
        near.set_layout(black_sun(), RoomLights::default(), Vec::new());
        let mut later = fill(Vec3::new(0.0, 0.0, 10.0), [1.0; 4]);
        later.light.point_mut().unwrap().version = 1;
        near.add_model([fill(Vec3::new(5.0, 0.0, 0.0), [1.0; 4]), later]);
        near.prepare_frame(None);
        let mut at = LightState::default();
        near.choose_for_figure(&mut at, &body(Vec3::new(0.0005, 0.0, 10.0005)), None, 0.0);
        assert_eq!(at.sun.direction, Vec3::Y);
        manager.set_graphics_detail(1);
        manager.prepare_frame(None);
        let mut high = LightState::default();
        manager.choose_for_figure(&mut high, &body(Vec3::ZERO), None, 0.0);
        assert_eq!(high.sun.colour, [0.0, 0.0, 0.0, 1.0], "detail 1: the layout's");
    }

    /// Every light's wave steps its flicker multiplier, a steady light's staying 1 (`Object::UpdateControllers`
    /// 0x00547580, `Update` 0x008156E0).
    #[test]
    fn the_waves_write_each_lights_flicker() {
        let mut manager = LightManager::new(3);
        let mut flickering = fill(Vec3::ZERO, [1.0; 4]);
        flickering.flicker = Flicker {
            variation: 0.5,
            period: 0.1,
            period_delta: 0.0,
        };
        let ids = manager.add_model([flickering, fill(Vec3::ZERO, [1.0; 4])]);
        manager.advance_flicker(0.0);
        let flicker = |id| manager.light(id).and_then(SceneLight::point).map(|p| p.flicker);
        assert!((flicker(ids[0]).unwrap() - 0.735_572_4).abs() < 1e-6);
        assert_eq!(flicker(ids[1]), Some(1.0));
        assert!(manager.is_flickering(ids[0]));
        assert!(!manager.is_flickering(ids[1]));
        manager.remove_model(&ids[..1]);
        assert!(!manager.is_flickering(ids[0]));
    }

    /// Removing and re-adding lights reuses slab slots without stale ids ever resolving to newly inserted lights.
    #[test]
    fn removed_light_ids_do_not_alias_reused_slots() {
        let mut manager = LightManager::new(3);
        let first = manager.add_model([fill(Vec3::X, [1.0; 4])]);
        manager.remove_model(&first);
        let second = manager.add_model([fill(Vec3::Y, [0.5; 4])]);
        assert_ne!(first[0], second[0]);
        assert!(manager.light(first[0]).is_none());
        assert_eq!(manager.light(second[0]).map(|l| l.place), Some(Vec3::Y));
        assert_eq!(manager.list(ListKind::FigureStatic), &[second[0]]);
    }

    /// Flattened subsets preserve the first-element sun test and binary-search sorted light ids even if given unsorted.
    #[test]
    fn subset_table_preserves_sun_flag_and_finds_unsorted_ids() {
        let mut manager = LightManager::new(3);
        manager.set_layout(
            SceneLayout::Terrain(LayoutSun {
                direction: Vec3::new(0.0, 0.0, -1.0),
                level_colour: [1.0; 4],
                figure_colour: [1.0; 4],
                occludable: true,
            }),
            RoomLights::default(),
            vec![vec![9, -1, 2], vec![-1, 9, 2]],
        );
        let mut occludable = fill(Vec3::X, [1.0; 4]);
        occludable.light.occludable = true;
        occludable.light.id = 2;
        let lamp = manager.add_model([occludable])[0];
        manager.prepare_frame(None);
        let mut shaded = LightState::default();
        manager.choose_for_figure(&mut shaded, &body(Vec3::ZERO), Some(0), 0.0);
        assert_eq!(shaded.sun_share(), SHADED_SUN, "first entry != -1 shades sun");
        assert_eq!(shaded.held()[1].slots()[0].light, lamp);
        let mut lit = LightState::default();
        manager.choose_for_figure(&mut lit, &body(Vec3::ZERO), Some(1), 0.0);
        assert_eq!(lit.sun_share(), 1.0, "first entry == -1 lets sun in");
        assert_eq!(lit.held()[1].slots()[0].light, lamp);
    }

    /// `ranked_top` returns reaching lights in `LightBefore` rank order, capped at `kind.capacity(detail)` and
    /// respecting subset occlusion.
    #[test]
    fn ranked_top_respects_rank_subset_and_detail_capacity() {
        let mut manager = LightManager::new(3);
        let mut priority = fill(Vec3::new(8.0, 0.0, 0.0), [1.0; 4]);
        priority.light.priority = true;
        let mut occluded = fill(Vec3::new(0.5, 0.0, 0.0), [1.0; 4]);
        occluded.light.occludable = true;
        occluded.light.id = 7;
        let near = fill(Vec3::new(1.0, 0.0, 0.0), [1.0; 4]);
        let mid = fill(Vec3::new(3.0, 0.0, 0.0), [1.0; 4]);
        let far = fill(Vec3::new(5.0, 0.0, 0.0), [1.0; 4]);
        let out_of_range = fill(Vec3::new(50.0, 0.0, 0.0), [1.0; 4]);
        let ids = manager.add_model([far, occluded, mid, near, priority, out_of_range]);
        let [id_far, id_occluded, id_mid, id_near, id_priority, _] = ids[..] else {
            panic!();
        };
        manager.set_layout(SceneLayout::Rooms, RoomLights::default(), vec![vec![99]]);
        let at = body(Vec3::ZERO);
        assert_eq!(
            manager.ranked_top(ListKind::FigureStatic, &at, Some(manager.subset(0))),
            vec![id_priority, id_near, id_mid]
        );
        assert_eq!(
            manager.ranked_top(ListKind::FigureStatic, &at, None),
            vec![id_priority, id_occluded, id_near]
        );
        manager.set_graphics_detail(0);
        assert_eq!(
            manager.ranked_top(ListKind::FigureStatic, &at, None),
            vec![id_priority],
            "detail 0 caps FigureStatic at capacity 1"
        );
        assert!(
            manager.ranked_top(ListKind::FigureDynamic, &at, None).is_empty(),
            "detail 0 caps FigureDynamic at capacity 0"
        );
        let _ = id_far;
    }
}
