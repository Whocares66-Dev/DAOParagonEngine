//! The lights' contract (the area's page, part 5), asked at core's boundary: the light manager as a host drives it
//! (models entering and leaving, a frame prepared, each drawn thing chosen for, its registers read), a cutscene's
//! writes, the flicker, and the sun's shadow maps. Each test is one property; its doc names the exe functions it holds
//! the code to, and says whether the property is exact (an integer, a tie, a threshold or an order) or to a tolerance
//! (a continuous value).

use super::LightId;
use super::choice::Fade;
use super::effect::LightSim;
use super::flicker::{Wave, WaveSeed};
use super::manager::{Flicker, LightManager, ListKind, NewLight};
use super::node::{Body, Domain, LightKind, PointLight, RoomLights, SceneLight};
use super::state::LightState;
use super::sun::{DynShadow, LayoutSun, NO_SUN_COLOUR, SceneLayout};
use paragon_math::math::Vec3;
use std::collections::HashMap;

/// Fixture: a graphics detail above 0, where groups hold three static and two dynamic lights.
const HIGH_DETAIL: i32 = 3;
/// Fixture: a frame's time.
const FRAME: f32 = 1.0 / 30.0;

fn point(domain: Domain, is_static: bool, at: Vec3, radius: f32) -> NewLight {
    NewLight {
        light: SceneLight::new(
            LightKind::Point(PointLight::new([1.0, 0.5, 0.25, 1.0], radius, is_static, 0)),
            at,
            domain,
            None,
        ),
        flicker: Flicker::default(),
    }
}

fn torch(x: f32) -> NewLight {
    point(Domain::Level, true, Vec3::new(x, 0.0, 0.0), 10.0)
}

fn fill(x: f32) -> NewLight {
    point(Domain::Figures, true, Vec3::new(x, 0.0, 0.0), 10.0)
}

fn body(x: f32) -> Body {
    Body {
        centre: Vec3::new(x, 0.0, 0.0),
        radius: 0.5,
        room: None,
        second_room: None,
    }
}

fn held(state: &LightState) -> [Vec<LightId>; 4] {
    state
        .held()
        .map(|group| group.slots().iter().map(|s| s.light).collect())
}

const DYNAMIC: usize = 0;
const STATIC: usize = 1;
const PROBE: usize = 2;
const AMBIENT: usize = 3;

/// The manager with the frame prepared: what the host does before each draw.
fn frame(manager: &mut LightManager) {
    manager.prepare_frame(None);
}

/// Contract 1, membership (exact). A figure light (domain 1) lights only figures, any other domain only the rest; a
/// static light competes for the static places and any other for the dynamic ones; a figure ambient light or probe
/// lights nothing (`AddLights` 0x00464E30, `ChooseLightsOf` 0x004654E0).
#[test]
fn a_light_joins_the_list_of_its_domain_and_staticness() {
    let mut manager = LightManager::new(HIGH_DETAIL);
    let ids = manager.add_model([
        torch(1.0),
        fill(1.0),
        point(Domain::Level, false, Vec3::X, 10.0),
        point(Domain::Figures, false, Vec3::X, 10.0),
    ]);
    let [level_static, figure_static, level_dynamic, figure_dynamic] = ids[..] else {
        panic!("four lights joined: {ids:?}")
    };
    frame(&mut manager);
    let mut figure = LightState::default();
    manager.choose_for_figure(&mut figure, &body(0.0), None, FRAME);
    let mut level = LightState::default();
    manager.choose_for_level(&mut level, &body(0.0), None, true, false, FRAME);
    assert_eq!(held(&figure)[STATIC], [figure_static]);
    assert_eq!(held(&figure)[DYNAMIC], [figure_dynamic]);
    assert_eq!(held(&level)[STATIC], [level_static]);
    assert_eq!(held(&level)[DYNAMIC], [level_dynamic]);

    let probe = SceneLight::new(LightKind::Probe, Vec3::ZERO, Domain::Figures, None);
    let ambient = SceneLight::new(
        LightKind::Ambient { colour: [1.0; 4] },
        Vec3::ZERO,
        Domain::Figures,
        None,
    );
    for light in [probe, ambient] {
        assert_eq!(ListKind::of(&light), None);
        let flicker = Flicker::default();
        assert!(manager.add_model([NewLight { light, flicker }]).is_empty());
    }
}

/// Contract 1, membership (exact). A model that leaves takes its lights from every list, and a slot that held one
/// drops, without fading, when its group's fades next run (`RemoveLights` 0x00465190, `LightGroup::AdvanceFades`
/// 0x0046AD90).
#[test]
fn a_light_whose_model_left_drops_from_its_slot_without_fading() {
    let mut manager = LightManager::new(HIGH_DETAIL);
    let model = manager.add_model([fill(1.0)]);
    let other = manager.add_model([fill(3.0)]);
    frame(&mut manager);
    let mut figure = LightState::default();
    manager.choose_for_figure(&mut figure, &body(0.0), None, FRAME);
    assert_eq!(held(&figure)[STATIC], [model[0], other[0]]);
    manager.remove_model(&model);
    assert!(manager.light(model[0]).is_none());
    assert!(manager.list(ListKind::FigureStatic).iter().all(|id| *id != model[0]));
    frame(&mut manager);
    manager.choose_for_figure(&mut figure, &body(0.0), None, FRAME);
    assert_eq!(held(&figure)[STATIC], [other[0]], "dropped, not fading out");
}

