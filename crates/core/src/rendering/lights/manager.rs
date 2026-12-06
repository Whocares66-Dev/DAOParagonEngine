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

use super::LightId;
use super::choice::{Candidate, LightGroup, Pace};
use super::flicker::{Wave, WaveSeed};
use super::node::{Body, Domain, LightKind, RoomLights, SceneLight};
use super::state::{LightState, SunRegister};
use super::sun::{DynShadow, STRAIGHT_DOWN, SceneLayout, Sun, shadow_direction, sun_of};
use crate::math::Vec3;
use std::collections::BTreeMap;

/// The lists a light joins (`LightManagerDefault` +0x0C to +0x84), by `AddLights` (0x00464E30).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ListKind {
    /// The level's point lights that are not static (+0x0C): an effect's, a layout's that is not static.
    LevelDynamic,
    /// The level's static point lights (+0x24): a layout's lamps.
    LevelStatic,
    /// The probes (+0x3C).
    Probes,
    /// The ambient lights (+0x54).
    Ambient,
    /// The figures' static point lights (+0x6C): a room's figure lamps.
    FigureStatic,
    /// The figures' point lights that are not static (+0x84): an effect's figure lights.
    FigureDynamic,
}

impl ListKind {
    /// The list a light joins (`AddLights` 0x00464E30): a point light by its domain and staticness; an ambient light or
    /// a probe of the level to its own list; an ambient light or a probe of the figures' domain to none.
    pub fn of(light: &SceneLight) -> Option<ListKind> {
        match (light.domain, &light.kind) {
            (Domain::Figures, LightKind::Point(p)) if p.is_static => Some(ListKind::FigureStatic),
            (Domain::Figures, LightKind::Point(_)) => Some(ListKind::FigureDynamic),
            (Domain::Figures, _) => None,
            (Domain::Level, LightKind::Point(p)) if p.is_static => Some(ListKind::LevelStatic),
            (Domain::Level, LightKind::Point(_)) => Some(ListKind::LevelDynamic),
            (Domain::Level, LightKind::Ambient { .. }) => Some(ListKind::Ambient),
            (Domain::Level, LightKind::Probe) => Some(ListKind::Probes),
        }
    }

    /// Whether a light joining this list changes what a level renderable's static, probe or ambient groups may hold
    /// (0x00465165): the level's static lights, its ambient lights and its probes.
    fn raises_lights_stamp(self) -> bool {
        matches!(self, ListKind::LevelStatic | ListKind::Ambient | ListKind::Probes)
    }

    /// The most lights a group chosen from this list holds (`ApplyQuality` 0x00462210): three static and two dynamic
    /// lights above graphics detail 0, one and none at it; one probe and one ambient light at any detail.
    pub fn capacity(self, detail: i32) -> usize {
        let lowest = detail == 0;
        match self {
            ListKind::LevelStatic | ListKind::FigureStatic if lowest => 1,
            ListKind::LevelStatic | ListKind::FigureStatic => 3,
            ListKind::LevelDynamic | ListKind::FigureDynamic if lowest => 0,
            ListKind::LevelDynamic | ListKind::FigureDynamic => 2,
            ListKind::Probes | ListKind::Ambient => 1,
        }
    }
}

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
type Subset<'a> = Option<&'a [i32]>;

/// The share of the figures' sun a figure in the sun's shade keeps (0x00AE7BD8).
pub const SHADED_SUN: f32 = 0.1;
/// The first entry of a light subset that lets the sun in (`CMP dword ptr [EAX], -1` at 0x00462491).
const SUBSET_LETS_SUN_IN: i32 = -1;
/// How far apart on an axis, strictly, a figure's centre and the lamp must be for the low-detail sun to point from one
/// to the other (the float at 0x00AE7110).
const LOW_DETAIL_SUN_APART: f32 = 0.001;

