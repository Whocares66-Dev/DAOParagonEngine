//! The frame effects' contract (scratch-tools/pages/frame-effects.md, part 5): what a script, a player or a save can
//! observe of the area, each property asked at the area's boundary. Ramps and fades are to a tolerance; which effect
//! runs, the order and the comparisons are exact.

use super::cut_actions::{CutEffect, CutParameter};
use super::effect_file::{EffectFiles, FloatResource, Program, Runtime};
use super::screen_fade::BlurState;
use super::{FrameEffects, areas::AreaRow, areas::Grade};
use crate::rendering::frame_target::SharedTargets;
use std::sync::Arc;

/// The install's effect files, by name without regard to case.
#[derive(Default)]
struct Files(Vec<Program>);

impl EffectFiles for Files {
    fn load_effect_file(&mut self, name: &str, _: &mut SharedTargets) -> Option<Arc<Program>> {
        self.0
            .iter()
            .find(|p| p.id.eq_ignore_ascii_case(name))
            .map(|p| Arc::new(p.clone()))
    }
}

/// An effect's file: its name, its layer, its floats.
fn file(id: &str, layer: u32, floats: &[(&str, f32)]) -> Program {
    Program {
        id: id.to_owned(),
        layer,
        min_lod: 0,
        available: false,
        floats: floats
            .iter()
            .map(|(name, value)| FloatResource {
                name: (*name).to_owned(),
                value: *value,
            })
            .collect(),
        vectors: Vec::new(),
        runtimes: Vec::new(),
        requires: Vec::new(),
        targets: Vec::new(),
        steps: Vec::new(),
    }
}

fn requiring(mut program: Program, requires: &[&str]) -> Program {
    program.requires = requires.iter().map(|r| (*r).to_owned()).collect();
    program
}

/// The shipped effects these tests use, with the parameters the game's own code names.
fn install() -> Files {
    let mut blur = file(
        "da_blurdesaturate",
        30,
        &[("FadeDirection", 0.0), ("FadeOutStart", 0.0)],
    );
    blur.runtimes.push(("Time".to_owned(), Runtime::EffectTime));
    let mut fade = file("da_colorfade", 40, &[("TimeToFade", 0.0)]);
    fade.runtimes.push(("Time".to_owned(), Runtime::EffectTime));
    Files(vec![
        file("da_distortion", 0, &[]),
        file("da_copybackbuffer", 1, &[]),
        requiring(file("da_bloom", 10, &[("Glow", 1.0)]), &["da_copybackbuffer"]),
        file(
            "da_hsvmatrix",
            20,
            &[
                ("Brightness", 1.0),
                ("Contrast", 1.0),
                ("Hue", 0.0),
                ("Saturation", 1.0),
            ],
        ),
        file("da_fade", 10, &[("Amount", 0.0)]),
        file("da_dof", 5, &[("FocusDistance", 5.0), ("BlurAmount", 1.0)]),
        blur,
        fade,
        file("cut_tint", 5, &[("Strength", 0.0)]),
        file("cut_glow", 5, &[("Strength", 0.0)]),
    ])
}

type Arl<'a> = [(&'a str, &'a [(String, f32)])];

fn values(list: &[(&str, f32)]) -> Vec<(String, f32)> {
    list.iter().map(|(n, v)| ((*n).to_owned(), *v)).collect()
}

/// The game's start: the material's da_distortion, the screen's fade and blur, the dialogue's depth of field.
fn started(files: &mut Files) -> FrameEffects {
    let mut effects = FrameEffects::default();
    effects.load_named_by_material("da_distortion", files);
    effects.create_screen_fade(files);
    effects.make_dialogue_dof(&values(&[("BlurAmount", 2.0)]), files);
    effects
}

/// An area entered: its list made, the creature placed in it, its scene made active.
fn enter(effects: &mut FrameEffects, area: &str, arl: &Arl, row: Option<&AreaRow>, files: &mut Files) {
    effects.load_area(area, arl.iter().copied(), row, files);
    effects.select_for_focus(area);
    effects.set_scene_active(area);
}