/// Contract 2, the score (to a tolerance). A version-0 point light scores |i| x (r + s - d) within its reach and
/// nothing past it; a probe one over its distance; an ambient light the mean of |r|, |g|, |b|; a light failing the room
/// test nothing; its flicker never counts (`ObjectNodePointLight::Score` 0x0053D280, `ObjectNodeLightProbe::Score`
/// 0x0053D3E0, `ObjectNodeAmbientLight::Score` 0x0053D040, the room test 0x0053D210).
#[test]
fn a_light_scores_by_its_kind_for_a_body() {
    let rooms = RoomLights::new(HashMap::from([(1, vec![2]), (5, vec![-1])]));
    let mut lamp = point(Domain::Level, true, Vec3::new(3.0, 4.0, 0.0), 6.0).light;
    let at = |room| Body {
        centre: Vec3::ZERO,
        radius: 1.0,
        room,
        second_room: None,
    };
    let close = |a: f32, b: f32| (a - b).abs() < 1e-5;
    assert!(close(lamp.score(&at(None), &rooms), 2.0), "reach 7 less 5");
    lamp.point_mut().unwrap().intensity = -2.0;
    lamp.point_mut().unwrap().flicker = 0.25;
    assert!(
        close(lamp.score(&at(None), &rooms), 4.0),
        "|intensity|, flicker not counted"
    );
    lamp.point_mut().unwrap().radius = 3.5;
    assert_eq!(lamp.score(&at(None), &rooms), 0.0, "past the reach of 4.5");

    let cases = [
        ("a light of no room passes", None, Some(9), true),
        ("a body of no room passes", Some(1), None, true),
        ("the light's own room passes", Some(1), Some(1), true),
        ("a room its room's list names passes", Some(1), Some(2), true),
        ("a room its list does not name fails", Some(1), Some(3), false),
        ("a room with no list reaches only itself", Some(4), Some(1), false),
        (
            "the list of the one entry -1 reaches every room",
            Some(5),
            Some(8),
            true,
        ),
    ];
    for (case, light_room, body_room, passes) in cases {
        let mut lamp = point(Domain::Level, true, Vec3::ZERO, 6.0).light;
        lamp.room = light_room;
        assert_eq!(lamp.score(&at(body_room), &rooms) > 0.0, passes, "{case}");
    }

    // Room 1 reaches 2 through the layout's light list, but cannot reach 3 directly.
    let mut dual = at(Some(3));
    dual.second_room = Some(2);
    for kind in [LightKind::Probe, torch(0.0).light.kind] {
        let mut light = SceneLight::new(kind, Vec3::X, Domain::Level, Some(1));
        assert_eq!(light.score(&at(Some(3)), &rooms), 0.0);
        assert!(light.score(&dual, &rooms) > 0.0);
        light.room = Some(2);
        assert_eq!(light.score(&dual, &rooms), light.score(&at(Some(2)), &rooms));
        light.room = Some(4);
        assert_eq!(light.score(&dual, &rooms), 0.0);
    }

    let probe = SceneLight::new(LightKind::Probe, Vec3::new(0.0, 4.0, 0.0), Domain::Level, None);
    assert!(close(probe.score(&at(None), &rooms), 0.25));
    let ambient = SceneLight::new(
        LightKind::Ambient {
            colour: [0.3, -0.6, 0.9, 7.0],
        },
        Vec3::ZERO,
        Domain::Level,
        Some(4),
    );
    assert!(
        close(ambient.score(&at(Some(1)), &rooms), 0.6),
        "no room test, no alpha"
    );
}

/// Contract 3, the choice (which lights: exact). The lights are ranked priority first, then the lower version, then the
/// higher score, and the group holds the first min(lights scoring above 0, capacity) of that rank, so a lower-version
/// light that scores nothing takes a place from a scoring one (`ChooseFor` 0x00463E40, `LightBefore` 0x00461EB0).
#[test]
fn the_places_go_to_the_first_of_the_rank_as_many_as_score() {
    let mut manager = LightManager::new(HIGH_DETAIL);
    let mut far = fill(100.0);
    far.light.point_mut().unwrap().version = 0;
    let mut near = fill(1.0);
    near.light.point_mut().unwrap().version = 1;
    let ids = manager.add_model([near, far, fill(2.0)]);
    frame(&mut manager);
    let mut figure = LightState::default();
    manager.choose_for_figure(&mut figure, &body(0.0), None, FRAME);
    // Two score (the version-1 light and the third); the two version-0 lights rank first, the one out of reach too.
    assert_eq!(held(&figure)[STATIC], [ids[2], ids[1]]);
}

/// Contract 3, the choice (exact). The capacities: static 3, dynamic 2, probe 1, ambient 1; at graphics detail 0 static
/// 1 and dynamic 0 (`ApplyQuality` 0x00462210).
#[test]
fn each_group_holds_its_lists_capacity_by_the_graphics_detail() {
    let cases = [
        (ListKind::LevelStatic, 3, 1),
        (ListKind::FigureStatic, 3, 1),
        (ListKind::LevelDynamic, 2, 0),
        (ListKind::FigureDynamic, 2, 0),
        (ListKind::Probes, 1, 1),
        (ListKind::Ambient, 1, 1),
    ];
    for (list, above_zero, at_zero) in cases {
        for detail in [1, 2, 3] {
            assert_eq!(list.capacity(detail), above_zero, "{list:?} at {detail}");
        }
        assert_eq!(list.capacity(0), at_zero, "{list:?} at 0");
    }
    let mut manager = LightManager::new(0);
    manager.add_model([fill(1.0), fill(2.0), point(Domain::Figures, false, Vec3::X, 10.0)]);
    frame(&mut manager);
    let mut figure = LightState::default();
    manager.choose_for_figure(&mut figure, &body(0.0), None, FRAME);
    assert_eq!(held(&figure)[STATIC].len(), 1);
    assert!(held(&figure)[DYNAMIC].is_empty());
}

