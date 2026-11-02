//! The tactical view (#336): the pan by the arrows, the screen's edge and the middle button's grab, the tests that hold
//! the view still or bring it back to the party, and the party's height the view looks at.
//!
//! The tactical view pans by the arrows, the screen's edge and the middle button's grab (`controls`); `place` keeps the
//! pan only while a party member stays on the screen and the camera clear of the level, pulls it back to the party, and
//! holds the view still where the game does (`tactical_step`: `PlayerPan` 0x007703F0, `KeepInView` 0x00770BB0,
//! `PullToParty` 0x0076FDD0; #336). Leaving the tactical view eases the focus back to the creature
//! (`EaseFocusBackToTarget` 0x0076F470).

use super::GameCamera;
use bevy::prelude::*;

/// How far under the party's highest member its height may be (0.25 x 20 m x cos 45: 0x00C0E00C, 0x00C0E014,
/// 0x00C0E034).
const PARTY_MARGIN: f32 = 0.25 * 20.0 * std::f32::consts::FRAC_1_SQRT_2;
/// ScreenEdgePanningPixels (DebugOptions' default, 0x006F9140).
const EDGE_PIXELS: f32 = 1.0;
pub(super) const PAN_SPEED: f32 = 20.0;
/// `0x00770230`'s margin past a member's radius toward the focus (0x00C0E024).
const MEMBER_MARGIN: f32 = 0.5;
/// `KeepInView`'s margins on the screen: a hostile target's, of the client's width and height (0x00C0E030), and a selected
/// member's along the way the creature moved (0x00C0E02C).
const HOSTILE_MARGIN: f32 = 0.33;
const SELECTED_MARGIN: f32 = 0.25;
/// `EaseFocusBackToTarget`: past this pan the focus is not eased, and the ease's length, max(0.3, 0.6 (1 - d / 60)) s
/// (0x00C0E048, 0x00C0E044).
const BACK_FAR: f32 = 60.0;
/// `PullToParty`'s acceleration (0x00C0E038), m/s².
const PARTY_PULL: f32 = 30.0;

/// Where the screen's edge pans (ReadInput 0x007EE515): x -1 within the pixels of the left edge, 1 of the right; y 1 of
/// the top, -1 of the bottom (in the window's physical pixels, as the game's client rectangle).
pub(super) fn edge_pan(at: Vec2, size: Vec2) -> Vec2 {
    let near = |v: f32, max: f32| {
        if v < EDGE_PIXELS {
            -1.0
        } else if v > max - EDGE_PIXELS - 1.0 {
            1.0
        } else {
            0.0
        }
    };
    Vec2::new(near(at.x, size.x), -near(at.y, size.y))
}

/// The game's ground (x, y) under a window point, on the horizontal plane at the game's height `z` (Bevy's y).
pub(super) fn ground_under(camera: &Camera, eye: &GlobalTransform, at: Vec2, z: f32) -> Option<Vec2> {
    let ray = camera.viewport_to_world(eye, at).ok()?;
    let t = ray.intersect_plane(Vec3::new(0.0, z, 0.0), InfinitePlane3d::new(Vec3::Y))?;
    let p = ray.get_point(t);
    Some(Vec2::new(p.x, -p.z))
}

/// The camera as `place` puts it this frame, for the tactical view's tests of a pan.
pub(super) struct View {
    /// The controlled creature's place (the game's).
    pub(super) at: Vec3,
    pub(super) height: f32,
    pub(super) radius: f32,
    pub(super) pitch: f32,
    pub(super) yaw: f32,
    pub(super) fov: f32,
    /// The client's size (`EclipseGame::GetClientRect`), pixels.
    pub(super) size: Vec2,
    /// The focus's height, the party's blend included.
    pub(super) focus_z: f32,
}

/// Who the tactical view's tests look at.
#[derive(Default)]
pub(super) struct Watched {
    /// The active party's places (party +0x234, `CollectActivePartyMembers` 0x00770E80), each with whether it is selected
    /// (party +0x184).
    pub(super) members: Vec<(Vec3, bool)>,
    /// `IsHostileTargetInCentre`'s creatures: of the members' attack targets (combat data +4), those active (+0x70's slot
    /// 0x6C) and hostile to the controlled creature (`IsObjectHostile` 0x0064B900).
    pub(super) hostile_targets: Vec<Vec3>,
}