fn glow(effects: &FrameEffects, area: &str) -> f32 {
    effects
        .area_effect(area, "da_bloom")
        .and_then(|e| e.float("Glow"))
        .expect("da_bloom's Glow")
}

/// Contract 1 (0x00456E70, 0x00456C10, 0x004600B0): the loaded list, then the current area's, then the screen list, each
/// in its order; an effect runs only where its list is switched on, it is enabled, its detail floor is met, and the
/// option is on or it is available.
#[test]
fn which_effects_draw_and_in_what_order() {
    let mut files = install();
    files.0.push(Program {
        min_lod: 3,
        ..file("da_fine", 15, &[])
    });
    files.0.push(Program {
        available: true,
        ..file("da_always", 25, &[])
    });
    let mut e = started(&mut files);
    let none: &[(String, f32)] = &[];
    let arl = [
        ("da_hsvmatrix", none),
        ("da_bloom", none),
        ("da_fine", none),
        ("da_always", none),
    ];
    enter(&mut e, "area", &arl, None, &mut files);
    e.list_dialogue_dof(true);
    assert_eq!(
        e.running_names(),
        [
            "da_distortion",
            "da_copybackbuffer",
            "da_bloom",
            "da_hsvmatrix",
            "da_always",
            "da_dof"
        ],
        "da_fine's floor of 3 is above the detail level of 2"
    );
    e.apply_changed_options(true, 3);
    assert!(e.running_names().contains(&"da_fine"));
    e.apply_changed_options(false, 3);
    assert_eq!(
        e.running_names(),
        ["da_always"],
        "with the option off, the available effect alone"
    );
    e.apply_changed_options(true, 2);
    e.set_level_effects(false);
    assert_eq!(e.running_names(), ["da_distortion", "da_copybackbuffer", "da_dof"]);
    e.set_level_effects(true);
    e.set_effect_enabled("da_hsvmatrix", false);
    assert!(!e.running_names().contains(&"da_hsvmatrix"));
}

/// Contract 1 (0x00456900, 0x004582B0, 0x00457400): an area's list, sorted once, has equal layers in the reverse of its
/// file's order; the screen list, sorted at each add, flips its equal layers at each add.
#[test]
fn equal_layers_come_out_reversed_at_each_sort() {
    let mut files = install();
    let mut e = started(&mut files);
    let none: &[(String, f32)] = &[];
    enter(
        &mut e,
        "area",
        &[("da_bloom", none), ("da_fade", none)],
        None,
        &mut files,
    );
    assert_eq!(e.running_names()[2..], ["da_fade", "da_bloom"]);
    e.list_dialogue_dof(true);
    let action = |action: usize, effect: &str| CutEffect {
        actor: 1,
        action,
        effect: effect.to_owned(),
        enabled: true,
        ..Default::default()
    };
    e.update_cut_actions(&[action(0, "cut_tint")], &mut files);
    fn screen(e: &FrameEffects) -> Vec<&str> {
        e.running_names()[4..].to_vec()
    }
    assert_eq!(screen(&e), ["cut_tint", "da_dof"]);
    e.update_cut_actions(&[action(0, "cut_tint"), action(1, "cut_glow")], &mut files);
    assert_eq!(screen(&e), ["cut_glow", "da_dof", "cut_tint"]);
}

fn row(curve: &str) -> AreaRow {
    AreaRow {
        curve: curve.to_owned(),
        grade: Grade {
            brightness: Some(1.25),
            contrast: Some(1.5),
            hue: Some(4.0),
            saturation: Some(0.75),
        },
    }
}