/// Contract 3, the choice (exact). A dynamic light whose model is hidden scores nothing; an occludable light scores
/// nothing for a body whose subset lacks its id (`ChooseFor` 0x00463E40 at 0x00463F1F and 0x00463EDA).
#[test]
fn a_hidden_dynamic_light_and_an_occluded_one_score_nothing() {
    let mut manager = LightManager::new(HIGH_DETAIL);
    manager.set_layout(SceneLayout::Rooms, RoomLights::default(), vec![vec![7], vec![8]]);
    let dynamic = manager.add_model([point(Domain::Figures, false, Vec3::X, 10.0)])[0];
    let mut occludable = fill(1.0);
    occludable.light.occludable = true;
    occludable.light.id = 7;
    let lamp = manager.add_model([occludable])[0];
    manager.light_mut(dynamic).unwrap().shown = false;
    frame(&mut manager);
    let mut figure = LightState::default();
    manager.choose_for_figure(&mut figure, &body(0.0), Some(0), FRAME);
    assert!(held(&figure)[DYNAMIC].is_empty(), "hidden");
    assert_eq!(held(&figure)[STATIC], [lamp], "subset 0 lists id 7");
    let mut elsewhere = LightState::default();
    manager.choose_for_figure(&mut elsewhere, &body(0.0), Some(1), FRAME);
    assert!(held(&elsewhere)[STATIC].is_empty(), "subset 1 does not");
}

/// Contract 4, held lights and fades (the slot rules exact, the times to a tolerance). A light no longer chosen fades
/// from 1 to 0 over 0.25 s keeping its slot; a full group takes no newcomer; a newcomer fades in only into a slot freed
/// by that very choice; a light chosen again while fading out turns back from the weight it had (`ChooseFor`
/// 0x00463E40, `SetFadeState` 0x0046A430, `Weight` 0x0046A470, `AdvanceFades` 0x0046AD90).
#[test]
fn a_light_leaving_fades_out_and_its_slot_lets_a_newcomer_fade_in() {
    let mut manager = LightManager::new(0);
    let first = manager.add_model([fill(1.0)])[0];
    frame(&mut manager);
    let mut figure = LightState::default();
    manager.choose_for_figure(&mut figure, &body(0.0), None, FRAME);
    let second = manager.add_model([fill(-0.5)])[0];
    let step = |manager: &mut LightManager, figure: &mut LightState, dt: f32| {
        frame(manager);
        manager.choose_for_figure(figure, &body(0.0), None, dt);
        figure.held()[STATIC].slots().to_vec()
    };
    let slots = step(&mut manager, &mut figure, 0.1);
    assert_eq!(
        (slots.len(), slots[0].light, slots[0].fade),
        (1, first, Fade::Out),
        "full: no newcomer"
    );
    assert!((slots[0].weight() - 1.0).abs() < 1e-6);
    let slots = step(&mut manager, &mut figure, 0.1);
    assert!((slots[0].weight() - 0.6).abs() < 1e-5, "{slots:?}");
    // Back in reach of the first alone: it turns back from 0.6.
    manager.light_mut(second).unwrap().place = Vec3::new(50.0, 0.0, 0.0);
    let slots = step(&mut manager, &mut figure, 0.0);
    assert_eq!(slots[0].fade, Fade::In);
    assert!((slots[0].weight() - 0.6).abs() < 1e-5);
    // Then out again; once its fade ends, the second takes the freed slot fading in.
    manager.light_mut(second).unwrap().place = Vec3::new(-0.5, 0.0, 0.0);
    step(&mut manager, &mut figure, 0.0);
    let slots = step(&mut manager, &mut figure, 0.26);
    assert_eq!((slots[0].light, slots[0].fade), (second, Fade::In));
    assert_eq!(slots[0].weight(), 0.0);
}

