use super::markers::{CAMERA_RANGE, PLACEABLE_RANGE};
use super::messages::{AMBIENT_DURATION, HIT_SECONDS, MESSAGE_EXTRA, MESSAGES_PER_OWNER, WHITE};
use super::scene::{ABOVE, SIGHT_MASK};
use super::*;
use crate::game::cast::SubActionProgress;
use crate::gui::floaty_stats::{ARROW_OTHER, ARROW_PARTY, distance_scale, near_alpha};
use crate::gui::tree::Tree;
use crate::gui::{FloatyRequest, GameMode};
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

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
    fn stats_if_changed(&self, _owner: u32, sent: [i32; 4]) -> Option<Stats> {
        Stats {
            flags: 3,
            name: "Genlock".into(),
            current: 40,
            total: 50,
            rank: 2,
        }
        .if_changed(sent)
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

/// A scene as [`Still`]'s but for what a test sets: the owners' stats, the arrow they point (none: not a creature),
/// the sub-action progress (none: the owner is gone) and whether there is a camera.
struct Scripted {
    still: Still,
    camera: bool,
    stats: std::cell::RefCell<Stats>,
    arrow: std::cell::Cell<Option<(i32, bool, (i32, i32))>>,
    progress: std::cell::Cell<Option<SubActionProgress>>,
}

impl Scripted {
    fn new(shows: bool) -> Self {
        let still = Still { shows };
        Self {
            camera: true,
            stats: std::cell::RefCell::new(still.stats_if_changed(0, [0; 4]).unwrap()),
            arrow: std::cell::Cell::new(still.arrow(0)),
            progress: std::cell::Cell::new(still.progress(0)),
            still,
        }
    }
    /// Owners with the stats of a plate the tests change.
    fn plate(shows: bool) -> Self {
        let scene = Self::new(shows);
        *scene.stats.borrow_mut() = Stats {
            flags: 1,
            name: "Ser Gilmore".into(),
            current: 30,
            total: 60,
            rank: 1,
        };
        scene
    }
    /// Owners whose arrow is `reply`.
    fn pointing(reply: Option<(i32, bool, (i32, i32))>) -> Self {
        let scene = Self::new(true);
        scene.arrow.set(reply);
        scene
    }
    /// Owners with no arrow and `progress`.
    fn bar(shows: bool, progress: Option<SubActionProgress>) -> Self {
        let scene = Self::new(shows);
        scene.arrow.set(None);
        scene.progress.set(progress);
        scene
    }
    /// No camera: every place without a stage position.
    fn blind() -> Self {
        Self {
            camera: false,
            ..Self::new(true)
        }
    }
    fn set_stats(&self, f: impl FnOnce(&mut Stats)) {
        f(&mut self.stats.borrow_mut());
    }
    fn set_arrow(&self, reply: Option<(i32, bool, (i32, i32))>) {
        self.arrow.set(reply);
    }
}

impl Scene for Scripted {
    fn place(&self, owner: u32) -> Option<Vec3> {
        self.still.place(owner)
    }
    fn world_to_stage(&self, at: Vec3) -> Option<(f32, f32, bool)> {
        if self.camera {
            self.still.world_to_stage(at)
        } else {
            None
        }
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
    fn stats_if_changed(&self, _owner: u32, sent: [i32; 4]) -> Option<Stats> {
        self.stats.borrow().clone().if_changed(sent)
    }
    fn arrow(&self, _owner: u32) -> Option<(i32, bool, (i32, i32))> {
        self.arrow.get()
    }
    fn progress(&self, _owner: u32) -> Option<SubActionProgress> {
        self.progress.get()
    }
}

/// A stats plate for owner 4, past the frame it was made in; its id.
fn plate(layer: &mut FloatyLayer, scene: &Scripted) -> u32 {
    layer.set_stats_floaty(4, true);
    layer.pass(0.1, scene);
    layer.stats[&4]
}

/// 0x00765041-0x0076506F: sent at the first update (the stored flags start at 0), then only when the flags, the
/// current or total health or the rank differ from the last sent; never for the name alone.
#[test]
fn stats_floaty_update_0x00764e40_sent_only_when_a_number_changes() {
    let mut layer = FloatyLayer::default();
    let scene = Scripted::plate(true);
    let id = plate(&mut layer, &scene);
    assert_eq!(layer.pass(0.1, &scene).stats_ids, [id], "the first update sends");
    assert!(layer.pass(0.1, &scene).stats_ids.is_empty(), "nothing changed");
    scene.set_stats(|s| s.name = "Duncan".into());
    assert!(layer.pass(0.1, &scene).stats_ids.is_empty(), "the name alone");
    let changes: [fn(&mut Stats); 4] = [|s| s.flags = 3, |s| s.current = 29, |s| s.total = 61, |s| s.rank = 2];
    for change in changes {
        scene.set_stats(change);
        assert_eq!(layer.pass(0.1, &scene).stats_ids, [id]);
        assert!(layer.pass(0.1, &scene).stats_ids.is_empty(), "stored once sent");
    }
    scene.set_stats(|s| s.rank = 1);
    assert_eq!(
        layer.pass(0.1, &scene).stats_ids,
        [id],
        "back to an older value is a change"
    );
}

/// 0x0076507B-0x007650DB: a send fills the six lists in step: the id, the flags, the name, the healths, the rank.
///
/// 0x00764E81-0x00764E9B: the name is read at each update, so a send carries the name as it is now, even one
/// changed while nothing was sent.
#[test]
fn stats_floaty_update_0x00764e40_a_send_fills_the_six_lists_in_step() {
    {
        let mut layer = FloatyLayer::default();
        let scene = Scripted::plate(true);
        let id = plate(&mut layer, &scene);
        let b = layer.pass(0.1, &scene);
        assert_eq!(b.stats_ids, [id]);
        assert_eq!(b.stats_flags, [1]);
        assert_eq!(b.stats_names, ["Ser Gilmore"]);
        assert_eq!(b.stats_current, [30]);
        assert_eq!(b.stats_total, [60]);
        assert_eq!(b.stats_ranks, [1]);
    }
    {
        let mut layer = FloatyLayer::default();
        let scene = Scripted::plate(true);
        plate(&mut layer, &scene);
        layer.pass(0.1, &scene);
        scene.set_stats(|s| s.name = "Duncan".into());
        layer.pass(0.1, &scene);
        scene.set_stats(|s| s.current = 10);
        assert_eq!(layer.pass(0.1, &scene).stats_names, ["Duncan"]);
    }
}

/// 0x00764E7C: the stats are sent after the base update whether or not the plate shows: a hidden plate whose
/// numbers change still sends them, and stays hidden.
#[test]
fn stats_floaty_update_0x00764e40_a_hidden_plate_still_sends() {
    let mut layer = FloatyLayer::default();
    let scene = Scripted::plate(false);
    let id = plate(&mut layer, &scene);
    let b = layer.pass(0.1, &scene);
    assert_eq!(b.stats_ids, [id]);
    assert!(b.show_ids.is_empty());
    scene.set_stats(|s| s.current = 5);
    let b = layer.pass(0.1, &scene);
    assert_eq!(b.stats_current, [5]);
    assert!(b.show_ids.is_empty());
}

/// 0x00764A55-0x00764A62: a new plate's last-sent flags, healths and rank (+0x50..+0x5C) start at 0, so its first
/// update sends nothing for an owner whose numbers are all 0, and sends for one with any of them not 0.
#[test]
fn stats_floaty_init_0x00764a40_the_last_sent_numbers_start_at_0() {
    let mut layer = FloatyLayer::default();
    let scene = Scripted::plate(true);
    scene.set_stats(|s| {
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
        let scene = Scripted::plate(true);
        scene.set_stats(|s| {
            s.flags = 0;
            s.current = 0;
            s.total = 0;
            s.rank = 0;
        });
        scene.set_stats(change);
        let id = plate(&mut layer, &scene);
        assert_eq!(layer.pass(0.1, &scene).stats_ids, [id], "number {i} not 0: sent");
    }
}

/// 0x00764A95 and `SetMessage` 0x00765195: Init's 4 s never stands, as AddMessageFloaty sets the message straight
/// after (0x0063FB5E): a message of 0.5 s lives 0.5 s and 2 s, so runs out well before 4 s.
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

/// 0x00764C45-0x00764C4C: a new arrow's last place sent starts at (0, 0), so its first update sends nothing for a
/// place of (0, 0), and sends a place with either coordinate not 0.
///
/// `OffscreenIndicatorFloaty::Init` (0x00764C30) and 0x007652F5: an arrow first shown at (0, 0) is shown all the
/// same.
#[test]
fn offscreen_indicator_floaty_init_0x00764c30_the_last_place_sent_starts_at_0_0() {
    let scene = Scripted::pointing(Some((ARROW_PARTY, true, (0, 0))));
    let mut layer = FloatyLayer::default();
    let id = party_arrow(&mut layer, &scene);
    let b = layer.pass(0.1, &scene);
    assert!(b.offscreen_ids.is_empty(), "(0, 0): nothing to send");
    assert_eq!(b.show_ids, [id], "shown all the same");
    for at in [(1, 0), (0, 1)] {
        let scene = Scripted::pointing(Some((ARROW_PARTY, true, at)));
        let mut layer = FloatyLayer::default();
        let id = party_arrow(&mut layer, &scene);
        let b = layer.pass(0.1, &scene);
        assert_eq!(b.offscreen_ids, [id], "{at:?}: sent");
        assert_eq!((b.offscreen_xs[0], b.offscreen_ys[0]), at);
    }
}

/// 0x0063E5B0: a floaty is not placed the frame it is made; then an owner's messages stack from N (the oldest) to 1
/// (the newest), sent with their place, scale and alpha; nothing again until something changes; an expired one goes
/// (hidden, destroyed) and the others' offsets follow.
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

/// 0x00765160-0x00765187: a hit whose owner exists stays at the place it is given (the owner's raised place), not
/// at the owner's place as it is at each update.
///
/// 0x0076515E: a hit with no owner is not pinned, so it follows the owner's place.
///
/// 0x00765134-0x0076518C: only a hit or a critical hit is pinned; every other style ignores the place it is given.
#[test]
fn set_message_0x00765120_pins_only_a_hit_with_an_owner() {
    {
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
    {
        let mut layer = FloatyLayer::default();
        let scene = Still { shows: true };
        let id = layer.add_message_floaty(7, "12", STYLE_HIT, WHITE, 0.0, None).unwrap();
        assert_eq!(layer.floaties[&id].fixed, None);
        layer.pass(0.1, &scene);
        assert_eq!(layer.pass(0.1, &scene).update_values[0], 700.0);
    }
    {
        let mut layer = FloatyLayer::default();
        let at = Some(Vec3::new(5.0, 0.0, 9.0));
        for (owner, style) in [0, STYLE_AMBIENT, STYLE_DESCRIPTION, 7, -1].into_iter().enumerate() {
            let id = layer
                .add_message_floaty(owner as u32 + 1, "a", style, WHITE, 0.5, at)
                .unwrap();
            assert_eq!(layer.floaties[&id].fixed, None, "style {style}");
        }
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
    layer.pass(0.1, &scene);
    layer.pass(1.0e6, &scene);
    assert!(layer.floaties.contains_key(&id));
}

/// 0x00765134, 0x0076518C-0x00765195: every style but 1, 2 and 3 (0, a description, any above, and a negative one,
/// the comparisons being unsigned) lives its duration and 2 s; a hit lives its 1.25 s (0x00765153-0x0076515B) and
/// an ambient line none (0x00765140).
///
/// 0x007651D0-0x007651D9: every style but an ambient line sends the duration it is given, a hit's too.
///
/// 0x00765145-0x0076514B: an ambient line is sent with 2^31 for its duration, not the one it is given.
#[test]
fn set_message_0x00765120_lifetime_and_sent_duration_by_style() {
    const GIVEN: f32 = 1.5;
    // (style, the lifetime made, the duration sent)
    let rows = [
        (0, GIVEN + MESSAGE_EXTRA, GIVEN),
        (STYLE_HIT, HIT_SECONDS, GIVEN),
        (STYLE_CRITICAL, HIT_SECONDS, GIVEN),
        (STYLE_AMBIENT, 0.0, AMBIENT_DURATION),
        (STYLE_DESCRIPTION, GIVEN + MESSAGE_EXTRA, GIVEN),
        (7, GIVEN + MESSAGE_EXTRA, GIVEN),
        (-1, GIVEN + MESSAGE_EXTRA, GIVEN),
    ];
    let mut layer = FloatyLayer::default();
    for (owner, (style, lifetime, _)) in rows.into_iter().enumerate() {
        let id = layer
            .add_message_floaty(owner as u32 + 1, "a", style, WHITE, GIVEN, None)
            .unwrap();
        assert_eq!(layer.floaties[&id].lifetime, lifetime, "style {style}");
    }
    assert_eq!(
        layer.pass(0.1, &Still { shows: true }).message_durations,
        rows.map(|(_, _, sent)| sent)
    );
}

/// 0x00765198-0x007651D9: a message is added to the end of each of the five lists in step: the floaty's own id, the
/// text, the style, the colour, the duration.
///
/// 0x0063FB46-0x0063FB5E: `AddMessageFloaty` sets the message with the text, style, colour and duration passed,
/// queued under its id.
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

/// Whether `AddMessageFloaty` (0x0063FAF0) refuses `owner` a description: what `HasDescriptionFloaty` 0x0063C320
/// says.
fn has_description_floaty(layer: &mut FloatyLayer, owner: u32) -> bool {
    let made = layer.add_message_floaty(owner, "d", STYLE_DESCRIPTION, WHITE, 0.5, None);
    if let Some(id) = made {
        layer.floaties.remove(&id);
    }
    made.is_none()
}

/// 0x0063C388, 0x0063C397: the object's message floaty of the description style is found.
///
/// 0x0063C399: the object's messages of other styles are not a description.
///
/// 0x0063C37A: another object's description does not count.
///
/// 0x0063C384-0x0063C38C: a floaty of the object that is not a message (IsKind 2 fails) does not count, whatever
/// its style.
///
/// 0x0063C329-0x0063C336: a layer with no floaties has no description.
///
/// 0x0063C3A8-0x0063C3C7: every floaty is walked, so a description after others' floaties is found.
#[test]
fn has_description_floaty_0x0063c320_finds_the_objects_description_only() {
    // (case, the messages made as (owner, style), the owner asked about, whether it has a description)
    let rows: [(&str, &[(u32, i32)], u32, bool); 6] = [
        ("its own description", &[(1, STYLE_DESCRIPTION)], 1, true),
        (
            "messages of other styles",
            &[(1, 0), (1, STYLE_HIT), (1, STYLE_CRITICAL), (1, STYLE_AMBIENT)],
            1,
            false,
        ),
        ("another object's description", &[(2, STYLE_DESCRIPTION)], 1, false),
        ("the other object's own", &[(2, STYLE_DESCRIPTION)], 2, true),
        ("an empty layer", &[], 1, false),
        (
            "every floaty walked",
            &[
                (2, STYLE_DESCRIPTION),
                (3, STYLE_DESCRIPTION),
                (4, STYLE_DESCRIPTION),
                (5, STYLE_DESCRIPTION),
                (1, 0),
                (1, STYLE_DESCRIPTION),
                (6, 0),
            ],
            1,
            true,
        ),
    ];
    for (name, messages, owner, want) in rows {
        let mut layer = FloatyLayer::default();
        for &(of, style) in messages {
            layer.add_message_floaty(of, "a", style, WHITE, 0.5, None).unwrap();
        }
        assert_eq!(has_description_floaty(&mut layer, owner), want, "{name}");
        if messages.is_empty() {
            assert!(layer.floaties.is_empty(), "{name}: asking leaves it empty");
        }
    }
    // A floaty that is no message, whatever its style.
    let mut layer = FloatyLayer::default();
    layer.show_floaty_icon(1, "PlotGiver");
    let icon = layer.find(1, Kind::Icon).unwrap();
    layer.floaties.get_mut(&icon).unwrap().style = STYLE_DESCRIPTION;
    assert!(!has_description_floaty(&mut layer, 1));
}

const KINDS: [Kind; 5] = [Kind::Stats, Kind::Message, Kind::Icon, Kind::ActionBar, Kind::Offscreen];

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

/// Makes one floaty of a kind for an owner as the engine's own callers do: the layer's call, and the id it made.
type Make = fn(&mut FloatyLayer) -> u32;

/// One floaty of each kind, as (kind, number, owner, make): the number is the kind's (+0x28, `IsKind`'s).
fn each_kind() -> [(Kind, i32, u32, Make); 5] {
    [
        (Kind::Stats, 1, 4, |l| {
            l.set_stats_floaty(4, true);
            l.stats[&4]
        }),
        (Kind::Message, 2, 4, |l| {
            l.add_message_floaty(4, "Hm.", 0, WHITE, 10.0, None).unwrap()
        }),
        (Kind::Icon, 3, 4, |l| {
            l.show_floaty_icon(4, "PlotGiver");
            l.find(4, Kind::Icon).unwrap()
        }),
        (Kind::ActionBar, 4, 7, |l| {
            l.ensure_bar(7);
            l.bars[&7]
        }),
        (Kind::Offscreen, 5, 5, |l| {
            l.set_offscreen_indicator_floaty(5, true);
            l.find(5, Kind::Offscreen).unwrap()
        }),
    ]
}

/// `AddFloaty`'s `Init(1, owner, id)` (announce set) of each kind queues its create once, with its id and the
/// kind's symbol, the kind less one: stats 0x00764A60-0x00764A69, message 0x00764A9B-0x00764AA5, icon
/// 0x00764AC5-0x00764ACC, action bar 0x00764B05-0x00764B09, arrow 0x00764C47-0x00764C54. The jump table at
/// 0x0063E50C makes kinds 1 to 5 each its own floaty, each created in the movie as its own symbol; the debug text's
/// symbol 5 (0x00764C7A), its kind 6 (0x0063E4A8, 0x0063E505, 0x007646E2-0x007646E7), is none of these.
#[test]
fn floaty_init_queues_its_create_with_the_kinds_symbol() {
    let mut ids = Vec::new();
    let mut layer = FloatyLayer::default();
    for (kind, number, _, make) in each_kind() {
        ids.push(make(&mut layer));
        assert_eq!(
            layer.floaties[ids.last().unwrap()].kind,
            kind,
            "{kind:?}: the floaty carries its kind"
        );
        assert_eq!(kind as i32, number, "{kind:?}");
        assert_eq!(kind.symbol(), number - 1, "{kind:?}");
    }
    let b = layer.pass(0.1, &Still { shows: true });
    assert_eq!(b.create_ids, ids);
    assert_eq!(b.create_symbols, [0, 1, 2, 3, 4]);
    assert!(!b.create_symbols.contains(&5), "symbol 5 is the debug text's alone");
    assert!(
        layer.pass(0.1, &Still { shows: true }).create_ids.is_empty(),
        "queued once"
    );
}

/// `Floaty::Init` (0x00764580, called by each kind's Init: 0x00764A50, 0x00764A90, 0x00764AC0, 0x00764AF0,
/// 0x00764C40): a floaty has the owner it was given, is not shown until its own update shows it, and, but for a
/// message (which `SetMessage` gives a lifetime), never runs out.
#[test]
fn floaty_init_starts_as_a_base_floaty_of_every_kind() {
    for (kind, _, owner, make) in each_kind() {
        let mut layer = FloatyLayer::default();
        let scene = Still { shows: true };
        let id = make(&mut layer);
        assert_eq!(layer.floaties[&id].owner, owner, "{kind:?}");
        assert!(
            layer.pass(0.1, &scene).show_ids.is_empty(),
            "{kind:?}: not shown the frame it is made"
        );
        assert_eq!(layer.pass(0.1, &scene).show_ids, [id], "{kind:?}: shown by its update");
        if kind != Kind::Message {
            for _ in 0..5 {
                assert!(
                    layer.pass(1000.0, &scene).destroy_ids.is_empty(),
                    "{kind:?}: never runs out"
                );
            }
            assert!(layer.floaties.contains_key(&id), "{kind:?}");
        }
    }
}

/// `IsKind` (stats 0x007645D2-0x007645D7, message 0x007645F2-0x007645F7, icon 0x00764622-0x00764627, action bar
/// 0x00764642-0x00764647, arrow 0x00764662-0x00764667): a floaty is of its kind, and a lookup by that kind finds
/// it, and of no other: no lookup by another kind finds it, it counts as none of the owner's messages (but a
/// message), and a damage signal does not take it for the owner's arrow (but an arrow, which it takes rather than
/// making another).
#[test]
fn a_floaty_is_of_its_kind_and_no_other() {
    for (kind, _, owner, make) in each_kind() {
        let mut layer = FloatyLayer::default();
        let id = make(&mut layer);
        assert_eq!(layer.floaties[&id].kind, kind);
        for other in each_kind().map(|k| k.0) {
            assert_eq!(
                layer.find(owner, other),
                (other == kind).then_some(id),
                "{kind:?} as {other:?}"
            );
        }
        let lifetime = layer.floaties[&id].lifetime;
        if kind != Kind::Message {
            messages(&mut layer, owner, MESSAGES_PER_OWNER);
            assert!(
                layer.add_message_floaty(owner, "x", 0, WHITE, 0.5, None).is_none(),
                "{kind:?}"
            );
        }
        layer.signal_damage(owner, true);
        if kind == Kind::Offscreen {
            assert_eq!(layer.find(owner, Kind::Offscreen), Some(id));
            assert_eq!(layer.floaties.values().filter(|f| f.kind == Kind::Offscreen).count(), 1);
        } else {
            assert_ne!(layer.find(owner, Kind::Offscreen).unwrap(), id, "{kind:?}");
            assert_eq!(layer.floaties[&id].lifetime, lifetime, "{kind:?}: not signalled");
        }
    }
}

/// 0x0063E547-0x0063E54A, 0x0063E5A5: an owner whose id is OBJECT_INVALID gets 0 and no floaty, no create queued.
///
/// 0x0063E550 is past the owner check: a refused owner leaves the counter as it was.
///
/// `AddMessageFloaty` (0x0063FAF0) and `ShowFloatyIcon` (0x0063FCF0, its find at 0x0063FE11) on AddFloaty's 0: no
/// message is set and no floaty is named for an invalid owner, nothing queued, no id spent.
#[test]
fn add_floaty_0x0063e530_an_invalid_owner_gets_none_and_0() {
    {
        let mut layer = FloatyLayer::default();
        for kind in KINDS {
            assert_eq!(layer.add_floaty(crate::scripting::value::OBJECT_INVALID, kind), 0);
        }
        assert!(layer.floaties.is_empty());
        assert!(layer.batch.is_empty());
    }
    {
        let mut layer = FloatyLayer::default();
        assert_eq!(layer.add_floaty(1, Kind::Icon), 1);
        layer.add_floaty(crate::scripting::value::OBJECT_INVALID, Kind::Icon);
        layer.add_floaty(crate::scripting::value::OBJECT_INVALID, Kind::Stats);
        assert_eq!(layer.add_floaty(2, Kind::Icon), 2);
    }
    {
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
}

/// 0x0063E550, 0x0063E566: ids come from one pre-incremented counter, the first 1, each one above the last, never
/// reused once a floaty goes.
///
/// 0x0063E571, 0x0063E578-0x0063E591: the floaty is filed under the id given back, carrying its owner and kind.
///
/// 0x0063E570-0x0063E576: `Init(1, owner, id)` queues the create with the id and the kind's symbol, the kind less
/// one.
#[test]
fn add_floaty_0x0063e530_files_each_floaty_under_the_next_id() {
    {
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
    {
        let mut layer = FloatyLayer::default();
        let a = layer.add_floaty(7, Kind::Stats);
        let b = layer.add_floaty(9, Kind::Icon);
        assert_eq!((layer.floaties[&a].owner, layer.floaties[&a].kind), (7, Kind::Stats));
        assert_eq!((layer.floaties[&b].owner, layer.floaties[&b].kind), (9, Kind::Icon));
        assert_eq!(layer.floaties.len(), 2);
    }
    {
        let mut layer = FloatyLayer::default();
        let a = layer.add_floaty(1, Kind::Offscreen);
        let b = layer.add_floaty(1, Kind::Stats);
        assert_eq!(layer.batch.create_ids, [a, b]);
        assert_eq!(layer.batch.create_symbols, [4, 0]);
    }
}

/// 0x007647B0-0x007647B9: the create queued is the floaty's own id (+0x14), the one its kind's data is sent under.
///
/// 0x007647BE-0x007647C8: the symbol given is queued beside the id: each kind's, the kind less one.
///
/// 0x006F1340 (`push_back`) on both lists: the creates of one frame go in the order made, each id at its own
/// symbol's place, after those already queued.
#[test]
fn queue_create_0x007647b0_queues_the_id_and_symbol_in_order() {
    {
        let mut layer = FloatyLayer::default();
        let message = layer.add_message_floaty(3, "Hello", 0, WHITE, 1.0, None).unwrap();
        layer.show_floaty_icon(4, "PlotGiver");
        let b = layer.pass(0.1, &Still { shows: true });
        assert_eq!(b.create_ids[0], message);
        assert_eq!(b.message_ids, [message]);
        assert_eq!(b.create_ids[1..], b.icon_ids[..], "the icon's create is its named id");
    }
    {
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
    {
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
}

/// 0x007647E0: a show marks the floaty shown (+0x18): staying on screen it is not shown again
/// (0x007649B1-0x007649B9: `Floaty::Update` 0x00764820 shows a floaty that should show once), and leaving the
/// screen it is hidden once (its checks of +0x18).
///
/// `OffscreenIndicatorFloaty::Update` (0x00765210) shows through the same mark: an arrow that keeps showing is
/// shown once.
///
/// 0x007647E4-0x007647ED: each show queues the floaty's own id (+0x14), after those already queued, once a show: a
/// floaty hidden and shown again is queued again.
#[test]
fn show_0x007647e0_marks_the_floaty_shown_and_queues_its_id() {
    {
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
    {
        let mut layer = FloatyLayer::default();
        layer.signal_damage(3, false);
        let scene = Still { shows: true };
        let id = layer.pass(0.1, &scene).create_ids[0];
        assert_eq!(layer.pass(0.1, &scene).show_ids, [id]);
        for _ in 0..3 {
            assert!(layer.pass(0.1, &scene).show_ids.is_empty(), "already shown");
        }
    }
    {
        let mut layer = FloatyLayer::default();
        layer.show_floaty_icon(5, "PlotGiver");
        layer.show_floaty_icon(7, "PlotGiver");
        let on = Still { shows: true };
        let made = layer.pass(0.1, &on).create_ids;
        assert_eq!(layer.pass(0.1, &on).show_ids, made, "each its own id, in order");
        layer.pass(0.1, &Still { shows: false });
        assert_eq!(layer.pass(0.1, &on).show_ids, made, "shown again, queued again");
    }
}

/// Gives `owner` `n` plain message floaties (style 0), each made.
fn messages(layer: &mut FloatyLayer, owner: u32, n: usize) {
    for i in 0..n {
        layer
            .add_message_floaty(owner, &i.to_string(), 0, WHITE, 0.5, None)
            .unwrap();
    }
}

/// 0x0063C44C-0x0063C461, through `AddMessageFloaty`'s `CMP EAX, 6` (0x0063FB1F): each of the object's messages
/// counts once, so one short of six still takes a message and six take none.
///
/// 0x0063C44C: another object's messages are not counted.
///
/// 0x0063C45B-0x0063C45F with kind 2 (0x0063FB15): the object's floaties of other kinds are not messages and do not
/// count.
///
/// 0x0063C3F8-0x0063C407: with no floaties the count is 0, and a message is taken.
///
/// 0x0063C46E-0x0063C48D: every floaty is walked, so the object's messages are counted among others' floaties.
#[test]
fn count_floaties_of_kind_0x0063c3f0_counts_the_objects_messages() {
    {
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
    {
        let mut layer = FloatyLayer::default();
        messages(&mut layer, 2, MESSAGES_PER_OWNER);
        assert!(layer.add_message_floaty(2, "x", 0, WHITE, 0.5, None).is_none());
        assert!(layer.add_message_floaty(1, "x", 0, WHITE, 0.5, None).is_some());
    }
    {
        let mut layer = FloatyLayer::default();
        layer.show_floaty_icon(1, "PlotGiver");
        layer.ensure_bar(1);
        messages(&mut layer, 1, MESSAGES_PER_OWNER - 1);
        assert!(layer.add_message_floaty(1, "x", 0, WHITE, 0.5, None).is_some());
        assert!(layer.add_message_floaty(1, "y", 0, WHITE, 0.5, None).is_none());
    }
    {
        let mut layer = FloatyLayer::default();
        assert!(layer.add_message_floaty(1, "x", 0, WHITE, 0.5, None).is_some());
    }
    {
        let mut layer = FloatyLayer::default();
        for i in 0..MESSAGES_PER_OWNER {
            messages(&mut layer, 2, 1);
            layer.show_floaty_icon(3 + i as u32, "PlotGiver");
            messages(&mut layer, 1, 1);
        }
        messages(&mut layer, 4, 1);
        assert!(layer.add_message_floaty(1, "x", 0, WHITE, 0.5, None).is_none());
    }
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

/// 0x0063FB15-0x0063FB22: six of the owner's messages refuse a seventh of any style, a description too; another
/// owner is still given one.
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

/// 0x0063FB24-0x0063FB29, 0x0063FB60: the message made is a message floaty of its owner, filed under the id
/// returned.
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

/// 0x006A52C0, 0x00764B20: a creature's action bar is one floaty for its life, and its movie is told the progress
/// when the frame's update finds it changed, not the frame the floaty is made.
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

fn bar_scene(value: f32, held: bool) -> Scripted {
    Scripted::bar(true, Some(SubActionProgress { kind: 7, value, held }))
}

/// Owner 7's action bar, past the frame it is made (whose pass updates nothing new).
fn made_bar(layer: &mut FloatyLayer) -> u32 {
    layer.ensure_bar(7);
    layer.pass(0.1, &Scripted::bar(true, None));
    layer.bars[&7]
}

/// 0x00764B2F: the base update runs first and whatever follows: the bar is shown and its data sent in one update,
/// and hidden off screen with its data still sent.
#[test]
fn the_base_update_runs_and_the_bar_data_follows_on_or_off_screen() {
    let mut layer = FloatyLayer::default();
    let id = made_bar(&mut layer);
    let on = layer.pass(0.1, &bar_scene(0.25, false));
    assert_eq!(on.show_ids, [id]);
    assert_eq!(on.bars, [(id, 0.25, false)]);
    let off = layer.pass(
        0.1,
        &Scripted::bar(
            false,
            Some(SubActionProgress {
                kind: 7,
                value: 0.5,
                held: false,
            }),
        ),
    );
    assert_eq!(off.hide_ids, [id]);
    assert_eq!(off.bars, [(id, 0.5, false)], "sent though hidden");
}

/// 0x00764B42: an owner that is gone sends nothing and leaves the last sent as it was (Init's -1.0, so a zero
/// progress after it still sends).
#[test]
fn a_gone_owner_sends_nothing_and_is_not_remembered() {
    let mut layer = FloatyLayer::default();
    let id = made_bar(&mut layer);
    let gone = Scripted::bar(true, None);
    assert!(layer.pass(0.1, &gone).bars.is_empty());
    assert!(layer.pass(0.1, &gone).bars.is_empty());
    assert_eq!(layer.pass(0.1, &bar_scene(0.0, false)).bars, [(id, 0.0, false)]);
}

/// 0x00764B5D: while the movie is not there no bar is updated, so nothing is remembered: the first update with it
/// sends what the progress is then, compared with what was last sent before.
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
///
/// 0x00764BA1: the value and the held byte as last sent: no call.
///
/// 0x00764B9E: the held byte alone, changed either way, sends though the value stood.
///
/// 0x00764B9C: a NaN compares unordered, which sends: every update.
///
/// 0x00764C1A, 0x00764C1D: what was read is remembered, so a value back to an earlier one is a change again.
#[test]
fn action_bar_update_0x00764b20_sends_on_a_changed_value_or_held_byte_only() {
    // (case, the progress read at each update as (value, held) and whether that update sends it)
    type Updates = &'static [((f32, bool), bool)];
    let rows: [(&str, Updates); 5] = [
        ("a changed value", &[((0.25, false), true), ((0.5, false), true)]),
        (
            "the value and the held byte as last sent",
            &[((0.25, true), true), ((0.25, true), false), ((0.25, true), false)],
        ),
        (
            "the held byte alone, either way",
            &[((0.25, false), true), ((0.25, true), true), ((0.25, false), true)],
        ),
        (
            "a NaN, every update",
            &[((f32::NAN, false), true), ((f32::NAN, false), true)],
        ),
        (
            "a value back to an earlier one",
            &[
                ((0.25, false), true),
                ((0.5, false), true),
                ((0.5, false), false),
                ((0.25, false), true),
            ],
        ),
    ];
    for (name, updates) in rows {
        let mut layer = FloatyLayer::default();
        let id = made_bar(&mut layer);
        for (i, &((value, held), sends)) in updates.iter().enumerate() {
            let sent = layer.pass(0.1, &bar_scene(value, held)).bars;
            let got: Vec<_> = sent.iter().map(|&(id, v, held)| (id, v.to_bits(), held)).collect();
            let want: Vec<_> = sends.then_some((id, value.to_bits(), held)).into_iter().collect();
            assert_eq!(got, want, "{name}: update {i}");
        }
    }
}

/// 0x00764AF5-0x00764B00: a new bar's last sent is the value -1.0 and the held byte 0, so its first update sends
/// even a zero progress not held, and a held one; only a progress of exactly -1.0 not held is not sent.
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
    // (case, the first progress read as (value, held), whether it is sent)
    let rows = [
        ("zero, not held", (0.0, false), true),
        ("-1.0, held", (-1.0, true), true),
        ("the same as Init's", (-1.0, false), false),
    ];
    for (name, (value, held), sends) in rows {
        let mut layer = FloatyLayer::default();
        let id = made_bar(&mut layer);
        let want: Vec<_> = sends.then_some((id, value, held)).into_iter().collect();
        assert_eq!(layer.pass(0.1, &bar_scene(value, held)).bars, want, "{name}");
    }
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

/// 0x00764C0D: the bar's call is the movie's own, not one of the batch's arrays: a frame with only it sets no array
/// and so no `ProcessBatchUpdates`.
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

/// A party arrow for owner 5 (untimed), past the frame it was made in; its id.
fn party_arrow(layer: &mut FloatyLayer, scene: &Scripted) -> u32 {
    layer.set_offscreen_indicator_floaty(5, true);
    let id = layer.find(5, Kind::Offscreen).unwrap();
    layer.pass(0.1, scene);
    id
}

/// 0x00765218-0x00765245: a lifetime run below 0 marks the arrow expired and ends its update: no show and no send,
/// even for a place that changed.
#[test]
fn offscreen_indicator_floaty_update_0x00765210_an_arrow_running_out_does_nothing_more() {
    let mut layer = FloatyLayer::default();
    let scene = Scripted::pointing(Some((ARROW_OTHER, true, (1, 2))));
    layer.signal_damage(9, true);
    let id = layer.find(9, Kind::Offscreen).unwrap();
    layer.pass(0.1, &scene);
    layer.pass(0.1, &scene);
    scene.set_arrow(Some((ARROW_OTHER, true, (3, 4))));
    let gone = layer.pass(2.0, &scene);
    assert!(gone.offscreen_ids.is_empty());
    assert!(gone.show_ids.is_empty());
    assert_eq!(gone.destroy_ids, [id]);
}

/// 0x00765220: a lifetime at or below 0 is not counted, and the arrow is updated all the same.
#[test]
fn offscreen_indicator_floaty_update_0x00765210_an_untimed_arrow_is_not_counted() {
    for lifetime in [-1.0, 0.0] {
        let mut layer = FloatyLayer::default();
        let scene = Scripted::pointing(Some((ARROW_PARTY, true, (1, 2))));
        let id = party_arrow(&mut layer, &scene);
        layer.floaties.get_mut(&id).unwrap().lifetime = lifetime;
        let b = layer.pass(1.0e6, &scene);
        assert_eq!(layer.floaties[&id].lifetime, lifetime);
        assert!(!layer.floaties[&id].expired);
        assert_eq!(b.offscreen_ids, [id]);
    }
    // 0x0076523B: a lifetime counted down to exactly 0 is not below it: not expired, updated, and never counted
    // again.
    let mut layer = FloatyLayer::default();
    let scene = Scripted::pointing(Some((ARROW_OTHER, true, (1, 2))));
    layer.signal_damage(9, true);
    let id = layer.find(9, Kind::Offscreen).unwrap();
    layer.pass(0.1, &scene);
    let b = layer.pass(2.0, &scene);
    assert_eq!(layer.floaties[&id].lifetime, 0.0);
    assert_eq!(b.offscreen_ids, [id]);
    layer.pass(1.0e6, &scene);
    assert!(layer.floaties.contains_key(&id));
}

/// 0x00765255-0x007652E6 read the party byte, the mode and the tactical view, no visible byte (+0x1AC): a hidden
/// creature's arrow shows by the same rules as a visible one's. An owner outside the controlled creature's area,
/// which the exe would not have, does not show.
#[test]
fn offscreen_indicator_floaty_update_0x00765210_a_hidden_creatures_arrow_still_shows() {
    let (mut h, ids) = host(1);
    let c = ids[0];
    h.w.ask_and_take(GameMode::Combat, true);
    show(&mut h.w, c, false);
    assert!(!h.w.model_state(c).unwrap().scene.shown());
    let (kind, shows, _) = FrameScene(&h).arrow(c).unwrap();
    assert_eq!((kind, shows), (ARROW_OTHER, true));
    h.w.place_mut(c).unwrap().area = 2;
    let (kind, shows, _) = FrameScene(&h).arrow(c).unwrap();
    assert_eq!((kind, shows), (ARROW_OTHER, false));
}

/// 0x00765259: an owner that is not a creature gets nothing: a shown arrow is not hidden and nothing is sent.
#[test]
fn offscreen_indicator_floaty_update_0x00765210_an_owner_not_a_creature_gets_nothing() {
    let mut layer = FloatyLayer::default();
    let scene = Scripted::pointing(Some((ARROW_PARTY, true, (1, 2))));
    let id = party_arrow(&mut layer, &scene);
    layer.pass(0.1, &scene);
    scene.set_arrow(None);
    assert!(layer.pass(0.1, &scene).is_empty());
    assert!(layer.floaties[&id].shown, "left shown");
    // Not even a first show for one never shown.
    layer.set_offscreen_indicator_floaty(6, true);
    layer.pass(0.1, &scene);
    assert!(layer.pass(0.1, &scene).is_empty());
}

/// 0x007652C0-0x007652C8: an arrow that does not show is hidden once if it was shown; one hidden queues nothing.
///
/// 0x007652E8-0x007652F0: an arrow that shows is shown once if it was hidden.
///
/// 0x007652C0-0x007652D3: a hidden arrow neither sends nor stores its place, so shown again it sends only a place
/// that differs from the one last sent.
#[test]
fn offscreen_indicator_floaty_update_0x00765210_shows_hides_and_stores_the_place() {
    {
        let mut layer = FloatyLayer::default();
        let scene = Scripted::pointing(Some((ARROW_PARTY, false, (1, 2))));
        let id = party_arrow(&mut layer, &scene);
        assert!(layer.pass(0.1, &scene).hide_ids.is_empty(), "never shown");
        scene.set_arrow(Some((ARROW_PARTY, true, (1, 2))));
        layer.pass(0.1, &scene);
        scene.set_arrow(Some((ARROW_PARTY, false, (1, 2))));
        let b = layer.pass(0.1, &scene);
        assert_eq!(b.hide_ids, [id]);
        assert!(b.offscreen_ids.is_empty());
        assert!(layer.pass(0.1, &scene).hide_ids.is_empty());
    }
    {
        let mut layer = FloatyLayer::default();
        let scene = Scripted::pointing(Some((ARROW_PARTY, true, (1, 2))));
        let id = party_arrow(&mut layer, &scene);
        assert_eq!(layer.pass(0.1, &scene).show_ids, [id]);
        assert!(layer.pass(0.1, &scene).show_ids.is_empty());
    }
    {
        let mut layer = FloatyLayer::default();
        let scene = Scripted::pointing(Some((ARROW_PARTY, true, (1, 2))));
        let id = party_arrow(&mut layer, &scene);
        layer.pass(0.1, &scene);
        scene.set_arrow(Some((ARROW_PARTY, false, (3, 4))));
        assert!(layer.pass(0.1, &scene).offscreen_ids.is_empty());
        scene.set_arrow(Some((ARROW_PARTY, true, (1, 2))));
        let back = layer.pass(0.1, &scene);
        assert_eq!(back.show_ids, [id]);
        assert!(back.offscreen_ids.is_empty(), "the place last sent");
        scene.set_arrow(Some((ARROW_PARTY, false, (1, 2))));
        layer.pass(0.1, &scene);
        scene.set_arrow(Some((ARROW_PARTY, true, (3, 4))));
        assert_eq!(layer.pass(0.1, &scene).offscreen_ids, [id]);
    }
}

/// 0x007652F5-0x0076530A: a showing arrow sends only when x or y differs from the last place sent; a new type alone
/// sends nothing.
#[test]
fn offscreen_indicator_floaty_update_0x00765210_sent_only_when_the_place_changes() {
    let mut layer = FloatyLayer::default();
    let scene = Scripted::pointing(Some((ARROW_PARTY, true, (1, 2))));
    let id = party_arrow(&mut layer, &scene);
    assert_eq!(layer.pass(0.1, &scene).offscreen_ids, [id]);
    assert!(layer.pass(0.1, &scene).offscreen_ids.is_empty(), "the same place");
    scene.set_arrow(Some((ARROW_OTHER, true, (1, 2))));
    assert!(layer.pass(0.1, &scene).offscreen_ids.is_empty(), "the type alone");
    for place in [(7, 2), (7, 8)] {
        scene.set_arrow(Some((ARROW_OTHER, true, place)));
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
    let scene = Scripted::pointing(Some((ARROW_OTHER, true, (-5, 300))));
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
///
/// 0x0063FBD9-0x0063FC73: a damager's arrow is found again: no second one, no id spent, no create queued.
///
/// 0x0063FBD9 (the owner) and 0x0063FC0A (`IsKind(5)`): another owner's arrow and the damager's other floaties are
/// not its arrow, so one is made.
#[test]
fn signal_damage_0x0063fb80_finds_or_makes_the_damagers_own_arrow() {
    {
        let mut layer = FloatyLayer::default();
        layer.signal_damage(9, true);
        assert_eq!(layer.floaties.len(), 1);
        let (&id, f) = layer.floaties.iter().next().unwrap();
        assert_eq!((f.owner, f.kind), (9, Kind::Offscreen));
        assert_eq!(layer.batch.create_ids, [id]);
        assert_eq!(layer.batch.create_symbols, [Kind::Offscreen.symbol()]);
    }
    {
        let mut layer = FloatyLayer::default();
        layer.signal_damage(9, true);
        let id = layer.find(9, Kind::Offscreen).unwrap();
        layer.signal_damage(9, true);
        layer.signal_damage(9, false);
        assert_eq!(layer.floaties.len(), 1);
        assert_eq!(layer.batch.create_ids, [id]);
        assert_eq!(layer.add_floaty(1, Kind::Icon), id + 1);
    }
    {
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
}

/// SignalDamage (0x0063FB80) creates an arrow if needed. OnSignalDamage
/// (0x00764760) replaces the lifetime only for hostile damagers.
#[test]
fn damage_resets_only_hostile_arrow_lifetimes() {
    for (hostile, before, after) in [
        (true, None, 2.0),
        (false, None, -1.0),
        (true, Some(0.3), 2.0),
        (true, Some(1.0), 2.0),
        (true, Some(7.0), 2.0),
        (false, Some(0.5), 0.5),
        (false, Some(0.75), 0.75),
    ] {
        let mut layer = FloatyLayer::default();
        if let Some(left) = before {
            layer.signal_damage(9, true);
            let id = layer.find(9, Kind::Offscreen).unwrap();
            layer.floaties.get_mut(&id).unwrap().lifetime = left;
        }
        layer.signal_damage(9, hostile);
        let id = layer.find(9, Kind::Offscreen).unwrap();
        assert_eq!(layer.floaties[&id].lifetime, after, "{hostile} {before:?}");
    }
}

/// 0x0076476D-0x0076477C: a hostile damager's arrow is given 2.0 of life, so it lasts that long from the
/// signal and is then removed.
#[test]
fn offscreen_indicator_floaty_on_signal_damage_0x00764760_a_hostiles_arrow_lasts_two_seconds() {
    let mut layer = FloatyLayer::default();
    let scene = Still { shows: true };
    layer.signal_damage(9, true);
    let id = layer.find(9, Kind::Offscreen).unwrap();
    assert_eq!(layer.floaties[&id].lifetime, 2.0);
    layer.pass(0.0, &scene);
    layer.pass(1.75, &scene);
    assert!(layer.floaties.contains_key(&id), "still within its 2 s");
    let gone = layer.pass(0.5, &scene);
    assert_eq!(gone.destroy_ids, [id]);
    assert!(!layer.floaties.contains_key(&id));
}

/// OnSignalDamage (0x00764760) changes an untimed party arrow into a
/// two-second arrow only if the owner is hostile.
#[test]
fn party_arrows_expire_after_hostile_damage_only() {
    for hostile in [false, true] {
        let mut layer = FloatyLayer::default();
        let scene = Still { shows: true };
        layer.set_offscreen_indicator_floaty(5, true);
        let member = layer.arrows[&5];
        assert_eq!(layer.floaties[&member].lifetime, -1.0);
        layer.signal_damage(5, hostile);
        assert_eq!(layer.floaties[&member].lifetime, if hostile { 2.0 } else { -1.0 });
        layer.pass(0.0, &scene);
        let batch = layer.pass(if hostile { 2.5 } else { 20.0 }, &scene);
        assert_eq!(batch.destroy_ids.contains(&member), hostile);
        assert_eq!(layer.floaties.contains_key(&member), !hostile);
    }
}

/// 0x007647D0-0x007647D9: a destroyed floaty files its own id, the one its create was queued with, in the destroy
/// batch the movie is given.
///
/// 0x007647D9: the id is appended: what the batch held is kept and several destroys queue in their order.
///
/// 0x007647D0-0x007647DE: a destroy writes the destroy list alone: no create, show, update or kind data is queued.
#[test]
fn floaty_queue_destroy_0x007647d0_files_the_own_id_in_destroy_order_in_the_destroy_list_alone() {
    {
        let mut layer = FloatyLayer::default();
        layer.add_floaty(1, Kind::Icon);
        let id = layer.add_floaty(2, Kind::Stats);
        assert_eq!(layer.batch.create_ids.last(), Some(&id));
        layer.remove_floaty(id);
        assert_eq!(layer.batch.destroy_ids, [id]);
    }
    {
        let mut layer = FloatyLayer::default();
        let a = layer.add_floaty(1, Kind::Icon);
        let b = layer.add_floaty(2, Kind::Stats);
        let c = layer.add_floaty(3, Kind::Offscreen);
        layer.remove_floaty(c);
        layer.remove_floaty(a);
        layer.remove_floaty(b);
        assert_eq!(layer.batch.destroy_ids, [c, a, b]);
    }
    {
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
}

/// `~CCObject` (0x0069A140) erases every floaty a destroyed object owns from the floaty layer
/// (`ObjectMap::EraseAllWithValue` 0x0063DD70, the call at 0x0069A1C3). Each one is hidden and destroyed, and
/// another object's floaty stays.
#[test]
fn ccobject_destructor_0x0069a140_erases_the_destroyed_objects_floaties() {
    let (mut h, ids) = host(2);
    let (gone, kept) = (ids[0], ids[1]);
    let mut layer = FloatyLayer::default();
    let options = Choices::default();
    layer.play_line(&h, 1, false, 0, gone, "Hm.");
    layer.play_line(&h, 2, false, 0, kept, "Well.");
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

/// The icon floaties of an owner, in id order.
fn icons_of(layer: &FloatyLayer, owner: u32) -> Vec<u32> {
    layer
        .floaties
        .iter()
        .filter(|(_, f)| f.owner == owner && f.kind == Kind::Icon)
        .map(|(id, _)| *id)
        .collect()
}

/// `CCObject::SetVisible` (0x0069A950) with no fade: object `id` shown or hidden.
fn show(w: &mut crate::world::World, id: u32, shown: bool) {
    crate::world::objects::scene::set_visible(&mut crate::scripting::delivery::functions(w).game, id, shown, 0.0);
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

/// UpdatePlotMarker's empty string (0x006979EF-0x00697A2C) into `ShowFloatyIcon`: an object that should have none
/// loses the icon it had and is given none.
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

/// A host in the explore mode whose one creature of area 1 passes every test of
/// `CCCreature::UpdateInteractionMarker` (0x006A52C0) but the first: shown, active, alive, seen by the party, at
/// the camera and at the layout's point, with the hero (the controlled creature) in that area.
fn marker_host() -> (Host, u32) {
    let (mut h, ids) = host(1);
    let c = ids[0];
    let hero = h.w.hero();
    h.w.put_in_area(hero, 1);
    *h.w.layout_origin_mut() = Some(Vec3::ZERO);
    crate::test_support::set_health(&mut h.w, c, 5.0);
    h.w.creature_data_mut(c).seen_by_party = true;
    h.w.ask_and_take(GameMode::Explore, true);
    (h, c)
}

/// The highlighted byte (+0x42D) set on `id` alone, as `UpdateHighlightedObject` (0x0070D6E0) leaves it with `id`
/// the cursor object; none set with none.
fn hover(h: &mut Host, id: Option<u32>) {
    for o in h.w.ids() {
        if let Some(m) = h.w.model_state_mut(o) {
            m.highlighted = Some(o) == id;
        }
    }
}

/// 0x006A52C0: with the tests passed the plate is made (`CreateStatsFloaty` 0x0069E4F0), and only where there is
/// none (+0xC64), so the next update keeps the same one; when a test fails it is removed (`DestroyStatsFloaty`
/// 0x0069E520).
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

/// 0x006A52C0: a plate the creature has goes when it becomes inactive or has a deactivation pending (0x006A52F0),
/// dies (0x006A530D), loses pickability or glow, or is no longer seen by the party (slot 0x1A0, 0x006A5355).
#[test]
fn update_interaction_marker_0x006a52c0_a_failed_test_destroys_the_plate() {
    let fails: [fn(&mut Host, u32); 6] = [
        |h, c| h.w.creature_data_mut(c).concealment.stealth_mode = 1,
        |h, c| h.w.model_state_mut(c).unwrap().shown_in_room = false,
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

/// 0x0070D343-0x0070D34A: with no controlled creature (`GetControlledCreature` null) no object's marker is called:
/// the key held gives no plate, and a creature's progress no action bar.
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

/// 0x0070D360, 0x0070D3B5: the walk is over the controlled creature's area's list (+0x690): a creature of another
/// area, passing every other test, has no marker call.
#[test]
fn update_interaction_markers_0x0070d340_walks_only_the_controlled_creatures_area() {
    let (mut h, c) = marker_host();
    let other = h.w.add(ObjectType::Creature, "far", "", 2, Vec3::ZERO);
    show(&mut h.w, other, true);
    crate::test_support::set_health(&mut h.w, other, 5.0);
    h.w.creature_data_mut(other).seen_by_party = true;
    let mut layer = FloatyLayer::default();
    layer.markers(&h, true, &Choices::default());
    assert!(layer.find(c, Kind::Stats).is_some(), "the area's creature");
    assert_eq!(layer.find(other, Kind::Stats), None, "another area's");
}

/// 0x0070D36B-0x0070D395 into slot 0x1A8 (0x0070D3E8-0x0070D3F2): the highlight key's `IsDown` is the marker's
/// force argument: held, an unhovered, untargeted creature has its plate; released, it has none.
#[test]
fn update_interaction_markers_0x0070d340_the_highlight_key_forces_the_creatures_plate() {
    let (h, c) = marker_host();
    let mut layer = FloatyLayer::default();
    layer.markers(&h, false, &Choices::default());
    assert_eq!(layer.find(c, Kind::Stats), None, "released");
    layer.markers(&h, true, &Choices::default());
    assert!(layer.find(c, Kind::Stats).is_some(), "held");
}

#[test]
fn a_target_alone_shows_a_plate_until_selection_clears() {
    let (mut h, c) = marker_host();
    let mut layer = FloatyLayer::default();
    h.w.creature_data_mut(c).cursor_targeted = true;
    layer.markers(&h, false, &Choices::default());
    let plate = layer.find(c, Kind::Stats).expect("target without hover or Tab");
    h.w.creature_data_mut(c).cursor_targeted = false;
    layer.markers(&h, false, &Choices::default());
    assert_eq!(layer.find(c, Kind::Stats), None);
    assert_eq!(layer.batch.destroy_ids, [plate]);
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
    h.w.ask_and_take(GameMode::Explore, true);
    h.w.destroy(ids[1]);
    let mut layer = FloatyLayer::default();
    layer.markers(&h, true, &Choices::default());
    assert!(layer.find(ids[0], Kind::Stats).is_some());
    assert_eq!(layer.find(ids[1], Kind::Stats), None);
    assert!(layer.find(ids[2], Kind::Stats).is_some(), "the walk goes on");
}

/// A host with one shown creature of area 1, tagged "npc", made a plot giver (+0x25A) and, by its tag in the
/// journal's destinations, a plot destination (+0x259).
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

/// `CCObject::UpdatePlotMarker` (0x006979A0): an object whose visible byte (+0x1AC) is clear gets the empty icon
/// (the CMP at 0x006979E0), a destination and a giver though it is.
///
/// 0x006979A0: with PlotAssist off (ClientOptions +0xA8, `JZ` at 0x00697A07) no object gets an icon.
///
/// 0x006979A0: a party member (`CCParty::IsInParty` 0x00631830, `JNZ` at 0x00697A2C) gets the empty icon, a
/// destination and a giver though it is.
///
/// 0x006979A0: the destination byte (+0x259) is tested first (0x00697A2E): a destination that is also a giver gets
/// `PlotDestination`.
///
/// 0x006979A0: a giver that is no destination gets `PlotGiver` (+0x25A, 0x00697A3D); an object that is neither gets
/// the empty icon (`JZ` at 0x00697A44).
#[test]
fn update_plot_marker_0x006979a0_picks_the_icon() {
    // (case, PlotAssist, what is done to the plot host, the icon)
    let rows: [(&str, bool, fn(&mut Host, u32), &str); 6] = [
        ("a giver that is also a destination", true, |_, _| {}, "PlotDestination"),
        ("an object not shown", true, |h, c| show(&mut h.w, c, false), ""),
        ("PlotAssist off", false, |_, _| {}, ""),
        ("a party member", true, |h, c| h.members = vec![c], ""),
        (
            "a giver, no destination",
            true,
            |h, _| h.w.plots_mut().journal.destinations.clear(),
            "PlotGiver",
        ),
        (
            "neither",
            true,
            |h, c| {
                h.w.plots_mut().journal.destinations.clear();
                h.w.standing_mut(c).unwrap().map_marker.plot_giver = false;
            },
            "",
        ),
    ];
    for (name, plot_assist, change, want) in rows {
        let (mut h, c) = plot_host();
        change(&mut h, c);
        assert_eq!(icon_now(&h, c, plot_assist), want, "{name}");
    }
}

/// 0x006979A0 hands its icon to `ShowFloatyIcon` (0x0063FCF0, called at 0x00697A61) whatever it is, the empty
/// string too: an object given `PlotGiver` loses it when its marker is updated with PlotAssist off, both at the
/// layer's show and through the markers.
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

/// 0x0072522F-0x00725239: only the controlled creature's area's objects are given their markers: another area's
/// keep their icons and are given none.
///
/// 0x00725250-0x00725289: the walk goes to the list's end, so every object of the area is given its marker at one
/// show.
///
/// The show leaves the markers' record as it gave it: the next frame's markers find each icon unchanged and do not
/// make it a second time.
#[test]
fn on_show_0x00725200_gives_every_object_of_the_area_its_marker_and_records_it() {
    {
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
    {
        let mut w = crate::world::World::default();
        let all = area_creatures(&mut w, 4);
        let placeable = w.add(ObjectType::Placeable, "chest", "", 1, crate::math::Vec3::ZERO);
        let mut layer = FloatyLayer::default();
        layer.on_show(&w, Some(1), |_, _| "PlotGiver");
        for id in all.iter().chain([&placeable]) {
            assert_eq!(icons_of(&layer, *id).len(), 1, "{id}");
        }
    }
    {
        let mut w = crate::world::World::default();
        let c = area_creatures(&mut w, 1)[0];
        let mut layer = FloatyLayer::default();
        layer.on_show(&w, Some(1), |_, _| "PlotGiver");
        assert_eq!(layer.plot.get(&c).copied(), Some("PlotGiver"));
        assert_eq!(layer.plot_area, Some(1));
    }
}

/// 0x0063FCF0: the owner's icon is removed first (RemoveFloaty 0x0063DD00 at 0x0063FDE4): hidden and destroyed.
///
/// 0x0063FCF0 stops at the first icon of the owner in id order (the jump to 0x0063FDE9 after the removal): of two,
/// the lower id goes and the higher stays.
///
/// Only an icon (IsKind 3 at 0x0063FD7A) of this owner (the compare at 0x0063FD49) is removed: the owner's message
/// and another owner's icon stay.
#[test]
fn show_floaty_icon_0x0063fcf0_removes_the_lowest_id_icon_of_the_owner_first() {
    {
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
    {
        let mut layer = FloatyLayer::default();
        let low = layer.add_floaty(5, Kind::Icon);
        let high = layer.add_floaty(5, Kind::Icon);
        layer.pass(0.1, &Still { shows: true });
        layer.show_floaty_icon(5, "");
        assert_eq!(icons_of(&layer, 5), [high]);
        let batch = layer.pass(0.1, &Still { shows: true });
        assert_eq!(batch.destroy_ids, [low]);
    }
    {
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
}

/// 0x007651F0-0x007651F9: each icon's own id is appended to the icon ids, in the order the icons are set; another
/// kind's floaty made between them adds nothing there.
///
/// 0x007651FE-0x00765203: the name given is appended as given (case and spaces kept), in step with its id.
#[test]
fn set_icon_0x007651f0_appends_the_icons_own_id_and_the_name_as_given() {
    {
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
    {
        let mut layer = FloatyLayer::default();
        layer.show_floaty_icon(5, " Plot Giver ");
        layer.show_floaty_icon(6, "merchant");
        let ids = [layer.find(5, Kind::Icon).unwrap(), layer.find(6, Kind::Icon).unwrap()];
        let batch = layer.pass(0.1, &Still { shows: true });
        assert_eq!(batch.icon_ids, ids);
        assert_eq!(batch.icon_names, [" Plot Giver ", "merchant"]);
    }
}

/// A name makes an icon floaty (AddFloaty(owner, 3) at 0x0063FDFC) with a new id every call, its name queued under
/// that id (SetIcon 0x007651F0 through vtable +0x18).
///
/// An empty name (length tested at 0x0063FDED) only removes: no floaty made, no name queued.
///
/// No icon to remove (an empty layer, 0x0063FD06): nothing destroyed, the icon still made.
#[test]
fn show_floaty_icon_0x0063fcf0_makes_a_new_icon_for_a_name_and_none_for_an_empty_one() {
    {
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
    {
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
    {
        let mut layer = FloatyLayer::default();
        layer.show_floaty_icon(5, "PlotGiver");
        let id = layer.find(5, Kind::Icon).unwrap();
        let batch = layer.pass(0.1, &Still { shows: true });
        assert!(batch.destroy_ids.is_empty());
        assert_eq!(batch.icon_ids, [id]);
        assert_eq!(batch.icon_names, ["PlotGiver"]);
    }
}

/// 0x006960C0: the line from inside the view to a point beyond its right side crosses that side; a point inside
/// crosses none.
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

/// 0x00606849-0x00606856: the message's width (+4) and height (+8) become the layer's stage (+0x18, +0x1C).
///
/// 0x0060684D-0x00606856: the two words are moved as they are, width to width and height to height: no rounding,
/// no scaling, no swap.
///
/// 0x00606853, 0x00606856: a later message overwrites the stage an earlier one set.
#[test]
fn update_floaty_layer_stage_size_0x00606840_the_message_sets_the_stage() {
    // (case, the sizes told in turn, the stage after them)
    let rows: [(&str, &[&str], (f32, f32)); 3] = [
        ("as told", &["1920 1080"], (1920.0, 1080.0)),
        ("moved as they are", &["1280.5 720.25"], (1280.5, 720.25)),
        (
            "a later message overwrites",
            &["1920 1080", "1024 768"],
            (1024.0, 768.0),
        ),
    ];
    for (name, sizes, (width, height)) in rows {
        let mut tree = Tree::default();
        for size in sizes {
            stage_size(&mut tree, &format!("GUI.UpdateFloatyLayerStageSize {size}"));
        }
        let (w, h) = tree.floaty_stage.unwrap();
        assert_eq!(
            (w.to_bits(), h.to_bits()),
            (width.to_bits(), height.to_bits()),
            "{name}"
        );
    }
}

/// `Math::Plane::IntersectSegment` (0x004D4300): only a dot of exactly 0 crosses nowhere. A segment that leans
/// across the plane by less than a billionth still crosses it, at the place the division gives.
///
/// `IntersectSegment` (0x004D4300) with the clamp on (PUSH 1 at 0x006963C8): a crossing at either end of the
/// segment (t of 0 or 1) counts; one past either end (the clamped t unequal to t, 0x004D43E7) does not.
#[test]
fn intersect_segment_0x004d4300_crosses_by_the_clamped_division() {
    let floor = [(Vec3::Z, 0.0)];
    let hit = edge_crossing(Vec3::new(0.0, 0.0, -2.5e-10), Vec3::new(1.0, 0.0, 2.5e-10), &floor).unwrap();
    assert!((hit.x - 0.5).abs() < 1e-6, "{hit:?}");
    let wall = [(Vec3::X, -1.0)];
    let x = |x: f32| Vec3::new(x, 0.0, 0.0);
    // (case, from, to, the plane, the crossing)
    let rows = [
        (
            "along the plane",
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(1.0, 0.0, 1.0),
            floor,
            None,
        ),
        ("t = 1", Vec3::ZERO, x(1.0), wall, Some(x(1.0))),
        ("t = 0", x(1.0), x(3.0), wall, Some(x(1.0))),
        ("t < 0", x(2.0), x(3.0), wall, None),
        ("t > 1", Vec3::ZERO, x(0.5), wall, None),
    ];
    for (name, from, to, plane, want) in rows {
        assert_eq!(edge_crossing(from, to, &plane), want, "{name}");
    }
}

/// `GetOffscreenIndicatorPosition` (0x006960C0): of the planes a line crosses, the crossing nearest its start is
/// kept.
///
/// 0x006960C0: a line from the pivot to a point inside the view crosses none of its sides (best still FLT_MAX at
/// 0x00696448), so no crossing is given and the first projection, the point's own, stays the answer.
///
/// 0x006960C0: the crossing is measured from the line's start, the pivot (slots 0x30 + 0x34), not its end: of two
/// walls a line from x = 10 back to 0 crosses, the one at 5 is kept.
///
/// 0x006960C0 keeps the nearest crossing whatever the planes' order (each replaced only by a strictly nearer one,
/// 0x00696425): the near wall listed first or last.
///
/// `IntersectSegment` (0x004D4300): the crossing is from + (to - from) * t, t = -(n.from + d) / n.(to - from), the
/// point on the segment itself, which 0x0069648E projects. A side the line leaves by is found with its y and z.
#[test]
fn get_offscreen_indicator_position_0x006960c0_keeps_the_nearest_crossing_from_the_pivot() {
    // Two walls ahead along x, at 2 and at 5.
    let (near, far) = ((Vec3::X, -2.0), (Vec3::X, -5.0));
    let x = |x: f32| Vec3::new(x, 0.0, 0.0);
    // (case, from, to, the planes in order, the crossing kept)
    let rows = [
        (
            "the near wall listed last",
            Vec3::ZERO,
            x(10.0),
            vec![far, near],
            Some(x(2.0)),
        ),
        (
            "the near wall listed first",
            Vec3::ZERO,
            x(10.0),
            vec![near, far],
            Some(x(2.0)),
        ),
        (
            "the clamp: a wall past the line's end",
            Vec3::ZERO,
            x(1.0),
            vec![far, near],
            None,
        ),
        (
            "a point inside the view",
            Vec3::ZERO,
            Vec3::new(1.0, -1.5, 30.0),
            sides().to_vec(),
            None,
        ),
        (
            "measured from the start, not the end",
            x(10.0),
            Vec3::ZERO,
            vec![near, far],
            Some(x(5.0)),
        ),
        (
            "the point on the segment itself",
            Vec3::ZERO,
            Vec3::new(4.0, 1.0, 8.0),
            sides().to_vec(),
            Some(Vec3::new(2.0, 0.5, 4.0)),
        ),
    ];
    for (name, from, to, planes, want) in rows {
        assert_eq!(edge_crossing(from, to, &planes), want, "{name}");
    }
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

/// A frame over a world: the party and the rooms the test gives, every place on the stage at its own x and y, 10 m
/// away.
#[derive(Default)]
struct Host {
    w: World,
    members: Vec<u32>,
    room_level: bool,
    rooms: HashMap<u32, i32>,
    heights: HashMap<i32, f32>,
    name_reads: std::cell::Cell<usize>,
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
    fn data(&self) -> &dyn Data {
        &crate::game::NO_TABLES
    }
    fn tactical(&self) -> bool {
        false
    }
    fn name(&self, owner: &crate::world::state::object::Object) -> String {
        self.name_reads.set(self.name_reads.get() + 1);
        format!("name {}", owner.id)
    }
    fn project(&self, at: Vec3, indicator: bool) -> Option<(f32, f32, bool)> {
        Some((at.x, if indicator { at.z } else { at.y }, true))
    }
    fn distance(&self, _at: Vec3) -> f32 {
        10.0
    }
    fn on_screen(&self, at: Vec3) -> bool {
        !self.off_screen.contains(&at)
    }
    fn eye(&self) -> Vec3 {
        Vec3::ZERO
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
        show(&mut h.w, id, true);
        h.w.model_state_mut(id).unwrap().shown_in_room = true;
    }
    (h, ids)
}

/// A host whose controlled creature (the hero) stands in an area with a layout at the origin, and a shown creature
/// of that area at the layout's point.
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
    show(&mut h.w, c, true);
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
    crate::test_support::call(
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

/// 0x00662180: an object near the camera focus (0x007C4AE0 true) is sent the message built of the arguments as
/// given (0x0064F5D0 at 0x006622B9, `Messages::Send` at 0x006622C8), which a creature shows as a message floaty.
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

/// 0x00662180: no object of the id (`GetObjectById` null, `JZ` at 0x0066228A) sends nothing, and the command does
/// not fail (0 at 0x006622EB: the script runs to its end).
#[test]
fn display_floaty_message_0x00662180_no_object_sends_nothing() {
    let (mut h, _) = near_focus_host();
    let layer = display_floaty_message(&mut h, 0x7FFF_0000, "Hello", 0, 7, 3.0);
    assert!(layer.batch.message_ids.is_empty());
    assert!(layer.floaties.is_empty());
}

/// 0x00662180: an object `IsObjectNearCameraFocus` (0x007C4AE0) refuses (`JZ` at 0x00662297), 50 m from the
/// layout's point in 2-D or not shown, is sent nothing.
#[test]
fn display_floaty_message_0x00662180_an_object_away_from_the_focus_is_sent_nothing() {
    let (mut h, c) = near_focus_host();
    h.w.place_mut(c).unwrap().position = Vec3::new(30.0, 40.0, 0.0);
    let layer = display_floaty_message(&mut h, c, "Hello", 0, 7, 3.0);
    assert!(layer.find(c, Kind::Message).is_none(), "50 m away");
    h.w.place_mut(c).unwrap().position = Vec3::ZERO;
    show(&mut h.w, c, false);
    let layer = display_floaty_message(&mut h, c, "Hello", 0, 7, 3.0);
    assert!(layer.find(c, Kind::Message).is_none(), "not shown");
}

/// [`near_focus_host`] with a shown placeable of the hero's area at the layout's point.
fn near_focus_placeable() -> (Host, u32) {
    let (mut h, _) = near_focus_host();
    let hero = h.w.hero();
    let area = h.w.place(hero).unwrap().area;
    let p = h.w.add(ObjectType::Placeable, "chest", "", area, Vec3::ZERO);
    show(&mut h.w, p, true);
    h.w.model_state_mut(p).unwrap().shown_in_room = true;
    (h, p)
}

/// `CCPlaceable::HandleMessage_DisplayFloatyMessage` (0x0074BE30, `PUSH 0x4` at 0x0074BE3F): whatever style the
/// message carries, the placeable's floaty is a description.
///
/// 0x0074BE30: the message's text (+8, 0x0074BE41), colour (+0x28, 0x0074BE37) and duration (+0x2C, 0x0074BE34) are
/// passed on as they are, with the placeable as the owner (`PUSH ECX` at 0x0074BE45).
#[test]
fn handle_message_display_floaty_message_0x0074be30_a_placeables_message_is_a_description() {
    for style in [0, STYLE_HIT, STYLE_CRITICAL, STYLE_AMBIENT, STYLE_DESCRIPTION] {
        let (mut h, p) = near_focus_placeable();
        let layer = display_floaty_message(&mut h, p, "Locked", style, 0x00AB_CDEF, 4.5);
        let id = layer.find(p, Kind::Message).expect("the placeable's floaty");
        assert_eq!(layer.floaties[&id].style, STYLE_DESCRIPTION, "sent as {style}");
        assert_eq!(layer.floaties[&id].owner, p);
        assert_eq!(layer.batch.message_styles, [STYLE_DESCRIPTION], "sent as {style}");
        assert_eq!(layer.batch.message_strings, ["Locked"]);
        assert_eq!(layer.batch.message_colours, [0x00AB_CDEF]);
        assert_eq!(layer.batch.message_durations, [4.5]);
    }
}

/// 0x0074BE30 has no test before its `AddMessageFloaty` (0x0063FAF0): a hit sent to a placeable is shown with both
/// damage number options off, where a creature's (0x006A73E0) is dropped. Being a description, a second while the
/// first stands is refused (`HasDescriptionFloaty` 0x0063C320).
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

/// `CCCreature::HandleMessage_DisplayFloatyMessage` (0x006A73E0): with the hostiles' damage numbers on, a
/// creature's hit is shown by its cached IsHostile byte (+0x4E8, `if (!isHostile.Get()) return true;`), not by its
/// group's hostility worked out now: of a group hostile to the party's with the byte clear it is dropped, of the
/// party's group with the byte set it is shown.
#[test]
fn handle_message_display_floaty_message_0x006a73e0_the_cached_hostile_byte_decides() {
    use crate::game::party::membership::PARTY_GROUP;
    /// A group the test makes hostile to the party's.
    const FOE_GROUP: i32 = 1;
    let shown = |group: i32, cached: bool| {
        let (mut h, c) = near_focus_host();
        h.w.set_group_hostility(PARTY_GROUP, FOE_GROUP, 1);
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

/// SignalDamage (oDamager, oTarget) run by the hero's script and the layer taking what it asked: whether the
/// damager's arrow is there after.
fn signal(h: &mut Host, damager: u32, target: u32) -> bool {
    use crate::scripting::value::Value;
    let hero = h.w.hero();
    crate::test_support::call(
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

/// 0x006623C8: with every gate passed, the layer's SignalDamage (0x0063FB80) is given the damager, whose arrow is
/// made.
///
/// `JZ` at 0x00662389: a target whose in-party byte (+0x4F8) is clear gives no arrow.
///
/// `JZ` at 0x00662398: the damager's cached IsHostile byte (+0x4E8) decides, not its group's hostility now: a
/// damager of a group hostile to the party's with the byte clear gives none, one of the party's group with it set
/// gives the arrow.
///
/// `JZ` at 0x006623AB: a target that is not on the screen (IsObjectOnScreen 0x007C4D20) gives no arrow.
///
/// `JNZ` at 0x006623BE: a damager on the screen gives no arrow.
#[test]
fn signaldamage_0x00662310_gives_the_damagers_arrow_only_with_every_gate_passed() {
    // (case, what is done to the host given the target and the damager, whether the damager gets its arrow)
    let rows: [(&str, fn(&mut Host, u32, u32), bool); 4] = [
        ("every gate passed", |_, _, _| {}, true),
        ("the target not in the party", |h, _, _| h.members.clear(), false),
        (
            "the target off the screen",
            |h, target, _| {
                let at = h.w.place(target).unwrap().position;
                h.off_screen.push(at);
            },
            false,
        ),
        ("the damager on the screen", |h, _, _| h.off_screen.clear(), false),
    ];
    for (name, change, gives) in rows {
        let (mut h, target, damager) = signal_damage_host();
        change(&mut h, target, damager);
        assert_eq!(signal(&mut h, damager, target), gives, "{name}");
    }
    {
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
}

/// `CCParty::Remove` (0x006377E0) destroys the removed member's offscreen-indicator floaty (`RemoveFloaty`
/// 0x0069E4C0 at 0x0063793D); the members left keep theirs.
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
    show(&mut h.w, p, true);
    h.w.model_state_mut(p).unwrap().shown_in_room = true;
    (h, p, ids[0], ids[1])
}

/// 0x0074CA4F: outside a level of rooms the placeable is in range whatever the rooms and the party.
///
/// 0x0074CA5E: on a level of rooms, no party is not in range; nor is a party whose members stand in no room
/// (`GatherMemberRooms` 0x00635FD0 gathers none).
///
/// `IsObjectInMemberRoom` (0x00637460, 0x006374D7): the placeable's own room (+0x150) among the members' is in
/// range; another room, or none, is not.
///
/// `IsObjectInMemberRoom` (0x006374DF-0x00637527): through slot 0x24 (`AsPlaceable`, the placeable itself) its
/// RoomID1 (+0x6A8) or RoomID2 (+0x6AC) among the members' rooms is in range, its own room none of theirs or none.
///
/// `GatherMemberRooms` (0x00635FD0) holds no -1, so a RoomID of -1 matches none, though a member stands in no room.
#[test]
fn is_within_camera_range_0x0074ca20_by_the_rooms_of_the_members() {
    {
        let (mut h, p, a, _) = placeable_host();
        assert!(is_within_camera_range(&h, p), "no party, no rooms");
        h.members = vec![a];
        h.rooms = HashMap::from([(p, 4), (a, 7)]);
        assert!(is_within_camera_range(&h, p), "the member in another room");
    }
    {
        let (mut h, p, a, _) = placeable_host();
        h.room_level = true;
        h.rooms = HashMap::from([(p, 4)]);
        assert!(!is_within_camera_range(&h, p), "no party");
        h.members = vec![a];
        assert!(!is_within_camera_range(&h, p), "the member in no room");
    }
    {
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
    {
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
    {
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
}

/// A placeable at `x` metres from the camera, hovered, in the explore mode; whether its marker (0x0074CA80) is
/// made.
fn placeable_marked_at(x: f32) -> bool {
    let (mut h, p, _, _) = placeable_host();
    h.w.place_mut(p).unwrap().position = Vec3::new(x, 0.0, 0.0);
    h.w.ask_and_take(GameMode::Explore, true);
    let mut layer = FloatyLayer::default();
    hover(&mut h, Some(p));
    layer.markers(&h, false, &Choices::default());
    layer.find(p, Kind::Stats).is_some()
}

/// 0x0074CA3C-0x0074CA46 (`s_range` 0x00C0CBC0): a placeable is in range to 50 m from the camera, that distance
/// included, and not past it.
///
/// 0x0074CA23 (`CCObject::IsWithinCameraRange` 0x00694DF0, 60 m at 0x00B03BF8): past 60 m a placeable is not in
/// range.
#[test]
fn is_within_camera_range_0x0074ca20_a_placeable_is_in_range_to_50_m() {
    {
        assert!(placeable_marked_at(0.0), "fixture: at the camera");
        assert!(placeable_marked_at(PLACEABLE_RANGE), "at 50 m");
        assert!(!placeable_marked_at(PLACEABLE_RANGE + 0.5), "past 50 m");
    }
    {
        assert!(!placeable_marked_at(CAMERA_RANGE + 0.5));
    }
}

/// A host in the explore mode whose one placeable of area 1, at the camera, passes every test of
/// `CCPlaceable::UpdateInteractionMarker` (0x0074CA80) but the hover and the key.
fn placeable_marker_host() -> (Host, u32) {
    let (mut h, p, _, _) = placeable_host();
    h.w.ask_and_take(GameMode::Explore, true);
    (h, p)
}

/// One marker pass over the host, with the key and the hover (the highlighted byte, +0x42D) given; whether the
/// placeable then has its stats floaty.
fn marked(layer: &mut FloatyLayer, h: &mut Host, key: bool, hovered: Option<u32>, p: u32) -> bool {
    hover(h, hovered);
    layer.markers(h, key, &Choices::default());
    layer.find(p, Kind::Stats).is_some()
}

/// 0x0074CA80-0x0074CA91: the highlight key held or the pointer over it (+0x42D) lets the rest be tested; neither,
/// no floaty.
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

/// The hover the placeable's marker reads (+0x42D, 0x0074CA80-0x0074CA91) is what `UpdateHighlightedObject`
/// (0x0070D6E0) leaves: its floaty while it is the cursor object, none once the cursor is on nothing, and again
/// none with the cursor on another object.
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

/// 0x0074CA9B-0x0074CA9F: slot 0x19C (`CCPlaceable::CanGlow` 0x0074BCF0) answering false gives no floaty, hovered
/// though.
///
/// 0x0074CAAB-0x0074CAAF: out of camera range (slot 0x1A0, 0x0074CA20: here a room level the placeable's room is no
/// member's) gives no floaty.
///
/// 0x0074CAB1-0x0074CAB8: a placeable whose interactive byte (+0x42C) is 0 has no floaty.
///
/// 0x0074CABA-0x0074CAC1: a door (BaseType +0x638 of 1) has no floaty; another BaseType has.
///
/// 0x0074CACC-0x0074CAD9: an inactive placeable (slot 0x6C), or one whose deactivation is pending (+0x421), has
/// none.
///
/// 0x0074CADB-0x0074CAE2: a placeable not shown in the world (+0x1AC) has none.
#[test]
fn update_interaction_marker_0x0074ca80_a_placeable_failing_a_test_has_none() {
    // (case, the highlight key, what makes the test fail)
    let fails: [(&str, bool, fn(&mut Host, u32)); 7] = [
        ("cannot glow", true, |h, p| {
            h.w.model_state_mut(p).unwrap().shown_in_room = false;
        }),
        ("out of camera range", false, |h, _| h.room_level = true),
        ("not interactive", false, |h, p| {
            h.w.standing_mut(p).unwrap().interaction.interactive = false;
        }),
        ("a door", false, |h, p| {
            if let Some(placeable) = h.w.placeable_mut(p) {
                placeable.base_type = Some(crate::world::objects::door::DOOR_BASE_TYPE);
            }
        }),
        ("inactive", false, |h, p| h.w.activity_mut(p).unwrap().active = false),
        ("deactivating", false, |h, p| {
            h.w.activity_mut(p).unwrap().deactivating = true;
        }),
        ("not shown", false, |h, p| show(&mut h.w, p, false)),
    ];
    for (name, key, fail) in fails {
        let (mut h, p) = placeable_marker_host();
        assert!(
            marked(&mut FloatyLayer::default(), &mut h, key, Some(p), p),
            "{name}: fixture"
        );
        fail(&mut h, p);
        assert!(!marked(&mut FloatyLayer::default(), &mut h, key, Some(p), p), "{name}");
    }
    let (mut h, p) = placeable_marker_host();
    if let Some(placeable) = h.w.placeable_mut(p) {
        placeable.base_type = Some(2);
    }
    assert!(
        marked(&mut FloatyLayer::default(), &mut h, false, Some(p), p),
        "another BaseType"
    );
}

/// 0x0074CAE4-0x0074CAEB: with its floaty made (+0x6C4), the next pass keeps the same one and adds none.
///
/// 0x0074CB06-0x0074CB1D: a failed test removes the floaty it has (`RemoveFloaty` 0x0063DD00) and forgets it; with
/// none, nothing is removed.
#[test]
fn update_interaction_marker_0x0074ca80_keeps_the_floaty_it_has_and_a_failed_test_removes_it() {
    {
        let (mut h, p) = placeable_marker_host();
        let mut layer = FloatyLayer::default();
        assert!(marked(&mut layer, &mut h, false, Some(p), p));
        let first = layer.find(p, Kind::Stats);
        layer.batch = Batch::default();
        assert!(marked(&mut layer, &mut h, false, Some(p), p));
        assert_eq!(layer.find(p, Kind::Stats), first);
        assert!(layer.batch.create_ids.is_empty(), "none added");
    }
    {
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
}

/// `Floaty::Update` (0x00764820) raises the owner's place by its height and 0.1 m (0x00AE7D70); a creature's height
/// is its apr_base cell as found, a 0 too (0x00748AAA), and the preset where the row has none.
#[test]
fn update_0x00764820_raises_the_place_by_the_height_and_a_tenth() {
    let (mut h, ids) = host(1);
    let at = |h: &Host| raised(h, ids[0]).unwrap().z;
    assert_eq!(at(&h), crate::gui::floaty_stats::APPEARANCE_HEIGHT + ABOVE);
    h.heights.insert(0, 0.0);
    assert_eq!(at(&h), ABOVE, "a found 0 is the height");
    h.heights.insert(0, 3.0);
    assert_eq!(at(&h), 3.0 + ABOVE);
    // Hidden (`SetVisible(false)`): `Floaty::Update` (0x00764820) does not test the visible byte (+0x1AC), so the
    // raised place still resolves; moving to another area or destroying the object yields `None`.
    crate::world::objects::scene::set_visible(
        &mut crate::scripting::delivery::functions(&mut h.w).game,
        ids[0],
        false,
        0.0,
    );
    assert_eq!(at(&h), 3.0 + ABOVE);
    h.w.place_mut(ids[0]).unwrap().area = 2;
    assert_eq!(raised(&h, ids[0]), None);
    h.w.place_mut(ids[0]).unwrap().area = 1;
    assert_eq!(at(&h), 3.0 + ABOVE);
    h.w.destroy(ids[0]);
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
    fn stats_if_changed(&self, _owner: u32, sent: [i32; 4]) -> Option<Stats> {
        Stats::default().if_changed(sent)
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

/// 0x00764833: each update starts with the dirty byte (+0x21) cleared, so a stage place sent once is not sent
/// again.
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
///
/// 0x0076482F-0x0076483C: a lifetime at or below 0 is not counted, so one counted down to exactly 0 never expires.
#[test]
fn update_0x00764820_a_lifetime_counts_down_only_above_0() {
    {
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
    {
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
}

/// 0x00764877-0x007648AB: a floaty fixed at a place (+0x22, a hit's) is put on the stage there; any other at its
/// owner's place.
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
///
/// 0x00764922-0x0076497F: an icon out of sight is not shown, and one shown is hidden as it goes out of sight.
///
/// 0x00764983-0x007649A0: only the explore, combat and party picker modes show a floaty; in another a shown one is
/// hidden.
///
/// 0x007649C8-0x007649D0: a floaty that should not show is hidden only if it was shown, once.
#[test]
fn update_0x00764820_hides_what_does_not_show() {
    // The sight and the mode each: off, nothing shows; on, the icon shows; off again, it is hidden.
    type Switch = fn(&Sight, bool);

    {
        let scene = Sight::new();
        let mut layer = FloatyLayer::default();
        let id = sight_icon(&mut layer, &scene);
        assert_eq!(layer.pass(0.1, &scene).show_ids, [id]);
        scene.front.set(false);
        assert_eq!(layer.pass(0.1, &scene).hide_ids, [id]);
        assert!(!layer.floaties[&id].shown);
    }
    let switches: [(&str, Switch); 2] = [
        ("sight", |scene, on| scene.sight.set(on)),
        ("mode", |scene, on| scene.mode.set(on)),
    ];
    for (name, switch) in switches {
        let scene = Sight::new();
        switch(&scene, false);
        let mut layer = FloatyLayer::default();
        let id = sight_icon(&mut layer, &scene);
        assert!(layer.pass(0.1, &scene).show_ids.is_empty(), "{name} off");
        if name == "sight" {
            assert_eq!(*scene.asked.borrow(), [5], "the icon's owner asked");
        }
        switch(&scene, true);
        assert_eq!(layer.pass(0.1, &scene).show_ids, [id], "{name} on");
        switch(&scene, false);
        assert_eq!(layer.pass(0.1, &scene).hide_ids, [id], "{name} off again");
    }
    {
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

/// The sight test is the icon's and the action bar's alike (`ActionBarFloaty::Update` 0x00764B20 runs the base's
/// first).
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

/// 0x0076492F: an owner in a room not in view (+0x100 other than [`crate::world::rooms::RoomSeen::InView`]) is out
/// of sight with no ray cast.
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

/// 0x00764A10-0x00764A32 (`Vector3::NotEquals3` 0x00764500): a shown floaty's x, y and distance from the camera are
/// kept and it is marked dirty when any of them changed; unchanged, it is not.
///
/// 0x007649D5: the stage place is taken only while shown, after the hide: a floaty hidden this update keeps the
/// place it had and is not dirty, so the place it comes back at is sent.
#[test]
fn update_0x00764820_keeps_the_stage_place_and_marks_dirty_by_its_change() {
    {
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
    {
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
}

/// `CAmbientDialogManager::PlayLine` (0x006FE4A0): a line is its speaker's ambient message, the entry's line before
/// it removed; a voiced line shows only with the subtitles above 1; `EndEntry` (0x006FF020) removes the line's
/// floaty.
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
    layer.play_line(&h, ENTRY, false, 0, speaker, "Hm.");
    let first = lines(&layer);
    assert_eq!(first.len(), 1);
    assert_eq!(layer.floaties[&first[0]].style, STYLE_AMBIENT);
    // The same line again (`PlayLine` 0x006FE4A0 removes and adds on every play): a new floaty.
    layer.play_line(&h, ENTRY, false, 0, speaker, "Hm.");
    assert_eq!(lines(&layer).len(), 1);
    assert_ne!(lines(&layer), first);
    // The next line: the one before it goes.
    layer.play_line(&h, ENTRY, false, 0, speaker, "Well.");
    let second = lines(&layer);
    assert_eq!(second.len(), 1);
    assert_ne!(second, first);
    // A voiced line with the subtitles at 1: nothing is done, the line before it (removed at its end) left.
    layer.play_line(&h, ENTRY, true, 1, speaker, "Spoken.");
    assert_eq!(lines(&layer), second);
    layer.end_line(ENTRY);
    assert!(lines(&layer).is_empty());
    layer.play_line(&h, ENTRY, true, 2, speaker, "Spoken and shown.");
    assert_eq!(lines(&layer).len(), 1);
    // The line over, or the entry ended: removed.
    layer.end_line(ENTRY);
    assert!(lines(&layer).is_empty());
    assert!(layer.barks.is_empty());
}

/// `CAmbientDialogManager::EndEntry` (0x006FF020): an ended entry's line floaty (+0x20 not -1) is removed
/// (`RemoveFloaty` at 0x006FF080), and the other entries' lines, still playing, stay.
///
/// `EndEntry` (0x006FF020) of an entry with no floaty (+0x20 is -1: a voiced line with the subtitles at 1 shows
/// none, 0x006FF076 `JZ`) removes no floaty; and with no entry ended (the id held by none, 0x006FF059 `JZ`) nothing
/// changes.
#[test]
fn end_entry_0x006ff020_removes_only_the_ended_entrys_floaty() {
    {
        let (h, ids) = host(2);
        let mut layer = FloatyLayer::default();
        layer.play_line(&h, 1, false, 0, ids[0], "One.");
        layer.play_line(&h, 2, false, 0, ids[1], "Two.");
        let shown_of = |layer: &FloatyLayer, speaker: u32| {
            layer
                .floaties
                .values()
                .filter(|f| f.kind == Kind::Message && f.owner == speaker)
                .count()
        };
        assert_eq!(shown_of(&layer, ids[0]), 1);
        assert_eq!(shown_of(&layer, ids[1]), 1);
        layer.end_line(1);
        assert_eq!(shown_of(&layer, ids[0]), 0);
        assert_eq!(shown_of(&layer, ids[1]), 1);
        assert!(!layer.barks.contains_key(&1));
        assert!(layer.barks.contains_key(&2));
    }
    {
        let (h, ids) = host(2);
        let mut layer = FloatyLayer::default();
        layer.play_line(&h, 1, false, 0, ids[0], "Shown.");
        layer.play_line(&h, 2, true, 1, ids[1], "Voiced, not shown.");
        let before: Vec<u32> = layer.floaties.keys().copied().collect();
        assert_eq!(layer.barks.len(), 1, "the voiced line's entry has no floaty (+0x20 -1)");
        // The entry with no floaty ended: no floaty goes.
        layer.end_line(2);
        assert_eq!(layer.floaties.keys().copied().collect::<Vec<_>>(), before);
        assert!(!layer.barks.contains_key(&2));
    }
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
    assert_eq!(
        scene.stats_if_changed(ids[0], [0; 4]).unwrap().name,
        format!("name {}", ids[0])
    );
}

#[test]
fn frame_scene_reads_the_stats_name_only_when_sending() {
    use crate::world::creature::tests_support::{health_thirty_of_fifty, set_health_current};

    let mut host = Host::default();
    let owner = health_thirty_of_fifty(&mut host.w);
    let mut layer = FloatyLayer::default();
    layer.set_stats_floaty(owner, true);
    let scene = FrameScene(&host);
    assert!(
        layer.pass(0.1, &scene).stats_names.is_empty(),
        "new plates skip their first pass"
    );
    assert_eq!(layer.pass(0.1, &scene).stats_names, [format!("name {owner}")]);
    assert!(layer.pass(0.1, &scene).stats_names.is_empty(), "unchanged stats");
    assert_eq!(host.name_reads.get(), 1);

    set_health_current(&mut host.w, owner, 20.0);
    let changed = layer.pass(0.1, &FrameScene(&host));
    assert_eq!(changed.stats_names, [format!("name {owner}")]);
    assert_eq!(changed.stats_current, [20]);
    assert_eq!(host.name_reads.get(), 2);
}

/// The layer's scene coming up runs its `OnShow` (0x00725200) once: each object of the area is given its plot icon
/// then, and not again while the scene stays up.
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
///
/// 0x0063E400 through 0x005238C6: the layer made at the first call is empty: no floaties, nothing queued, and the
/// counter not yet advanced, so the first floaty gets id 1.
#[test]
fn get_0x00523880_the_one_layer_starts_empty_and_is_shared() {
    {
        let mut layer = FloatyLayer::default();
        let first = layer.add_message_floaty(4, "Hello", 0, 0xFFFFFF, 2.0, None);
        assert_eq!(first, Some(1));
        let second = layer.add_message_floaty(5, "Again", 0, 0xFFFFFF, 2.0, None);
        assert_eq!(second, Some(2), "the counter carries on");
        let b = layer.pass(0.1, &Scripted::plate(true));
        assert_eq!(b.message_ids, [1, 2], "both callers' floaties are in the one layer");
    }
    {
        let mut layer = FloatyLayer::default();
        assert!(layer.stats.is_empty());
        assert!(layer.pass(0.1, &Scripted::plate(true)).is_empty(), "nothing queued");
        assert_eq!(layer.add_message_floaty(4, "Hello", 0, 0xFFFFFF, 2.0, None), Some(1));
    }
}

/// 0x0063C11A-0x0063C12E: with a stage told, the pixel is over the screen's size and times the stage's.
///
/// 0x0063C0FD: the scaling follows the projection with no test of its flag: a place behind the camera is scaled
/// too, and the flag goes back as the projection gave it.
///
/// 0x0063C0FD, 0x0063C103: no stage told, or a width or a height at 0 or below, each on its own, leaves the pixel.
#[test]
fn world_to_stage_0x0063c0a0_scales_by_the_stage_over_the_screen() {
    let screen = (1920.0, 1080.0);
    let told = Some((1024.0, 768.0));
    let centre = (960.0, 540.0);
    // (case, pixel, the projection's flag, the stage told, the place given back)
    let rows = [
        ("centre", centre, true, told, (512.0, 384.0, true)),
        ("far corner", (1920.0, 1080.0), true, told, (1024.0, 768.0, true)),
        ("origin", (0.0, 0.0), true, told, (0.0, 0.0, true)),
        ("behind the camera", centre, false, told, (512.0, 384.0, false)),
        ("no stage told", centre, true, None, (960.0, 540.0, true)),
        ("no stage told, behind", centre, false, None, (960.0, 540.0, false)),
    ];
    for (name, pixel, front, stage, want) in rows {
        assert_eq!(world_to_stage(pixel, front, stage, screen), want, "{name}");
    }
    for stage in [
        (0.0, 768.0),
        (1024.0, 0.0),
        (-1024.0, 768.0),
        (1024.0, -768.0),
        (0.0, 0.0),
    ] {
        assert_eq!(
            world_to_stage(centre, true, Some(stage), screen),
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

/// 0x0063C0C4: with no camera nothing is written, so the floaty has no place and is not shown, where the same
/// floaty with a camera is.
#[test]
fn world_to_stage_0x0063c0a0_no_camera_gives_no_place() {
    let mut layer = FloatyLayer::default();
    let id = layer.add_message_floaty(4, "Hello", 0, 0xFFFFFF, 5.0, None).unwrap();
    let blind = Scripted::blind();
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

/// 0x0063CDEF: the release queues the floaty's destroy (`QueueDestroy` 0x007647D0), once, after RemoveFloaty's hide
/// (0x0063DD48).
///
/// 0x0063CE01: the re-Init is given announce 0, so it queues no create (0x00764A66, 0x00764B05, 0x00764C78); the
/// release sends nothing for the id but its hide and destroy.
#[test]
fn release_floaty_0x0063cde0_queues_the_destroy_once_and_nothing_else() {
    let mut layer = FloatyLayer::default();
    let id = shown_icon(&mut layer);
    layer.show_floaty_icon(5, "");
    let b = layer.pass(0.1, &Still { shows: true });
    assert_eq!(b.hide_ids, [id]);
    assert_eq!(b.destroy_ids, [id]);
    assert!(!b.create_ids.contains(&id));
    assert!(!b.show_ids.contains(&id));
    assert!(!b.update_ids.contains(&id));
    assert!(!b.icon_ids.contains(&id));
}

/// The released floaty is out of the layer: no later frame updates, shows or hides it, a second removal finds
/// nothing to release (0x0063DD2D), and its id is never given again (the counter 0x00C343C4 only goes up).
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

/// 0x0063CE01 and `Floaty::Init` 0x00764580: nothing of a released floaty is carried into the next one, even the
/// owner's next of the same kind: it is not shown until its own update shows it, and its place is sent afresh.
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
    fn stats_if_changed(&self, owner: u32, sent: [i32; 4]) -> Option<Stats> {
        Still { shows: true }.stats_if_changed(owner, sent)
    }
    fn arrow(&self, owner: u32) -> Option<(i32, bool, (i32, i32))> {
        Still { shows: true }.arrow(owner)
    }
    fn progress(&self, owner: u32) -> Option<SubActionProgress> {
        Still { shows: true }.progress(owner)
    }
}

/// 0x00764591, 0x00764596: each floaty is its owner's (+0x10) and filed under its own id (+0x14): the place sent
/// for each id is its own owner's.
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

/// 0x00764599: a floaty starts not shown: nothing in the frame it is made, a show at its first update, and one that
/// its update never shows is never hidden.
///
/// 0x00764584-0x0076458E: the lifetime starts at -1.0 (0x00AE2E00), never running out: a floaty whose kind gives it
/// none (an icon, a stats floaty) is kept however long the frames.
///
/// 0x0076459C, 0x0076459F: a floaty starts neither expired nor dirty: in the frame it is made it is not removed and
/// no place is sent for it.
#[test]
fn floaty_init_0x00764580_starts_unshown_unexpired_clean_and_untimed() {
    {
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
    {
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
    {
        let mut layer = FloatyLayer::default();
        layer.show_floaty_icon(5, "PlotGiver");
        let b = layer.pass(0.1, &Still { shows: true });
        assert_eq!(b.create_ids.len(), 1);
        assert!(b.destroy_ids.is_empty(), "not expired");
        assert!(b.hide_ids.is_empty());
        assert!(b.update_ids.is_empty(), "not dirty: no place sent");
    }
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

/// `Floaty::Hide` (0x00764800) clears the shown byte (+0x18): a floaty hidden and then back on screen is shown
/// again.
///
/// `Floaty::Hide` (0x00764800) files the id (+0x14) in the hide batch on the pass the floaty goes off screen.
#[test]
fn hide_0x00764800_clears_the_shown_mark_and_queues_the_id() {
    {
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
    {
        let mut layer = FloatyLayer::default();
        layer.show_floaty_icon(5, "PlotGiver");
        layer.show_floaty_icon(6, "PlotGiver");
        let on = Still { shows: true };
        layer.pass(0.1, &on);
        let b = layer.pass(0.1, &on);
        assert_eq!(b.show_ids.len(), 2, "fixture: both shown");
        let b = layer.pass(0.1, &Still { shows: false });
        let mut hidden = b.hide_ids;
        hidden.sort();
        let mut shown = layer.floaties.keys().copied().collect::<Vec<_>>();
        shown.sort();
        assert_eq!(hidden, shown);
    }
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

/// 0x0063E7C9: a floaty still in the create list is passed over: not shown, not placed, its lifetime not counted
/// down even by a long frame; the next update places it.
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

/// 0x0063E6B4-0x0063E6D7 and 0x0063E93F-0x0063E95C: each owner's messages stack from N (the oldest) to 1 (the
/// newest), each owner on its own; a floaty that is no message has offset 0.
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

/// 0x0063E841: an expired message takes its owner's count down as it goes, so the newer messages keep the offset
/// counted without it in that update; the older ones were counted with it and drop at the next.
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

#[test]
fn queued_frames_append_every_field_and_only_emit_groups_with_ids() {
    use BatchArray::{Numbers, Strings};

    fn frame(offset: u8) -> Batch {
        let id = u32::from(offset);
        let value = i32::from(offset);
        let fraction = f32::from(offset);
        Batch {
            create_ids: vec![id + 1],
            create_symbols: vec![value - 2],
            destroy_ids: vec![id + 3],
            show_ids: vec![id + 4],
            hide_ids: vec![id + 5],
            update_ids: vec![id + 6],
            update_values: vec![fraction + 7.25],
            update_offsets: vec![value + 8],
            message_ids: vec![id + 9],
            message_strings: vec![format!("message{offset}")],
            message_styles: vec![value + 11],
            message_colours: vec![u32::MAX - id],
            message_durations: vec![fraction + 13.5],
            stats_ids: vec![id + 14],
            stats_flags: vec![value + 15],
            stats_names: vec![format!("name{offset}")],
            stats_current: vec![value + 17],
            stats_total: vec![value + 18],
            stats_ranks: vec![value + 19],
            icon_ids: vec![id + 20],
            icon_names: vec![format!("icon{offset}")],
            offscreen_ids: vec![id + 22],
            offscreen_types: vec![value + 23],
            offscreen_xs: vec![value + 24],
            offscreen_ys: vec![value + 25],
            status: vec![(format!("status{offset}"), id)],
            bars: vec![(id, fraction, offset != 0)],
        }
    }

    let mut batch = frame(0);
    batch.append(frame(100));
    assert_eq!(batch.status, [("status0".into(), 0), ("status100".into(), 100)]);
    assert_eq!(batch.bars, [(0, 0.0, false), (100, 100.0, true)]);
    let pair = |v| Numbers(vec![v, v + 100.0]);
    let text = |s: &str| Strings(vec![format!("{s}0"), format!("{s}100")]);
    let colours = Numbers(vec![f64::from(u32::MAX), f64::from(u32::MAX - 100)]);
    let expected = [
        ("FloatyLayer.BatchCreateIDs", pair(1.0)),
        ("FloatyLayer.BatchCreateSymbolIDs", pair(-2.0)),
        ("FloatyLayer.BatchDestroyIDs", pair(3.0)),
        ("FloatyLayer.BatchShowIDs", pair(4.0)),
        ("FloatyLayer.BatchHideIDs", pair(5.0)),
        ("FloatyLayer.BatchUpdateIDs", pair(6.0)),
        ("FloatyLayer.BatchUpdatePositionsScalesAlphas", pair(7.25)),
        ("FloatyLayer.BatchUpdateOffsets", pair(8.0)),
        ("FloatyLayer.BatchUpdateMessageIDs", pair(9.0)),
        ("FloatyLayer.BatchUpdateMessageStrings", text("message")),
        ("FloatyLayer.BatchUpdateMessageStyles", pair(11.0)),
        ("FloatyLayer.BatchUpdateMessageColours", colours),
        ("FloatyLayer.BatchUpdateMessageDurations", pair(13.5)),
        ("FloatyLayer.BatchUpdateStatsIDs", pair(14.0)),
        ("FloatyLayer.BatchUpdateStatsFlags", pair(15.0)),
        ("FloatyLayer.BatchUpdateStatsNames", text("name")),
        ("FloatyLayer.BatchUpdateStatsCurrentHealths", pair(17.0)),
        ("FloatyLayer.BatchUpdateStatsTotalHealths", pair(18.0)),
        ("FloatyLayer.BatchUpdateStatsRanks", pair(19.0)),
        ("FloatyLayer.BatchUpdateIconIDs", pair(20.0)),
        ("FloatyLayer.BatchUpdateIconNames", text("icon")),
        ("FloatyLayer.BatchUpdateOffscreenIDs", pair(22.0)),
        ("FloatyLayer.BatchUpdateOffscreenTypes", pair(23.0)),
        ("FloatyLayer.BatchUpdateOffscreenXs", pair(24.0)),
        ("FloatyLayer.BatchUpdateOffscreenYs", pair(25.0)),
    ];
    assert_eq!(batch.arrays(), expected);
    batch.create_ids.clear();
    assert_eq!(batch.arrays(), expected[2..]);
    batch.destroy_ids.clear();
    assert_eq!(batch.arrays(), expected[3..]);
    batch.show_ids.clear();
    assert_eq!(batch.arrays(), expected[4..]);
    batch.hide_ids.clear();
    assert_eq!(batch.arrays(), expected[5..]);
    batch.update_ids.clear();
    assert_eq!(batch.arrays(), expected[8..]);
    batch.message_ids.clear();
    assert_eq!(batch.arrays(), expected[13..]);
    batch.stats_ids.clear();
    assert_eq!(batch.arrays(), expected[19..]);
    batch.icon_ids.clear();
    assert_eq!(batch.arrays(), expected[21..]);
    batch.offscreen_ids.clear();
    assert!(batch.arrays().is_empty());

    let mut queued = Batch::default();
    queued.append(batch.clone());
    assert_eq!(queued, batch, "append must retain payloads even without IDs");
}

/// 0x0063F967: `ProcessBatchUpdates` follows when any array was set; with no array (nothing queued, or only the
/// direct calls: a status line, an action bar) there is none to set and no call.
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
///
/// 0x0063E5FA: until the movie is found nothing is updated and nothing emptied: what was queued meanwhile (a
/// create, a message, a removal) comes whole in the first update, and a batch not yet taken keeps the next ones
/// after it.
#[test]
fn update_0x0063e5b0_empties_the_lists_after_sending_and_keeps_them_until_the_movie_takes_them() {
    {
        let mut layer = FloatyLayer::default();
        let scene = Still { shows: true };
        layer.add_message_floaty(7, "Hello", 0, WHITE, 5.0, None);
        layer.show_floaty_icon(5, "PlotGiver");
        assert!(!layer.pass(0.1, &scene).is_empty());
        layer.pass(0.1, &scene);
        assert!(layer.pass(0.1, &scene).is_empty(), "sent once each");
    }
    {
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

/// A distant party member hidden by LOD (`scene.shown() == false`) must keep its `Kind::Offscreen` arrow instead of
/// destroying and re-creating it every frame (which both broke distant offscreen arrows and churned Flash every frame).
#[test]
fn hidden_distant_party_member_keeps_offscreen_arrow_without_churn() {
    let (mut h, ids) = host(2);
    let (hero, companion) = (ids[0], ids[1]);
    for o in [hero, companion] {
        crate::game::party::membership::set_follower_state(&mut h.w, o, crate::game::party::membership::ACTIVE);
    }
    h.members = crate::game::party::membership::members(&h.w);
    // Simulate companion standing on Hold > 85 m away, so LOD hid its scene visibility byte.
    h.w.place_mut(companion).unwrap().position = Vec3::new(100.0, 0.0, 0.0);
    show(&mut h.w, companion, false);

    let mut layer = FloatyLayer::default();
    let options = Choices::default();

    // Frame 1: creates the arrows.
    layer.markers(&h, false, &options);
    let arrow_id = layer.find(companion, Kind::Offscreen).expect("companion arrow created");
    let b1 = layer.pass(0.016, &FrameScene(&h));
    assert!(b1.create_ids.contains(&arrow_id));

    // Frame 2 & 3: arrow stays alive (same ID) with zero destroy/recreate churn and empty batches.
    layer.markers(&h, false, &options);
    assert_eq!(layer.find(companion, Kind::Offscreen), Some(arrow_id));
    let b2 = layer.pass(0.016, &FrameScene(&h));
    assert!(
        b2.is_empty(),
        "expected no destroy/recreate churn on frame 2, got {b2:?}"
    );

    layer.markers(&h, false, &options);
    assert_eq!(layer.find(companion, Kind::Offscreen), Some(arrow_id));
    let b3 = layer.pass(0.016, &FrameScene(&h));
    assert!(b3.is_empty(), "expected empty steady-state batch, got {b3:?}");

    // Destroying the companion still removes its arrow.
    h.w.destroy(companion);
    layer.markers(&h, false, &options);
    assert!(layer.find(companion, Kind::Offscreen).is_none());
}

/// `CCObject::SetVisible` (0x0069A950) updates plot and interaction markers without calling
/// `FloatyLayer::RemoveFloatiesOfOwner` (0x0063DD70, called only from `~CCObject` 0x0069A140): hiding an owner by LOD
/// clears its stats plate and plot icon, while preserving active damage/bark messages and action bars until destroyed.
#[test]
fn hidden_owner_clears_stats_and_plot_icon_but_preserves_messages_and_action_bar() {
    let (mut h, ids) = host(1);
    let c = ids[0];
    let hero = h.w.hero();
    h.w.put_in_area(hero, 1);
    *h.w.layout_origin_mut() = Some(Vec3::ZERO);
    crate::test_support::set_health(&mut h.w, c, 10.0);
    h.w.creature_data_mut(c).seen_by_party = true;
    h.w.standing_mut(c).unwrap().map_marker.plot_giver = true;
    h.w.ask_and_take(GameMode::Explore, true);

    let mut layer = FloatyLayer::default();
    let options = Choices {
        plot_assist: true,
        ..Choices::default()
    };
    layer.markers(&h, true, &options);
    let msg_id = layer.add_message_floaty(c, "25", STYLE_HIT, WHITE, 2.0, raised(&h, c));
    layer.ensure_bar(c);
    let bar_id = layer.find(c, Kind::ActionBar).expect("action bar created");
    assert!(layer.find(c, Kind::Stats).is_some(), "stats plate created");
    assert!(layer.find(c, Kind::Icon).is_some(), "plot icon created");

    show(&mut h.w, c, false);
    layer.markers(&h, true, &options);
    assert_eq!(layer.find(c, Kind::Stats), None, "stats plate cleared on hide");
    assert_eq!(layer.find(c, Kind::Icon), None, "plot icon cleared on hide");
    assert_eq!(layer.find(c, Kind::Message), msg_id, "message survives hide");
    assert_eq!(layer.find(c, Kind::ActionBar), Some(bar_id), "action bar survives hide");

    h.w.destroy(c);
    layer.markers(&h, true, &options);
    assert_eq!(layer.find(c, Kind::Message), None, "destroyed owner loses message");
    assert_eq!(layer.find(c, Kind::ActionBar), None, "destroyed owner loses action bar");
}