impl View {
    /// The view (Bevy's space) of the camera at the focus (x, y) `focus`. The exe's tests ask the camera as it was last
    /// drawn, with the point moved instead: the same picture.
    fn camera(&self, focus: Vec2) -> Mat4 {
        let pivot = focus.extend(self.focus_z) + Vec3::Z * self.height;
        let eye = pivot
            + self.radius
                * Vec3::new(
                    self.pitch.sin() * self.yaw.cos(),
                    self.pitch.sin() * self.yaw.sin(),
                    self.pitch.cos(),
                );
        let bevy = |p: Vec3| Vec3::new(p.x, p.z, -p.y);
        Transform::from_translation(bevy(eye))
            .looking_at(bevy(pivot), Vec3::Y)
            .to_matrix()
            .inverse()
    }

    /// `PartyInView` (0x00770230) with the focus last at `last`: the controlled creature, or else some member, is on the
    /// screen (`ObjectScreenPosition` 0x0076EBE0, no margin). With no `trial`, as they stand. With a trial focus, on the
    /// camera moved to it, each pushed its radius and 0.5 m along the one way from the trial focus to the last.
    /// INFERRED (#169): a member's radius (its vslot 0x9C) taken as half a metre, as objects.rs takes apr_base's PERSPACE.
    fn party_in_view(&self, last: Vec2, trial: Option<Vec2>, members: &[(Vec3, bool)]) -> bool {
        let view = self.camera(trial.unwrap_or(last));
        let push = trial.map_or(Vec2::ZERO, |t| {
            let way = last - t;
            if way.length() > 1e-6 {
                way.normalize() * (0.5 + MEMBER_MARGIN)
            } else {
                Vec2::ZERO
            }
        });
        std::iter::once(self.at)
            .chain(members.iter().map(|m| m.0))
            .any(|m| self.on_screen(&view, m + push.extend(0.0), Vec2::ZERO))
    }

    /// `World::IsObjectOnScreen` (0x007C4D20): the game's point `p` is in front of the camera `view` and its pixel inside
    /// the client less the margins, pixels (`Rect::ContainsPointWithMargin` 0x0070A9B0: from the margin, up to short of
    /// the size less it).
    fn on_screen(&self, view: &Mat4, p: Vec3, margin: Vec2) -> bool {
        let v = view.transform_point3(Vec3::new(p.x, p.z, -p.y));
        if v.z >= 0.0 {
            return false;
        }
        let half = (self.fov / 2.0).tan();
        let aspect = self.size.x / self.size.y.max(1.0);
        let pixel = Vec2::new(
            (v.x / (-v.z * half * aspect) + 1.0) / 2.0 * self.size.x,
            (1.0 - v.y / (-v.z * half)) / 2.0 * self.size.y,
        );
        margin.x <= pixel.x
            && pixel.x < self.size.x - margin.x
            && margin.y <= pixel.y
            && pixel.y < self.size.y - margin.y
    }

    /// `KeepInView` (0x00770BB0), whether the view holds still as the creature moves by `moved` this frame (the pan taking
    /// it up), else follows. It holds where a member's attack target hostile to the creature is on the screen inside 33% of
    /// the width and height (`IsHostileTargetInCentre` 0x00770A10) and every selected member inside a quarter of the width
    /// if the creature moved along the camera's right, of the height if along its forward. Otherwise (the first test
    /// failing, or the second) it holds only where the creature is off the screen.
    fn keeps_still(&self, focus: Vec2, moved: Vec2, watched: &Watched) -> bool {
        let view = self.camera(focus);
        let margins = |fraction: f32| (self.size * fraction).trunc();
        let hostile = margins(HOSTILE_MARGIN);
        if watched
            .hostile_targets
            .iter()
            .any(|t| self.on_screen(&view, *t, hostile))
        {
            let forward = -Vec2::new(self.yaw.cos(), self.yaw.sin());
            let right = Vec2::new(forward.y, -forward.x);
            let quarter = margins(SELECTED_MARGIN);
            let margin = Vec2::new(
                if moved.dot(right).abs() > 0.0 { quarter.x } else { 0.0 },
                if moved.dot(forward).abs() > 0.0 { quarter.y } else { 0.0 },
            );
            if watched
                .members
                .iter()
                .filter(|m| m.1)
                .all(|m| self.on_screen(&view, m.0, margin))
            {
                return true;
            }
        }
        !self.on_screen(&view, self.at, Vec2::ZERO)
    }
}