/// Contract 4, held lights and fades (exact). A newcomer into a slot never used comes at full weight; at once (the
/// state's first choice, or the layout stamp changed) or with a priority light ranked first the group is emptied and
/// refilled at full weight; the slots stand in the rank's order, the registers' (`ChooseFor` 0x00463E40,
/// `LightGroup::Sort` 0x0046AE60).
#[test]
fn a_group_refilled_at_once_or_for_a_priority_light_is_held_whole_in_rank_order() {
    let mut manager = LightManager::new(HIGH_DETAIL);
    let ids = manager.add_model([fill(3.0), fill(1.0)]);
    frame(&mut manager);
    let mut figure = LightState::default();
    manager.choose_for_figure(&mut figure, &body(0.0), None, FRAME);
    let slots = figure.held()[STATIC].slots().to_vec();
    assert_eq!(slots.iter().map(|s| s.light).collect::<Vec<_>>(), [ids[1], ids[0]]);
    assert!(slots.iter().all(|s| s.fade == Fade::Held));
    let late = manager.add_model([fill(2.0)])[0];
    frame(&mut manager);
    manager.choose_for_figure(&mut figure, &body(0.0), None, FRAME);
    assert_eq!(
        figure.held()[STATIC].slots()[1].light,
        late,
        "a never-used slot: held at once"
    );
    assert_eq!(figure.held()[STATIC].slots()[1].fade, Fade::Held);
    // A priority light out of the others' rank empties the group: it is first, the rest refilled whole.
    let far = manager.add_model([fill(9.0)])[0];
    manager.light_mut(far).unwrap().priority = true;
    frame(&mut manager);
    manager.choose_for_figure(&mut figure, &body(0.0), None, FRAME);
    let slots = figure.held()[STATIC].slots().to_vec();
    assert_eq!(slots.iter().map(|s| s.light).collect::<Vec<_>>(), [far, ids[1], late]);
    assert!(slots.iter().all(|s| s.fade == Fade::Held));
}

/// Contract 5, when a choice is made (exact). A figure's state is chosen at most once a frame; a level renderable's
/// dynamic group each call, its static and probe groups only when it moved or the stamps changed, its ambient group
/// only for a prop (`ChooseForMoving` 0x00464560, `ChooseForLevel` 0x00464310, `MarkChanged` 0x00461F40).
#[test]
fn a_figure_is_chosen_once_a_frame_and_a_still_level_thing_on_the_stamps() {
    let mut manager = LightManager::new(HIGH_DETAIL);
    let lamp = manager.add_model([fill(1.0)])[0];
    frame(&mut manager);
    let mut figure = LightState::default();
    manager.choose_for_figure(&mut figure, &body(0.0), None, FRAME);
    manager.light_mut(lamp).unwrap().place = Vec3::new(90.0, 0.0, 0.0);
    manager.choose_for_figure(&mut figure, &body(0.0), None, FRAME);
    assert_eq!(
        figure.held()[STATIC].slots()[0].fade,
        Fade::Held,
        "the same frame: not chosen again"
    );

    let mut manager = LightManager::new(HIGH_DETAIL);
    let torch_id = manager.add_model([torch(1.0)])[0];
    let ambient = SceneLight::new(LightKind::Ambient { colour: [0.2; 4] }, Vec3::ZERO, Domain::Level, None);
    let ambient = manager.add_model([NewLight {
        light: ambient,
        flicker: Flicker::default(),
    }])[0];
    frame(&mut manager);
    let (mut still, mut moving, mut prop) = (LightState::default(), LightState::default(), LightState::default());
    let choose =
        |manager: &LightManager, still_state: &mut LightState, moving: &mut LightState, prop: &mut LightState| {
            manager.choose_for_level(still_state, &body(0.0), None, true, false, FRAME);
            manager.choose_for_level(moving, &body(0.0), None, false, false, FRAME);
            manager.choose_for_level(prop, &body(0.0), None, true, true, FRAME);
        };
    choose(&manager, &mut still, &mut moving, &mut prop);
    assert_eq!(held(&prop)[AMBIENT], [ambient]);
    assert!(held(&still)[AMBIENT].is_empty(), "not a prop");
    manager.light_mut(torch_id).unwrap().place = Vec3::new(90.0, 0.0, 0.0);
    frame(&mut manager);
    choose(&manager, &mut still, &mut moving, &mut prop);
    assert_eq!(still.held()[STATIC].slots()[0].fade, Fade::Held, "still: kept");
    assert_eq!(moving.held()[STATIC].slots()[0].fade, Fade::Out, "moved: chosen");
    // A static light joining raises the lights stamp: the still one chooses again.
    manager.add_model([torch(2.0)]);
    frame(&mut manager);
    choose(&manager, &mut still, &mut moving, &mut prop);
    assert_eq!(still.held()[STATIC].slots().len(), 2);
}

fn terrain(occludable: bool) -> SceneLayout {
    SceneLayout::Terrain(LayoutSun {
        direction: Vec3::new(0.3, 0.4, -0.5),
        level_colour: [0.5, 0.5, 0.5, 1.0],
        figure_colour: [1.0, 0.8, 0.6, 1.0],
        occludable,
    })
}