/// The scene's light manager.
#[derive(Clone, Debug)]
pub struct LightManager {
    lights: BTreeMap<LightId, SceneLight>,
    waves: BTreeMap<LightId, Wave>,
    seed: WaveSeed,
    lists: BTreeMap<ListKind, Vec<LightId>>,
    next_id: u64,
    detail: i32,
    /// The lights stamp (+0xD0), the layout stamp (+0xD4) and the frame stamp (+0xD8), each 1 from the constructor.
    lights_stamp: u32,
    layout_stamp: u32,
    frame: u32,
    layout: SceneLayout,
    rooms: RoomLights,
    /// The layout's light subsets (`LvlLightSubsetList`, field 3800, the layout's +0x4A0): each a sorted list of light
    /// ids, the sun let in where it starts with -1.
    subsets: Vec<Vec<i32>>,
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
            lights: BTreeMap::new(),
            waves: BTreeMap::new(),
            seed: WaveSeed::default(),
            lists: BTreeMap::new(),
            next_id: 0,
            detail,
            lights_stamp: FIRST_STAMP,
            layout_stamp: FIRST_STAMP,
            frame: FIRST_STAMP,
            layout: SceneLayout::None,
            rooms: RoomLights::default(),
            subsets: Vec::new(),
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
        self.subsets = subsets;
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
        let mut ids = Vec::new();
        let mut raises = false;
        for NewLight { light, flicker } in lights {
            let Some(list) = ListKind::of(&light) else {
                continue;
            };
            let id = LightId(self.next_id);
            self.next_id += 1;
            if light.point().is_some()
                && let Some(wave) = Wave::of(flicker.variation, flicker.period, flicker.period_delta, &mut self.seed)
            {
                self.waves.insert(id, wave);
            }
            raises |= list.raises_lights_stamp();
            self.lists.entry(list).or_default().push(id);
            self.lights.insert(id, light);
            ids.push(id);
        }
        if raises {
            self.lights_changed();
        }
        ids
    }

    /// `RemoveLights` (0x00465190): a model's lights leave the scene; a slot that held one drops when its group's fades
    /// next run. The lights stamp rises whenever the model had a light.
    pub fn remove_model(&mut self, ids: &[LightId]) {
        for id in ids {
            self.lights.remove(id);
            self.waves.remove(id);
            for list in self.lists.values_mut() {
                list.retain(|l| l != id);
            }
        }
        if !ids.is_empty() {
            self.lights_changed();
        }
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
        self.lights.get(&id)
    }

    /// A light to write its values to: a clip's channel, a cutscene's action, the shown flag of its model.
    pub fn light_mut(&mut self, id: LightId) -> Option<&mut SceneLight> {
        self.lights.get_mut(&id)
    }

    /// The lights of a list, in the order they joined it.
    pub fn list(&self, kind: ListKind) -> &[LightId] {
        self.lists.get(&kind).map_or(&[], Vec::as_slice)
    }

    /// `CutscenePlayer::Update` (0x007E3D30) as a cut goes to playing: the subset switch takes the cut's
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
        self.shadow = shadow_direction(self.shadow, &self.layout, focus, self.player);
        self.sun = sun_of(&self.layout, self.shadow);
    }

    /// Every light's wave one update on (`Wave::update`, from each model's controllers): its flicker multiplier.
    pub fn advance_flicker(&mut self, dt: f32) {
        for (id, wave) in &mut self.waves {
            let flicker = wave.update(dt, &mut self.seed);
            if let Some(point) = self.lights.get_mut(id).and_then(SceneLight::point_mut) {
                point.flicker = flicker;
            }
        }
    }

    /// The way the shadows fall (`GetShadowDirection` 0x00462290).
    pub fn shadow_direction(&self) -> Vec3 {
        self.shadow
    }

    /// The frame's sun (the manager's +0xF0 to +0x120).
    pub fn sun(&self) -> Sun {
        self.sun
    }

    /// `LightSubsetOf` (0x004622C0): the subset a body's index names while the switch is on; a body of no subset index,
    /// or any while the switch is off, has none. An index past the layout's table names an empty subset.
    fn subset_of(&self, index: Option<usize>) -> Subset<'_> {
        let index = index.filter(|_| self.subsets_on)?;
        Some(self.subsets.get(index).map_or(&[], Vec::as_slice))
    }

    /// The candidates of a list for a body (`ChooseFor` 0x00463E40's scoring): every light of the list with its score;
    /// a dynamic light whose model is hidden scores nothing, and so does an occludable one the subset does not list.
    fn candidates(&self, kind: ListKind, body: &Body, subset: Subset<'_>) -> Vec<Candidate> {
        let dynamic = matches!(kind, ListKind::LevelDynamic | ListKind::FigureDynamic);
        self.list(kind)
            .iter()
            .filter_map(|&id| {
                let light = self.lights.get(&id)?;
                let shut_out =
                    (dynamic && !light.shown) || subset.is_some_and(|ids| light.occludable && !ids.contains(&light.id));
                Some(Candidate {
                    light: id,
                    priority: light.priority,
                    version: light.point().map_or(0, |p| p.version),
                    score: if shut_out { 0.0 } else { light.score(body, &self.rooms) },
                })
            })
            .collect()
    }

    /// One group's choice from one list (`ChooseFor` 0x00463E40); the list's lights as it ranked them.
    fn choose(
        &self,
        group: &mut LightGroup,
        kind: ListKind,
        body: &Body,
        subset: Subset<'_>,
        pace: Pace,
        dt: f32,
    ) -> Vec<Candidate> {
        let candidates = self.candidates(kind, body, subset);
        group.choose(
            &candidates,
            kind.capacity(self.detail),
            pace,
            |id| self.lights.contains_key(&id),
            dt,
        )
    }

    /// A group's fades run on with no choice (`LightList::AdvanceGroupFades` 0x00461F20).
    fn advance(&self, group: &mut LightGroup, dt: f32) {
        group.advance_fades(|id| self.lights.contains_key(&id), false, dt);
    }

    /// `SetSunOf` (0x00462470): the state's share of the sun eased toward 1, or toward [`SHADED_SUN`] where the sun can
    /// be occluded and the subset is empty or does not begin with -1; then the state given the sun, its colour's rgb
    /// times the share.
    fn set_sun_of(&self, state: &mut LightState, subset: Subset<'_>, colour: [f32; 4], at_once: bool, dt: f32) {
        let shaded = self.sun.occludable && subset.is_some_and(|s| s.first() != Some(&SUBSET_LETS_SUN_IN));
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
        let subset = self.subset_of(subset);
        self.set_sun_of(state, subset, self.sun.figure_colour, at_once, dt);
        self.choose(&mut state.dynamic, ListKind::FigureDynamic, body, None, pace, dt);
        let statics = self.choose(&mut state.statics, ListKind::FigureStatic, body, subset, pace, dt);
        self.choose(&mut state.probe, ListKind::Probes, body, None, pace, dt);
        if let Some(sun) = self.low_detail_sun(body, &statics) {
            state.sun = sun;
        }
        state.seen_lights = self.lights_stamp;
        state.seen_layout = self.layout_stamp;
    }

    /// The low-detail sun of [`Self::choose_for_figure`] (0x0046471D to 0x004648BD), if this frame has one: from the
    /// figure static lights as their choice just ranked them (`figureStatic.references.At(1)`).
    fn low_detail_sun(&self, body: &Body, statics: &[Candidate]) -> Option<SunRegister> {
        let [r, g, b, _] = self.sun.figure_colour;
        if self.detail != 0 || statics.len() < 2 || [r, g, b] != [0.0; 3] {
            return None;
        }
        let light = self.lights.get(&statics[1].light)?;
        let way = body.centre - light.place;
        let apart = [way.x, way.y, way.z].iter().any(|c| c.abs() > LOW_DETAIL_SUN_APART);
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
        let subset = self.subset_of(subset).filter(|_| prop);
        self.set_sun_of(state, subset, self.sun.level_colour, at_once, dt);
        let afresh = at_once || state.seen_lights != self.lights_stamp;
        self.choose(&mut state.dynamic, ListKind::LevelDynamic, body, None, pace, dt);
        if !still || afresh {
            self.choose(&mut state.statics, ListKind::LevelStatic, body, subset, pace, dt);
            self.choose(&mut state.probe, ListKind::Probes, body, None, pace, dt);
        } else {
            self.advance(&mut state.statics, dt);
            self.advance(&mut state.probe, dt);
        }
        if prop {
            if afresh {
                self.choose(&mut state.ambient, ListKind::Ambient, body, None, pace, dt);
            } else {
                self.advance(&mut state.ambient, dt);
            }
        }
        state.seen_lights = self.lights_stamp;
        state.seen_layout = self.layout_stamp;
    }
}