/// Contract 2 (0x0067AFD0, 0x00457DF0, 0x0045ED90, 0x0067B1B0, 0x004560D0): an area's list holds, on, an instance of each
/// `.arl` entry a file gives, with the `.arl`'s values unclamped; da_hsvmatrix has the row's four values; while the area
/// is current its curve is the row's, the default where the row names none.
#[test]
fn an_areas_effects_come_from_its_layout_and_its_row() {
    let mut files = install();
    let mut e = started(&mut files);
    let bloom = values(&[("Glow", 99.0), ("glow", 7.0), ("Missing", 1.0)]);
    let matrix = values(&[("Brightness", 3.0), ("Hue", 9.0)]);
    let arl = [
        ("da_bloom", bloom.as_slice()),
        ("da_unshipped", bloom.as_slice()),
        ("da_hsvmatrix", matrix.as_slice()),
    ];
    e.load_area("area", arl.iter().copied(), Some(&row("cc_area")), &mut files);
    assert_eq!(e.curve(), None, "nothing is current before the scene is made active");
    e.set_scene_active("area");
    assert_eq!(e.running_names()[2..], ["da_bloom", "da_hsvmatrix"]);
    assert_eq!(glow(&e, "area"), 99.0, "named exactly, set unclamped");
    let m = e.area_effect("area", "da_hsvmatrix").expect("matrix");
    let grade = ["Brightness", "Contrast", "Hue", "Saturation"].map(|n| m.float(n).expect("float"));
    assert_eq!(grade, [1.25, 1.5, 4.0, 0.75], "the row's values over the layout's");
    assert_eq!(e.curve(), Some("cc_area"));
    e.load_area("plain", arl.iter().copied(), Some(&row("")), &mut files);
    e.set_scene_active("plain");
    assert_eq!(e.curve(), None, "an empty curve name: the default");
    e.load_area("unlisted", arl.iter().copied(), None, &mut files);
    e.set_scene_active("unlisted");
    assert_eq!(e.curve(), None, "no row: the default");
    let m = e.area_effect("unlisted", "da_hsvmatrix").expect("matrix");
    assert_eq!(m.float("Brightness"), Some(3.0), "no row: the layout's values stand");
}

/// Contract 3 (0x0067E350, 0x00456EE0, 0x0045EDC0, 0x0045F080): the creature placed in an area whose list is not
/// current while another is: each of its floats differing from the namesake's reads the old value at first and its own
/// after 2 s of frames in which it runs.
#[test]
fn arriving_in_another_area_eases_from_the_last() {
    let mut files = install();
    let mut e = started(&mut files);
    let low = values(&[("Glow", 1.0)]);
    let high = values(&[("Glow", 3.0)]);
    enter(&mut e, "left", &[("da_bloom", low.as_slice())], None, &mut files);
    e.load_area("arrived", [("da_bloom", high.as_slice())], None, &mut files);
    e.select_for_focus("arrived");
    assert_eq!(e.current_area(), Some("arrived"));
    assert_eq!(glow(&e, "arrived"), 1.0, "the old value at first");
    e.set_level_effects(false);
    e.begin_frame(5.0, false);
    assert_eq!(glow(&e, "arrived"), 1.0, "no frame of its own: the ramp stands");
    e.set_level_effects(true);
    e.begin_frame(1.0, true);
    assert!((glow(&e, "arrived") - 2.0).abs() < 1e-5, "linear, through a pause");
    e.begin_frame(1.0, false);
    assert!((glow(&e, "arrived") - 3.0).abs() < 1e-5);
    let bloom = e.area_effect("arrived", "da_bloom").expect("bloom");
    assert!(bloom.ramp("Glow").is_none(), "ended at 2 s");
}

/// Contract 3 (0x0067B1B0, 0x00456EE0's null test): no list current (the area left destroyed, a game loaded), or a list
/// made current by its scene's activation, eases nothing.
#[test]
fn nothing_else_eases() {
    let mut files = install();
    let mut e = started(&mut files);
    let low = values(&[("Glow", 1.0)]);
    let high = values(&[("Glow", 3.0)]);
    enter(&mut e, "left", &[("da_bloom", low.as_slice())], None, &mut files);
    e.destroy_area("left");
    enter(&mut e, "arrived", &[("da_bloom", high.as_slice())], None, &mut files);
    assert_eq!(
        glow(&e, "arrived"),
        3.0,
        "the area left destroyed: nothing current to ease from"
    );
    enter(&mut e, "stage", &[("da_bloom", low.as_slice())], None, &mut files);
    e.set_scene_active("arrived");
    let bloom = e.area_effect("arrived", "da_bloom").expect("bloom");
    assert_eq!((bloom.float("Glow"), bloom.ramp("Glow")), (Some(3.0), None));
}