/// Contract 6, the sun (exact where it is a target, to a tolerance as it eases). A figure gets the layout's direction
/// and its figure colour times its share, a level renderable the level colour; the share eases toward 0.1 where the sun
/// is occludable and the figure's subset is empty or does not begin with -1 (else toward 1) at 4 a second, at once on a
/// layout change; among level renderables only a prop's subset counts. A room level's sun is black on both (`GetSun`
/// 0x004625D0, `SetSunOf` 0x00462470, `EaseSun` 0x0046A520, `LightSubsetOf` 0x004622C0).
#[test]
fn the_sun_is_the_layouts_times_a_share_the_subset_shades() {
    let mut manager = LightManager::new(HIGH_DETAIL);
    manager.set_layout(terrain(true), RoomLights::default(), vec![vec![-1, 4], vec![4], vec![]]);
    frame(&mut manager);
    let mut figure = LightState::default();
    manager.choose_for_figure(&mut figure, &body(0.0), Some(1), FRAME);
    assert_eq!(figure.sun_share(), 0.1, "a new state's first choice is at once");
    let registers = figure.registers(|id| manager.light(id));
    assert_eq!(registers.sun.direction, Vec3::new(0.3, 0.4, -0.5));
    assert!((registers.sun.colour[0] - 0.1).abs() < 1e-6);
    for (case, subset, share) in [
        ("lets the sun in", Some(0), 0.1 + 4.0 * FRAME),
        ("empty", Some(2), 0.1),
        ("no subset", None, 0.1 + 4.0 * FRAME),
    ] {
        frame(&mut manager);
        manager.choose_for_figure(&mut figure, &body(0.0), subset, FRAME);
        assert!(
            (figure.sun_share() - share).abs() < 1e-5,
            "{case}: {}",
            figure.sun_share()
        );
    }
    let (mut mesh, mut prop) = (LightState::default(), LightState::default());
    manager.choose_for_level(&mut mesh, &body(0.0), Some(1), true, false, FRAME);
    manager.choose_for_level(&mut prop, &body(0.0), Some(1), true, true, FRAME);
    assert_eq!((mesh.sun_share(), prop.sun_share()), (1.0, 0.1), "only a prop's subset");
    assert_eq!(mesh.registers(|id| manager.light(id)).sun.colour, [0.5, 0.5, 0.5, 1.0]);

    manager.set_layout(SceneLayout::Rooms, RoomLights::default(), Vec::new());
    frame(&mut manager);
    assert_eq!(manager.sun().figure_colour, NO_SUN_COLOUR);
    assert_eq!(manager.sun().level_colour, NO_SUN_COLOUR);
    assert_eq!(manager.sun().direction, manager.shadow_direction());
}

/// Contract 7, the creature's cell (exact). A figure is shaded by the light subset of the cell it stands in, or the one
/// a cut set on its model; none (-1) is no subset (`CCCreature::SetLightSubsetIndex` 0x0069E550, `LightSubsetOf`
/// 0x004622C0). The refresh of every creature after the party is placed (0x005D6D10) is the creature area's.
#[test]
fn a_figure_is_shaded_by_the_subset_of_its_cell_or_its_cut() {
    let mut manager = LightManager::new(HIGH_DETAIL);
    manager.set_layout(terrain(true), RoomLights::default(), vec![vec![-1], vec![3]]);
    frame(&mut manager);
    let share = |subset| {
        let mut figure = LightState::default();
        manager.choose_for_figure(&mut figure, &body(0.0), subset, FRAME);
        figure.sun_share()
    };
    assert_eq!(share(manager.light_subset_of(None, || Some(1))), 0.1, "the cell's");
    assert_eq!(share(manager.light_subset_of(Some(0), || Some(1))), 1.0, "the cut's");
    assert_eq!(share(manager.light_subset_of(Some(-1), || Some(1))), 1.0, "-1: none");
}

/// Contract 8, a cutscene (exact). As a cut begins to play the subset switch is its light occlusion (off: no figure
/// shaded, no occludable light shut out) and every state chooses again at once; at its teardown the switch is on and
/// every state chooses at once again. A cut actor's model's lights have priority (`CutscenePlayer::Update` 0x007E3D30,
/// `~CutscenePlayer` 0x007E10A0, `MarkPriority` 0x0053CC30).
#[test]
fn a_cut_sets_the_subset_switch_and_every_state_chooses_at_once() {
    let mut manager = LightManager::new(HIGH_DETAIL);
    manager.set_layout(terrain(true), RoomLights::default(), vec![vec![5]]);
    let mut occludable = fill(1.0);
    occludable.light.occludable = true;
    let lamp = manager.add_model([occludable])[0];
    frame(&mut manager);
    let mut figure = LightState::default();
    manager.choose_for_figure(&mut figure, &body(0.0), Some(0), FRAME);
    assert_eq!((figure.sun_share(), held(&figure)[STATIC].len()), (0.1, 0));
    manager.begin_cut(false);
    frame(&mut manager);
    manager.choose_for_figure(&mut figure, &body(0.0), Some(0), FRAME);
    assert_eq!(figure.sun_share(), 1.0, "at once, unshaded");
    assert_eq!(held(&figure)[STATIC], [lamp]);
    assert_eq!(figure.held()[STATIC].slots()[0].fade, Fade::Held);
    manager.end_cut();
    frame(&mut manager);
    manager.choose_for_figure(&mut figure, &body(0.0), Some(0), FRAME);
    assert_eq!(
        (figure.sun_share(), held(&figure)[STATIC].len()),
        (0.1, 0),
        "at once, no fade"
    );
}

/// Contract 8, a cutscene (exact). A cut's radius, intensity and colour actions set the actor's point lights (colour
/// with alpha 1), but not a value a clip's channel is bound to (`SetLightRadius` 0x007D0B80, `SetLightIntensity`
/// 0x007D0C80, `SetLightColor` 0x007D0C00, `SetColor` 0x0053CE10).
#[test]
fn a_cuts_light_actions_set_the_light_but_not_what_a_clip_holds() {
    let cut = paragon_types::CutsceneLight {
        radius: Some(4.0),
        intensity: Some(0.5),
        colour: Some([0.1, 0.2, 0.3]),
    };
    let mut free = sim();
    free.apply_cut(&cut, &[]);
    assert_eq!(
        (free.radius, free.intensity, free.colour),
        (4.0, 0.5, [0.1, 0.2, 0.3, 1.0])
    );
    let mut bound = sim();
    bound.apply_cut(&cut, &[(0, 24), (0, 25)]);
    assert_eq!(
        (bound.radius, bound.intensity, bound.colour),
        (5.0, 0.5, [1.0, 2.0, 4.0, 0.5])
    );
}