/// The tactical view's step after the frame's pan input (`CameraControllerExplore::TacticalStep` 0x00771060), on
/// `GameCamera::pan` (the controller's offset +0x100 with the grab's +0xF0 folded in) from where the last step kept it:
/// - not while the focus's ease runs (+0x188); with the setting off the far end, a pan is given up to the ease back
///   (`EaseFocusBackToTarget` 0x0076F470): over max(0.3, 0.6 (1 - d / 60)) s from the focus to the creature, at once past
///   60 m.
/// - `PullToParty` (0x0076FDD0): with a pan, when no member is on the screen its speed grows 30 m/s² (0x00C0E038), else
///   falls 900 m/s² to nothing; while it runs the pan moves toward the member nearest the focus (in x and y).
/// - only while a member is on the screen (`PartyInView` 0x00770230): `PlayerPan` (0x007703F0) when the player pans, which
///   holds the view against the creature's move and keeps the result when the moved camera still shows a member, or drops
///   the frame's pan and starts a grab again at the cursor; otherwise `KeepInView` (0x00770BB0, [`View::keeps_still`]).
///   Then the pan is no longer than the creature's distance from where the focus was (0x00770DDB), so a creature
///   walking toward a panned focus leaves the view where it is.
///
/// Not yet: `PlayerPan`'s second test, the moved camera clear of the level by a 0.25 m sphere (`0x0076F420` →
/// `0x006C28B0` → `0x006493E0`, the scene's query slot 0x30 under mask 0x1024). Asked of Paragon's collision scene (a
/// zero-length capsule sweep) it answered "touching" at every tactical camera place in Ostagar's camp, where the game
/// pans freely, so that slot's query is not yet the one Paragon has (#336).
pub(super) fn tactical_step(game: &mut GameCamera, view: &View, watched: &Watched, dt: f32) {
    let at = view.at.truncate();
    let wanted = game.pan;
    game.pan = game.pan_kept;
    if game.easing.is_some() {
        return;
    }
    let last = game.focus.map_or(at + game.pan, Vec3::truncate);
    if game.zoom_goal > -1.0 {
        if game.pan.length_squared() > 0.0 {
            let d = game.pan.length();
            if d <= BACK_FAR
                && let Some(focus) = game.focus
            {
                game.easing = Some((focus, 0.0, (0.6 * (1.0 - d / BACK_FAR)).max(0.3)));
            }
            game.clear_pan();
        }
        return;
    }
    let visible = view.party_in_view(last, None, &watched.members);
    if game.pan.length_squared() < 1e-6 {
        game.pull_party = 0.0;
    } else {
        game.pull_party = if visible {
            (game.pull_party - PARTY_PULL * PARTY_PULL * dt).max(0.0)
        } else {
            game.pull_party + PARTY_PULL * dt
        };
        // Measured from last frame's focus (+0x70) and normalised in 3D (0x0076FDD0); the pan takes x and y.
        let focus = game.focus.unwrap_or_else(|| (at + game.pan).extend(view.focus_z));
        let nearest = watched.members.iter().min_by(|a, b| {
            (a.0 - focus)
                .length_squared()
                .total_cmp(&(b.0 - focus).length_squared())
        });
        if game.pull_party > 0.0
            && let Some(m) = nearest
        {
            game.pan += (m.0 - focus).normalize_or_zero().truncate() * game.pull_party * dt;
        }
    }
    if visible {
        let moved = game.target_was.map_or(Vec2::ZERO, |was| was - at);
        if game.panning {
            let trial = game.pan + (wanted - game.pan_kept) + moved;
            if view.party_in_view(last, Some(at + trial), &watched.members) {
                game.pan = trial;
                if let Some(grab) = &mut game.grab {
                    grab.1 += moved;
                }
            } else {
                game.grab = None;
            }
        } else {
            if view.keeps_still(last, moved, watched) {
                game.pan += moved;
            }
            let to_last = last - at;
            if game.pan.length_squared() > to_last.length_squared() {
                game.pan = to_last;
            }
        }
    }
    game.pan_kept = game.pan;
}