/// A renderable's kind that takes lights, what its slot 0x1C answers (`ChooseLightsOf` 0x004654E0): a mesh node.
pub const RENDERABLE_MESH: u32 = 1;
/// A cloth node's kind (`ObjectNodeCloth::GetKind` 0x00564940).
pub const RENDERABLE_CLOTH: u32 = 10;
/// The third kind lit as a mesh is (`CMP EAX, 0x8` at 0x004654FE).
pub const RENDERABLE_KIND_8: u32 = 8;
/// The renderable's flag (+0x24) of a mesh whose material class is `character`
/// (`ObjectNodeMesh::CreateMaterialInstance` 0x0055A050): it is lit as a figure.
pub const LIT_AS_FIGURE: u32 = 0x4000;
/// The owner object's flag (slot 0xA4) a mesh whose material class is `prop` gives it: its level renderables are lit as
/// props, with an ambient light and the subset's say over the sun.
pub const OWNER_PROP: u32 = crate::rendering::scene_object::KEEPS_SPHERE;

/// Which of the manager's two choices lights a renderable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LightsChoice {
    /// [`LightManager::choose_for_level`], a prop's or not.
    Level { prop: bool },
    /// [`LightManager::choose_for_figure`].
    Figure,
}

/// `ChooseLightsOf` (0x004654E0): the choice that lights a visible renderable of that kind (slot 0x1C), flags (+0x24)
/// and owner's flags (slot 0xA4); a renderable of another kind takes no lights.
pub fn choice_for(kind: u32, flags: u32, owner_flags: u32) -> Option<LightsChoice> {
    if !matches!(kind, RENDERABLE_MESH | RENDERABLE_CLOTH | RENDERABLE_KIND_8) {
        return None;
    }
    if flags & LIT_AS_FIGURE != 0 {
        return Some(LightsChoice::Figure);
    }
    Some(LightsChoice::Level {
        prop: owner_flags & OWNER_PROP != 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rendering::lights::node::PointLight;
    use crate::rendering::lights::sun::LayoutSun;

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

    /// `ChooseLightsOf` (0x004654E0): a mesh, a cloth and kind 8 take lights; the flag 0x4000 lights it as a figure, else
    /// as the level's, a prop where its owner has the flag 0x10000; any other kind takes none.
    #[test]
    fn a_renderable_is_lit_by_its_kind_and_flags() {
        let cases = [
            (
                "a mesh",
                RENDERABLE_MESH,
                0,
                0,
                Some(LightsChoice::Level { prop: false }),
            ),
            (
                "a cloth",
                RENDERABLE_CLOTH,
                0,
                0,
                Some(LightsChoice::Level { prop: false }),
            ),
            (
                "kind 8",
                RENDERABLE_KIND_8,
                0,
                0,
                Some(LightsChoice::Level { prop: false }),
            ),
            ("another kind", 2, LIT_AS_FIGURE, OWNER_PROP, None),
            (
                "a figure's mesh",
                RENDERABLE_MESH,
                LIT_AS_FIGURE,
                OWNER_PROP,
                Some(LightsChoice::Figure),
            ),
            (
                "a prop's mesh",
                RENDERABLE_MESH,
                0,
                OWNER_PROP,
                Some(LightsChoice::Level { prop: true }),
            ),
        ];
        for (case, kind, flags, owner, choice) in cases {
            assert_eq!(choice_for(kind, flags, owner), choice, "{case}");
        }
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
        assert_ne!(flicker(ids[0]), Some(1.0));
        assert_eq!(flicker(ids[1]), Some(1.0));
    }
}