fn sim() -> LightSim {
    LightSim {
        item: 0,
        copy: 0,
        colour: [1.0, 2.0, 4.0, 0.5],
        radius: 5.0,
        domain: 0,
        tint: [2.0, 2.0, 2.0, 0.5],
        wave: (0.0, 0.0, 0.0),
        intensity: 1.0,
    }
}

/// Contract 9, driven lights and the register (to a tolerance). A clip's channel 24 or 25 sets the light's colour or
/// radius; the colour register is the light's colour times its owner's tint, rgb times flicker x intensity x the slot's
/// weight and alpha as it is; the position register's w is the radius (`GetExportValue` 0x0053C890, `Color` 0x0053CD90,
/// `LightState::Fill` 0x0046B260).
#[test]
fn a_held_lights_registers_are_its_place_reach_and_weighted_colour() {
    let mut effect = sim();
    effect.get_export_value(25, [7.0, 0.0, 0.0, 0.0]);
    effect.intensity = 0.5;
    let mut manager = LightManager::new(HIGH_DETAIL);
    let id = manager.add_model([effect.node(Vec3::X)])[0];
    effect.get_export_value(24, [1.0, 0.5, 0.25, 0.5]);
    effect.write_into(manager.light_mut(id).unwrap(), Vec3::new(1.0, 2.0, 0.0));
    manager.light_mut(id).unwrap().point_mut().unwrap().flicker = 0.5;
    frame(&mut manager);
    let mut level = LightState::default();
    manager.choose_for_level(&mut level, &body(0.0), None, true, false, FRAME);
    let registers = level.registers(|id| manager.light(id));
    let lit = registers.dynamic[0];
    assert_eq!((lit.place, lit.reach), (Vec3::new(1.0, 2.0, 0.0), 7.0));
    assert_eq!(lit.colour, [0.5, 0.25, 0.125, 0.25]);
}

/// Instantiate 0x0055FAC0 and RandomWaveController::Update 0x008156E0 keep the multiplier within
/// the authored variation, including when a frame crosses the end of a cycle.
#[test]
fn a_flickering_light_stays_within_its_authored_variation() {
    let mut seed = WaveSeed::default();
    let mut wave = Wave::of(0.4, 0.1, 0.0, &mut seed).unwrap();
    let start = wave.update(0.0, &mut seed);
    assert!((start - 0.788_457_9).abs() < 1e-6);
    for _ in 0..60 {
        let value = wave.update(0.01, &mut seed);
        assert!((0.6..=1.4).contains(&value), "{value}");
    }
    assert_ne!(start, wave.update(0.0, &mut seed));
}

/// Contract 11, shadow direction and reach (the inputs exact; the numbers by detail the renderer's own). A terrain
/// level's shadows fall along its sun; a room level's along the focus room's dynamic shadow when it is enabled (from a
/// place to the player when its w is 1), else as they last fell, straight down at the start (`PrepareFrame`
/// 0x00462360).
#[test]
fn the_shadows_fall_along_the_sun_or_the_focus_rooms_shadow() {
    let mut manager = LightManager::new(HIGH_DETAIL);
    frame(&mut manager);
    assert_eq!(manager.shadow_direction(), Vec3::new(0.0, 0.0, -1.0));
    manager.set_layout(SceneLayout::Rooms, RoomLights::default(), Vec::new());
    let way = |enabled, vector| Some(DynShadow { enabled, vector });
    manager.prepare_frame(way(true, [0.0, 0.6, -0.8, 0.0]));
    assert_eq!(manager.shadow_direction(), Vec3::new(0.0, 0.6, -0.8));
    manager.prepare_frame(way(false, [1.0, 0.0, 0.0, 0.0]));
    manager.prepare_frame(None);
    assert_eq!(manager.shadow_direction(), Vec3::new(0.0, 0.6, -0.8), "kept");
    manager.set_player_position(Vec3::new(3.0, 0.0, 0.0));
    manager.prepare_frame(way(true, [0.0, 0.0, 4.0, 1.0]));
    // 0x00462060 includes the homogeneous w in the length (sqrt(26)).
    let d = manager.shadow_direction();
    assert!(
        (d - Vec3::new(0.588_348_4, 0.0, -0.784_464_54)).length() < 1e-5,
        "from the place to the player: {d:?}"
    );
    manager.set_layout(terrain(false), RoomLights::default(), Vec::new());
    manager.prepare_frame(way(true, [1.0, 0.0, 0.0, 0.0]));
    assert_eq!(manager.shadow_direction(), Vec3::new(0.3, 0.4, -0.5));
}