/// Contract 4 (0x00651880, 0x006519B0, 0x0045FA10, 0x0045F310, 0x0045FAE0): a script reaches the current area's list
/// alone; a value set as given, a ramp stopped; a miss is silent; switching an effect switches its requirements; what a
/// script set stays on that area's list while the area lives, through another area made current and back.
#[test]
fn scripts_reach_the_current_areas_effects_only() {
    let mut files = install();
    let mut e = started(&mut files);
    let low = values(&[("Glow", 1.0)]);
    let high = values(&[("Glow", 3.0)]);
    enter(&mut e, "left", &[("da_bloom", low.as_slice())], None, &mut files);
    e.load_area("area", [("da_bloom", high.as_slice())], None, &mut files);
    e.select_for_focus("area");
    e.set_effect_resource("DA_BLOOM", "Glow", -50.0);
    assert_eq!(glow(&e, "area"), -50.0, "found in any case, set unclamped");
    assert!(e.area_effect("area", "da_bloom").and_then(|b| b.ramp("Glow")).is_none());
    assert_eq!(glow(&e, "left"), 1.0, "not current: not reached");
    e.set_effect_resource("da_bloom", "glow", 9.0);
    e.set_effect_resource("da_nothing", "Glow", 9.0);
    assert_eq!(
        glow(&e, "area"),
        -50.0,
        "the resource is named exactly; a miss is silent"
    );
    e.set_effect_enabled("da_dof", false);
    e.set_effect_enabled("da_distortion", false);
    assert!(
        e.dialogue_dof().is_some_and(|d| d.enabled()),
        "the screen's effects cannot be named"
    );
    assert!(e.running_names().contains(&"da_distortion"), "nor the loaded list's");
    // da_bloom requires da_copybackbuffer; the left area's da_bloom requires it too and is on.
    e.set_effect_enabled("da_bloom", false);
    assert!(
        e.running_names().contains(&"da_copybackbuffer"),
        "another enabled dependent keeps it"
    );
    e.destroy_area("left");
    e.set_scene_active("area");
    e.set_effect_enabled("da_bloom", true);
    e.set_effect_enabled("da_bloom", false);
    assert!(
        !e.running_names().contains(&"da_copybackbuffer"),
        "released with its last dependent"
    );
    e.set_effect_enabled("da_bloom", true);
    assert!(
        e.running_names().contains(&"da_copybackbuffer"),
        "switched on with its dependent"
    );
    let none: &[(String, f32)] = &[];
    e.load_area("stage", [("da_hsvmatrix", none)], None, &mut files);
    e.set_scene_active("stage");
    e.select_for_focus("stage");
    e.set_scene_active("area");
    assert_eq!(glow(&e, "area"), -50.0, "kept through the stage and back");
}

/// Contract 5 (0x0045EEE0, 0x0045F4B0, 0x0052AE80, 0x004600B0, 0x0045FA10): an effect that runs moves its effect time by
/// the frame's real seconds, through a pause; switched on, its time is 0; in a frame it does not run, it stands.
#[test]
fn the_clocks_move_only_while_an_effect_runs() {
    let mut files = install();
    let mut e = started(&mut files);
    let none: &[(String, f32)] = &[];
    enter(&mut e, "area", &[("da_bloom", none)], None, &mut files);
    e.begin_frame(0.5, true);
    e.begin_frame(0.25, false);
    let time = |e: &FrameEffects| e.area_effect("area", "da_bloom").expect("bloom").time();
    assert!((time(&e) - 0.75).abs() < 1e-6);
    assert!(
        (e.application_time() - 0.25).abs() < 1e-6,
        "the application time holds through the pause"
    );
    e.set_effect_enabled("da_bloom", false);
    e.begin_frame(1.0, false);
    assert!((time(&e) - 0.75).abs() < 1e-6, "off: it stands");
    e.set_effect_enabled("da_bloom", true);
    assert_eq!(time(&e), 0.0, "switched on: from 0");
    e.apply_changed_options(false, 2);
    e.begin_frame(1.0, false);
    assert_eq!(time(&e), 0.0, "the option off: it stands");
}