/// The party's height the tactical view looks at (0x00770030): max(the highest member's z less [`PARTY_MARGIN`], the
/// members' mean z); none without members.
pub(super) fn party_height(members: &[Vec3]) -> Option<f32> {
    if members.is_empty() {
        return None;
    }
    let top = members.iter().map(|m| m.z).fold(f32::MIN, f32::max);
    let mean = members.iter().map(|m| m.z).sum::<f32>() / members.len() as f32;
    Some((top - PARTY_MARGIN).max(mean))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{FAR_RADIUS, FOV_TACTICAL, TACTICAL_HEIGHT, TACTICAL_PITCH};

    /// The tactical view's party height (0x00770030): a member high above takes it up to its height less 3.54 m, never
    /// under the members' mean; no members, none.
    #[test]
    fn the_party_height_is_the_highest_less_the_margin_never_under_the_mean() {
        let ground = [Vec3::new(0.0, 0.0, 0.0), Vec3::new(2.0, 0.0, 0.0)];
        assert_eq!(party_height(&ground), Some(0.0));
        let ledge = [Vec3::ZERO, Vec3::new(2.0, 0.0, 10.0)];
        assert!((party_height(&ledge).unwrap() - (10.0 - 3.5355)).abs() < 1e-3);
        let step = [Vec3::ZERO, Vec3::new(2.0, 0.0, 2.0)];
        assert_eq!(party_height(&step), Some(1.0));
        assert_eq!(party_height(&[]), None);
    }

    fn tactical_view(at: Vec3) -> View {
        View {
            at,
            height: TACTICAL_HEIGHT,
            radius: FAR_RADIUS,
            pitch: TACTICAL_PITCH.to_radians(),
            yaw: 0.0,
            fov: FOV_TACTICAL.to_radians(),
            size: Vec2::new(1600.0, 900.0),
            focus_z: at.z,
        }
    }

    fn tactical_camera() -> GameCamera {
        GameCamera {
            zoom: -1.0,
            zoom_goal: -1.0,
            ..GameCamera::default()
        }
    }

    /// A view straight down the tactical camera's yaw from 20 m: the creature at the origin is on the screen, a point 60 m
    /// off is not; with no member on the screen the pan is pulled back toward the party, faster each frame (#336).
    #[test]
    fn the_tactical_pan_comes_back_to_the_party() {
        let view = tactical_view(Vec3::ZERO);
        let party = [(Vec3::ZERO, true)];
        assert!(view.party_in_view(Vec2::ZERO, None, &party));
        assert!(!view.party_in_view(Vec2::new(0.0, 60.0), None, &party));
        let watched = Watched {
            members: party.to_vec(),
            hostile_targets: vec![],
        };
        let mut game = tactical_camera();
        game.pan = Vec2::new(0.0, 60.0);
        game.pan_kept = game.pan;
        let mut last = game.pan.length();
        for _ in 0..30 {
            game.focus = Some(game.pan.extend(0.0));
            tactical_step(&mut game, &view, &watched, 1.0 / 30.0);
            assert!(game.pan.length() < last);
            last = game.pan.length();
        }
        // A pan that would leave every member off the screen is not kept.
        let mut game = tactical_camera();
        game.focus = Some(Vec3::ZERO);
        game.pan = Vec2::new(0.0, 80.0);
        game.panning = true;
        tactical_step(&mut game, &view, &watched, 1.0 / 30.0);
        assert_eq!(game.pan, Vec2::ZERO);
    }

    /// `KeepInView` (0x00770BB0): with no hostile target on the screen a creature on the screen is followed (the pan stays),
    /// where the old rule brought the pan back only when it left the screen.
    #[test]
    fn the_view_follows_a_creature_on_the_screen() {
        let was = Vec2::new(-1.0, 0.0);
        let at = Vec3::ZERO;
        let view = tactical_view(at);
        let watched = Watched {
            members: vec![(at, true)],
            hostile_targets: vec![],
        };
        let mut game = tactical_camera();
        game.pan = Vec2::new(0.0, 3.0);
        game.pan_kept = game.pan;
        game.target_was = Some(was);
        game.focus = Some((was + game.pan).extend(0.0));
        tactical_step(&mut game, &view, &watched, 1.0 / 30.0);
        assert_eq!(game.pan, Vec2::new(0.0, 3.0));
    }

    /// `KeepInView`: a hostile target near the screen's middle and the selected members inside the margins hold the view still
    /// as the creature moves; the target out toward the edge (past 33%) lets it follow again.
    #[test]
    fn a_hostile_target_in_the_centre_holds_the_view() {
        let was = Vec2::new(-1.0, 0.0);
        let view = tactical_view(Vec3::ZERO);
        let step = |target: Vec3| {
            let mut game = tactical_camera();
            game.target_was = Some(was);
            game.focus = Some(was.extend(0.0));
            let watched = Watched {
                members: vec![(Vec3::ZERO, true)],
                hostile_targets: vec![target],
            };
            tactical_step(&mut game, &view, &watched, 1.0 / 30.0);
            game.pan
        };
        // On the focus: the pan takes up the move, the focus staying where it was.
        assert_eq!(step(Vec3::new(-1.0, 0.0, 0.0)), was);
        // Far along the camera's right, on the screen and outside the 33% margin: followed.
        assert_eq!(step(Vec3::new(-1.0, 8.5, 0.0)), Vec2::ZERO);
        assert!(view.on_screen(&view.camera(was), Vec3::new(-1.0, 8.5, 0.0), Vec2::ZERO));
    }

    /// `KeepInView`: a creature off the screen, with another member still on it, does not pull the view: the pan takes up
    /// its move, capped at its distance from where the focus was.
    #[test]
    fn a_creature_off_the_screen_leaves_the_view_where_it_is() {
        let at = Vec3::new(0.0, 40.0, 0.0);
        let was = Vec2::new(0.0, 39.0);
        let view = tactical_view(at);
        let watched = Watched {
            members: vec![(at, true), (Vec3::ZERO, false)],
            hostile_targets: vec![],
        };
        let mut game = tactical_camera();
        game.pan = Vec2::new(0.0, -39.0);
        game.pan_kept = game.pan;
        game.target_was = Some(was);
        game.focus = Some(Vec3::ZERO);
        tactical_step(&mut game, &view, &watched, 1.0 / 30.0);
        assert_eq!(game.pan, Vec2::new(0.0, -40.0));
    }

    /// `EaseFocusBackToTarget`: leaving the far end gives a pan up to an ease of the focus; past 60 m it cuts.
    #[test]
    fn leaving_the_tactical_view_eases_a_pan_back() {
        let view = tactical_view(Vec3::ZERO);
        let watched = Watched::default();
        let mut game = tactical_camera();
        game.zoom_goal = 0.5;
        game.pan = Vec2::new(30.0, 0.0);
        game.pan_kept = game.pan;
        game.focus = Some(Vec3::new(30.0, 0.0, 0.0));
        tactical_step(&mut game, &view, &watched, 1.0 / 30.0);
        assert_eq!(game.pan, Vec2::ZERO);
        let (from, _, length) = game.easing.unwrap();
        assert_eq!(from, Vec3::new(30.0, 0.0, 0.0));
        assert!((length - 0.3).abs() < 1e-5);
        game.easing = None;
        game.pan = Vec2::new(70.0, 0.0);
        game.pan_kept = game.pan;
        tactical_step(&mut game, &view, &watched, 1.0 / 30.0);
        assert_eq!(game.pan, Vec2::ZERO);
        assert!(game.easing.is_none());
    }

    /// ReadInput's edge (0x007EE515): within a pixel of the left or the top edge, -1 x and +1 y; of the right or the
    /// bottom, +1 x and -1 y; elsewhere nothing.
    #[test]
    fn the_screens_edge_pans_within_a_pixel() {
        let size = Vec2::new(1920.0, 1080.0);
        assert_eq!(edge_pan(Vec2::new(0.0, 500.0), size), Vec2::new(-1.0, 0.0));
        assert_eq!(edge_pan(Vec2::new(1919.0, 500.0), size), Vec2::new(1.0, 0.0));
        assert_eq!(edge_pan(Vec2::new(900.0, 0.0), size), Vec2::new(0.0, 1.0));
        assert_eq!(edge_pan(Vec2::new(900.0, 1079.0), size), Vec2::new(0.0, -1.0));
        assert_eq!(edge_pan(Vec2::new(1.0, 1.0), size), Vec2::ZERO);
        assert_eq!(edge_pan(Vec2::new(1918.0, 1078.0), size), Vec2::ZERO);
        assert_eq!(edge_pan(Vec2::new(0.0, 0.0), size), Vec2::new(-1.0, 1.0));
    }
}