/// Contract 11, shadow direction and reach (to a tolerance). The maps' way is the shadows', its z set to -cos 0.6 and
/// made unit again unless it points within 0.6 rad of straight up (so for any sun going down); the near map reaches 10
/// and the far 30 as made, the far moves out with the camera's blend above 0.4, and a cut's radius replaces the far
/// from the frame after its load and stays after it (`SetLightDirection` 0x00452A90, `UpdateSplits` 0x00453740,
/// `CutscenePlayer::Load` 0x007E1910, `ResetMatrices` 0x00452CB0).
#[test]
fn the_maps_fall_at_most_0_6_from_straight_down_and_reach_as_the_detail_and_cut_say() {
    use crate::shadow_maps::{CREATED_REACHES, ShadowReach, update_splits_widened};
    use crate::shadow_partition::{STEEPEST, set_light_direction};
    for going in [Vec3::new(1.0, 0.0, -0.1), Vec3::new(0.1, 0.0, -1.0)] {
        let x = going.normalized().x;
        let held = Vec3::new(x, 0.0, -STEEPEST.cos()).normalized();
        let [_, _, toward_sun] = set_light_direction(going);
        assert!((toward_sun + held).length() < 1e-5, "{going:?}: {toward_sun:?}");
    }
    let [_, _, toward_sun] = set_light_direction(Vec3::new(0.1, 0.0, 1.0));
    assert!(
        (toward_sun + Vec3::new(0.1, 0.0, 1.0).normalized()).length() < 1e-5,
        "near straight up: kept"
    );
    assert_eq!(CREATED_REACHES, (10.0, 30.0));
    let (near, far) = update_splits_widened(10.0, 30.0, 0.5);
    assert!((near - 15.0).abs() < 1e-5 && (far - 35.0).abs() < 1e-5);
    assert_eq!(update_splits_widened(10.0, 30.0, 0.3), (10.0, 30.0));
    let mut reach = ShadowReach::default();
    let kept = reach.begin_cut(50.0);
    assert_eq!(
        reach.update_frame(10.0, true, 0.0, (0.0, f32::INFINITY)).unwrap()[1].1,
        30.0,
        "the cut's load's frame"
    );
    assert_eq!(
        reach.update_frame(10.0, true, 0.0, (0.0, f32::INFINITY)).unwrap()[1].1,
        50.0,
        "from the next"
    );
    reach.end_cut(kept);
    assert_eq!(
        reach.update_frame(10.0, true, 0.0, (0.0, f32::INFINITY)).unwrap()[1].1,
        50.0,
        "kept after the cut"
    );
}

/// Contract 11, the maps' smoothing (the renderer's own, but it shows): a camera that moves more than 5 m or turns past
/// the cosine 0.95 in a frame restarts both maps' smoothing, so their fit takes the new view's bounds whole
/// (`ShadowMaps::SetCamera` 0x00452960, `Partition::Invalidate` 0x004517F0, `FitProjection` 0x00453240).
#[test]
fn a_camera_jump_restarts_the_maps_smoothing() {
    use crate::shadow_partition::{CasterBounds, camera_jumped, fit_projection};
    let ahead = Vec3::new(0.0, 1.0, 0.0);
    assert!(
        !camera_jumped((Vec3::ZERO, ahead), (Vec3::new(3.0, 4.0, 0.0), ahead)),
        "5 m"
    );
    assert!(camera_jumped((Vec3::ZERO, ahead), (Vec3::new(3.0, 4.1, 0.0), ahead)));
    let turned = Vec3::new(0.4, 0.9, 0.0).normalized();
    assert!(camera_jumped((Vec3::ZERO, ahead), (Vec3::ZERO, turned)));
    let was = CasterBounds {
        min: Vec3::ZERO,
        max: Vec3::new(1.0, 1.0, 1.0),
        cast: true,
    };
    let now = CasterBounds {
        min: Vec3::new(10.0, 10.0, 10.0),
        max: Vec3::new(11.0, 11.0, 11.0),
        cast: true,
    };
    assert_eq!(fit_projection(None, now), now, "restarted: whole");
    assert!((fit_projection(Some(&was), now).min.x - 3.5).abs() < 1e-5, "eased 0.35");
}

/// Contract 12, who casts (exact). Only an object's model casts, and only by a node whose cast flag is set and is not
/// hidden; level geometry casts nothing; at graphics detail 0 or with the shadows option off there are no maps, and the
/// near map is blurred only at detail 2 and 3 (`MarkObjectInPartition` 0x00454BD0, `SetGraphicsDetailLevel` 0x00458EB0,
/// `BlurPartition` 0x004518E0).
#[test]
fn only_an_objects_shown_casting_nodes_cast_into_maps_the_detail_allows() {
    use crate::shadow_maps::ShadowMaps;
    use crate::shadow_partition::{
        Bounds, CasterSource, EMPTY, PartitionNode, casts_into_sun_maps, mark_object_in_partition,
    };
    assert!(casts_into_sun_maps(CasterSource::Model, true));
    assert!(!casts_into_sun_maps(CasterSource::Model, false));
    assert!(!casts_into_sun_maps(CasterSource::Level, true));
    let axes = [Vec3::X, Vec3::Y, Vec3::Z];
    let hull = Bounds {
        min: Vec3::new(-10.0, -10.0, -10.0),
        max: Vec3::new(10.0, 10.0, 10.0),
    };
    let node = |casts, hidden| PartitionNode { casts, hidden };
    for (case, nodes, casts) in [
        ("a shown casting node", vec![node(true, false)], true),
        ("a hidden one", vec![node(true, true)], false),
        ("one that does not cast", vec![node(false, false)], false),
    ] {
        let mut casters = EMPTY;
        let marked = mark_object_in_partition(&mut casters, &hull, 1.0, &axes, Some((Vec3::ZERO, 1.0)), &nodes);
        assert_eq!(marked, casts, "{case}");
    }
    let mut maps = ShadowMaps::default();
    for (detail, blurred) in [(0, None), (1, Some(false)), (2, Some(true)), (3, Some(true))] {
        maps.set_graphics_detail_level(detail);
        assert_eq!(maps.maps().map(|m| m.near_blurred), blurred, "detail {detail}");
    }
    maps.set_enabled(false);
    assert!(maps.maps().is_none(), "the shadows option off");
}