/// Contract 6 (0x0064C420, 0x0060B1A0, 0x00717090): the blur behind the book.
#[test]
fn the_blur_behind_the_book() {
    let mut files = install();
    let mut e = started(&mut files);
    let blur = |e: &FrameEffects| {
        let b = e.blur().expect("blur");
        (b.enabled(), b.float("FadeDirection"), b.float("FadeOutStart"), b.time())
    };
    assert_eq!(e.blur_state(), BlurState::Off);
    e.follow_book(true, true);
    assert_eq!(
        (e.blur_state(), blur(&e)),
        (BlurState::In, (true, Some(0.0), Some(0.0), 0.0))
    );
    e.begin_frame(0.5, false);
    e.follow_book(false, true);
    assert_eq!(e.blur_state(), BlurState::Out);
    assert_eq!(
        blur(&e),
        (true, Some(1.0), Some(0.5), 0.5),
        "out from the time now, still on"
    );
    e.begin_frame(0.25, false);
    e.follow_book(true, true);
    assert_eq!(
        blur(&e),
        (true, Some(0.0), Some(0.5), 0.75),
        "in again, its time not restarted"
    );
    e.follow_book(false, true);
    e.follow_book(false, false);
    assert_eq!(e.blur_state(), BlurState::Off);
    assert!(!blur(&e).0, "off at the back's close");
}

/// Contract 7 (0x0068FA70, 0x0068E250, 0x006910D0): the dialogue's da_dof has the values of the first row whose
/// FocusDistance is negative, in the columns the parameters' table names; it is listed on a line with no cut only; it
/// never fades.
#[test]
fn a_conversations_depth_of_field() {
    let rows: [&[(&str, f32)]; 3] = [
        &[("FocusDistance", 2.0), ("BlurAmount", 9.0)],
        &[("FocusDistance", -1.0), ("BlurAmount", 3.0)],
        &[("FocusDistance", -2.0), ("BlurAmount", 4.0)],
    ];
    let value = |row: usize, column: &str| rows[row].iter().find(|(n, _)| *n == column).map(|(_, v)| *v);
    let given = super::dialogue_dof::dialogue_dof_values(rows.len(), value, ["BlurAmount".to_owned()]);
    assert_eq!(given, values(&[("BlurAmount", 3.0)]));
    let mut files = install();
    let mut e = FrameEffects::default();
    e.make_dialogue_dof(&given, &mut files);
    assert!(!e.running_names().contains(&"da_dof"), "made in no list");
    e.list_dialogue_dof(true);
    e.begin_frame(0.5, false);
    assert!(e.running_names().contains(&"da_dof"));
    e.list_dialogue_dof(false);
    assert!(!e.running_names().contains(&"da_dof"), "a line with a cut");
    e.list_dialogue_dof(true);
    let dof = e.dialogue_dof().expect("dof");
    assert_eq!((dof.float("BlurAmount"), dof.ramp("BlurAmount")), (Some(3.0), None));
    assert_eq!(dof.time(), 0.5, "the same effect from line to line");
}

/// Contract 8 (0x007D4500, 0x007D4800, 0x007E1910, 0x007E10A0): a live action's own instance is listed from its first
/// update to its last, on only while its actor is the master or the camera's, its floats its curves or values, its
/// `Time` the local time; a cut that switches the level effects off holds the area list's times.
#[test]
fn a_cuts_effects() {
    let mut files = install();
    let mut e = started(&mut files);
    let none: &[(String, f32)] = &[];
    enter(&mut e, "area", &[("da_bloom", none)], None, &mut files);
    let mut action = CutEffect {
        actor: 2,
        action: 0,
        effect: "cut_tint".to_owned(),
        enabled: true,
        time: 0.25,
        parameters: vec![CutParameter {
            name: "Strength".to_owned(),
            value: 0.5,
            curve: Some(1),
            element: None,
        }],
        curves: vec![0.0, 0.8],
    };
    e.update_cut_actions(std::slice::from_ref(&action), &mut files);
    assert!(e.running_names().contains(&"cut_tint"));
    action.enabled = false;
    e.update_cut_actions(std::slice::from_ref(&action), &mut files);
    assert!(
        !e.running_names().contains(&"cut_tint"),
        "its actor neither master nor camera"
    );
    e.update_cut_actions(&[], &mut files);
    assert!(!e.running_names().contains(&"cut_tint"));
    e.set_level_effects(false);
    e.begin_frame(1.0, false);
    assert_eq!(
        e.area_effect("area", "da_bloom").expect("bloom").time(),
        0.0,
        "held for the cut"
    );
    e.set_level_effects(true);
    assert!(e.running_names().contains(&"da_bloom"), "the teardown's 1");
}