/// Contract 5, when a choice is made (exact): a figure's probe group is chosen with its other groups, the nearest probe
/// held, and the registers give it (`ChooseForMoving` 0x00464560, `ObjectNodeLightProbe::Score` 0x0053D3E0,
/// `LightState::Fill` 0x0046B260).
#[test]
fn a_figure_holds_the_nearest_probe() {
    let mut manager = LightManager::new(HIGH_DETAIL);
    let near = SceneLight::new(LightKind::Probe, Vec3::new(1.0, 0.0, 0.0), Domain::Level, None);
    let far = SceneLight::new(LightKind::Probe, Vec3::new(5.0, 0.0, 0.0), Domain::Level, None);
    let ids = manager.add_model([near, far].map(|light| NewLight {
        light,
        flicker: Flicker::default(),
    }));
    frame(&mut manager);
    let mut figure = LightState::default();
    manager.choose_for_figure(&mut figure, &body(0.0), None, FRAME);
    assert_eq!(held(&figure)[PROBE], [ids[0]]);
    assert_eq!(figure.registers(|id| manager.light(id)).probe, Some(ids[0]));
}

/// `CRoom::Show` (0x005D2360) + `LightList::ChooseFor` (0x00463E40): hiding a room clears owner flag bit 1 on its
/// dynamic lights so they drop out of both level and figure choices even when their reach crosses into a connected
/// room, and restoring the room brings them back. Static lights (whose `ChooseFor` skips the owner flag) and roomless
/// dynamic lights are unaffected.
#[test]
fn sync_room_shown_gates_dynamic_room_lights_without_affecting_static_or_roomless_lights() {
    let mut manager = LightManager::new(HIGH_DETAIL);
    let rooms = RoomLights::new([(2, vec![1])].into_iter().collect());
    manager.set_layout(SceneLayout::None, rooms, Vec::new());

    let mut level_dyn = point(Domain::Level, false, Vec3::new(2.0, 0.0, 0.0), 10.0);
    level_dyn.light.room = Some(2);
    let mut level_static = point(Domain::Level, true, Vec3::new(2.0, 0.0, 0.0), 10.0);
    level_static.light.room = Some(2);
    let mut fig_dyn = point(Domain::Figures, false, Vec3::new(2.0, 0.0, 0.0), 10.0);
    fig_dyn.light.room = Some(2);
    let mut fig_static = point(Domain::Figures, true, Vec3::new(2.0, 0.0, 0.0), 10.0);
    fig_static.light.room = Some(2);
    let roomless_dyn = point(Domain::Level, false, Vec3::new(4.0, 0.0, 0.0), 10.0);

    let ids = manager.add_model([level_dyn, level_static, fig_dyn, fig_static, roomless_dyn]);
    let [level_dyn_id, level_static_id, fig_dyn_id, fig_static_id, roomless_id] =
        [ids[0], ids[1], ids[2], ids[3], ids[4]];

    let in_room_1 = Body {
        centre: Vec3::ZERO,
        radius: 0.5,
        room: Some(1),
        second_room: None,
    };

    // Hide room 2.
    assert!(manager.sync_room_shown(|room| room != 2));
    assert!(
        !manager.sync_room_shown(|room| room != 2),
        "repeat call reports no change"
    );
    assert!(!manager.light(level_dyn_id).unwrap().shown);
    assert!(!manager.light(fig_dyn_id).unwrap().shown);
    assert!(manager.light(level_static_id).unwrap().shown);
    assert!(manager.light(fig_static_id).unwrap().shown);
    assert!(manager.light(roomless_id).unwrap().shown);

    frame(&mut manager);
    let mut level_state = LightState::default();
    let mut fig_state = LightState::default();
    manager.choose_for_level(&mut level_state, &in_room_1, None, true, false, FRAME);
    manager.choose_for_figure(&mut fig_state, &in_room_1, None, FRAME);

    assert_eq!(
        held(&level_state)[DYNAMIC],
        [roomless_id],
        "hidden room's level dynamic excluded"
    );
    assert_eq!(
        held(&level_state)[STATIC],
        [level_static_id],
        "hidden room's static lamp stays"
    );
    assert!(
        held(&fig_state)[DYNAMIC].is_empty(),
        "hidden room's figure dynamic excluded"
    );
    assert_eq!(
        held(&fig_state)[STATIC],
        [fig_static_id],
        "hidden room's figure static stays"
    );

    // Re-show room 2: its dynamic lights re-enter selection.
    assert!(manager.sync_room_shown(|_| true));
    frame(&mut manager);
    let mut level_state_shown = LightState::default();
    let mut fig_state_shown = LightState::default();
    manager.choose_for_level(&mut level_state_shown, &in_room_1, None, true, false, FRAME);
    manager.choose_for_figure(&mut fig_state_shown, &in_room_1, None, FRAME);

    assert_eq!(held(&level_state_shown)[DYNAMIC], [level_dyn_id, roomless_id]);
    assert_eq!(held(&fig_state_shown)[DYNAMIC], [fig_dyn_id]);
}