/// Contract 8's values: the float at its curve, `Time` the local time.
#[test]
fn a_cut_actions_values_follow_its_curves() {
    let mut files = install();
    let mut tint = file("cut_tint", 5, &[("Strength", 0.0), ("Time", 0.0)]);
    tint.floats.push(FloatResource {
        name: "Base".to_owned(),
        value: 0.0,
    });
    files.0.retain(|p| p.id != "cut_tint");
    files.0.push(tint);
    let mut e = FrameEffects::default();
    let action = CutEffect {
        actor: 2,
        action: 0,
        effect: "cut_tint".to_owned(),
        enabled: true,
        time: 0.25,
        parameters: vec![
            CutParameter {
                name: "Strength".to_owned(),
                value: 0.5,
                curve: Some(1),
                element: None,
            },
            CutParameter {
                name: "Base".to_owned(),
                value: 0.5,
                curve: None,
                element: None,
            },
        ],
        curves: vec![0.0, 0.8],
    };
    e.update_cut_actions(std::slice::from_ref(&action), &mut files);
    let effect = e.screen_effect("cut_tint").expect("listed");
    assert_eq!(effect.float("Strength"), Some(0.8));
    assert_eq!(effect.float("Base"), Some(0.5));
    assert_eq!(effect.float("Time"), Some(0.25));
}

/// Contract 9 (no save function reads or writes the area's state): a module unloaded for a load drops every area's
/// list, so what scripts set is gone and the areas made again read their files; the game's own effects go on.
#[test]
fn a_save_keeps_nothing() {
    let mut files = install();
    let mut world = crate::world::World::default();
    *world.frame_effects_mut() = started(&mut files);
    let high = values(&[("Glow", 3.0)]);
    enter(
        world.frame_effects_mut(),
        "area",
        &[("da_bloom", high.as_slice())],
        None,
        &mut files,
    );
    world.frame_effects_mut().set_effect_resource("da_bloom", "Glow", 8.0);
    world.unload_module(crate::world::World::default());
    let e = world.frame_effects_mut();
    assert!(!e.has_area("area") && e.current_area().is_none());
    assert!(
        e.blur().is_some() && e.dialogue_dof().is_some(),
        "the application's effects stay"
    );
    enter(e, "area", &[("da_bloom", high.as_slice())], None, &mut files);
    assert_eq!(glow(e, "area"), 3.0);
}

/// Contract 10 (0x005273B0, 0x005274C0, 0x0068FE40, 0x00692980): on a window wider than 16:9 the dialogue or cutscene
/// mode gives the camera and the interface the centred rectangle `trunc(height * 16 / 9)` wide; leaving gives the whole
/// window back; a window at 16:9 is never changed.
#[test]
fn the_pillarbox() {
    use crate::app::pillarbox::Pillarbox;
    let mut p = Pillarbox::default();
    p.step(true, (2560, 1080));
    let camera = p.camera.as_ref().expect("boxed");
    assert_eq!((camera.x, camera.width, camera.height), (320, 1920, 1080));
    assert_eq!(p.interface((2560, 1080)), (320, (1920, 1080)));
    p.step(false, (2560, 1080));
    assert!(p.camera.is_none());
    assert_eq!(p.interface((2560, 1080)), (0, (2560, 1080)));
    p.step(true, (1920, 1080));
    assert!(p.camera.is_none(), "16:9 is never boxed");
}
