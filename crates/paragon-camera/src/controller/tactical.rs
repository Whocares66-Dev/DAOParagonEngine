//! Tactical view focus tracking, party visibility checks, panning, pull-back, and combat keep-in-view.

use super::CameraController;
use super::input::Read;
use crate::camera_rig::CameraRig;
use crate::{
    BACK_FAR, CLOSE_VIEW_ZOOM, FOCUS_EASE_MIN_SECONDS, FOCUS_EASE_SECONDS, Frame, HOSTILE_MARGIN, MEMBER_MARGIN,
    MIN_WAY, NEAREST_START, NO_MARGIN, PAN_MIN_SQ, PAN_SPEED, PARTY_EASE, PARTY_PULL, PARTY_SNAP, SELECTED_MARGIN,
    ScreenProjector, Target, Vec3, get_view_blend, party_height,
};

impl CameraController {
    /// `UpdateFocus` (0x00771250), with a creature followed: the tactical step, the eases' step (`StepFocusEase`
    /// 0x0076FB60: the focus's ease toward the creature's place now, the height's ramp toward the pivot's height now),
    /// then the focus: the ease's value while it runs, else the creature's place plus the two offsets (`GetFocusOffset`
    /// 0x0076EBB0), its z under 0.5 of the zoom blended toward the party's height by the view's blend. The creature's
    /// place is kept as its last.
    pub(super) fn update_focus(&mut self, rig: &mut CameraRig, frame: &Frame, dt: f32) -> bool {
        let Some(target) = &frame.target else {
            return false;
        };
        let read_again = self.tactical_step(rig, frame, target, dt);
        self.focus_ease.to = target.place;
        self.focus_ease.update(dt);
        self.height_ramp.to = self.height;
        self.height_ramp.advance(dt);
        self.focus = if self.focus_ease.active {
            self.focus_ease.current
        } else {
            let mut focus = target.place + self.pan + self.drag;
            let z = self.zoom(rig);
            if z < CLOSE_VIEW_ZOOM {
                let t = get_view_blend(z);
                focus.z = (1.0 - t) * focus.z + self.party_height * t;
            }
            focus
        };
        self.target_was = target.place;
        read_again
    }

    /// `EaseTacticalHeight` (0x00770030): the party's height moves toward [`party_height`] by min(gap x dt / 0.33,
    /// gap), and is put on it within 1e-6; with no member it stays.
    pub(super) fn ease_tactical_height(&mut self, dt: f32, frame: &Frame) {
        if let Some(goal) = party_height(&frame.party.members) {
            let gap = goal - self.party_height;
            self.party_height = if gap.abs() < PARTY_SNAP {
                goal
            } else {
                self.party_height + gap.signum() * (gap.abs() / PARTY_EASE * dt).min(gap.abs())
            };
        }
    }

    /// `TacticalStep` (0x00771060): the party's height; nothing more while the focus's ease runs. With the setting at
    /// -1: whether the party is in view, the pull to the party, and when in view the pan's input, then the player's pan
    /// (the look button up, and the pan button down or a pan key or edge active) or the keeping in view. With the
    /// setting off -1, any focus offset left starts the ease back to the creature. Whether it read the input (the
    /// setting at -1, no ease and the party in view: [`super::Told::read_again`]).
    pub(super) fn tactical_step(&mut self, rig: &mut CameraRig, frame: &Frame, target: &Target, dt: f32) -> bool {
        self.ease_tactical_height(dt, frame);
        if self.focus_ease.active {
            return false;
        }
        if self.setting <= -1.0 {
            if self.pan_ease.active {
                let read = self.read_input(rig, frame, dt, true);
                if !frame.input.look && (frame.input.pan || read.pan_key) {
                    self.pan_ease.active = false;
                } else {
                    self.pan_ease.update(dt);
                    self.pan = self.pan_ease.current;
                    return false;
                }
            }
            let projector = ScreenProjector::new(rig, frame);
            let in_view = self.party_in_view_with(&projector, frame, target, None);
            self.pull_to_party(frame, in_view, dt);
            if in_view {
                let read = self.read_input(rig, frame, dt, true);
                if !frame.input.look && (frame.input.pan || read.pan_key) {
                    self.player_pan_with(rig, &projector, frame, target, &read, dt);
                } else {
                    self.keep_in_view_with(rig, &projector, frame, target);
                }
                return true;
            }
        } else if (self.pan + self.drag).length_squared() > 0.0 {
            // `EaseFocusBackToTarget` (0x0076F470): within 60 m the focus eases to the creature over
            // max(0.3, 0.6 x (1 - d / 60)) s; either way the pan is cleared.
            let d = (self.focus - target.place).length();
            if d <= BACK_FAR {
                let seconds = (FOCUS_EASE_SECONDS * (1.0 - d / BACK_FAR)).max(FOCUS_EASE_MIN_SECONDS);
                self.focus_ease.start(self.focus, target.place, seconds);
            }
            self.clear_pan();
        }
        false
    }

    /// `PartyInView` (0x00770230): whether the creature, or failing it any listed member, is on the screen with no
    /// margin (`ObjectScreenPosition` 0x0076EBE0). With a place offered for the focus, each is tested displaced by the
    /// flat way from the offered place to the focus, lengthened by its personal space and 0.5 m: the picture a camera
    /// moved to the offered place would show.
    fn party_in_view_with(
        &self,
        projector: &ScreenProjector,
        frame: &Frame,
        target: &Target,
        offered: Option<Vec3>,
    ) -> bool {
        let offered_way = offered.map(|offered| {
            let way = Vec3::new(self.focus.x - offered.x, self.focus.y - offered.y, 0.0);
            (way, way.length())
        });
        let shift = |space: f32| {
            offered_way.map_or(Vec3::ZERO, |(way, length)| {
                if length > MIN_WAY {
                    way * (1.0 + (space + MEMBER_MARGIN) / length)
                } else {
                    way
                }
            })
        };
        std::iter::once((target.place, target.space))
            .chain(frame.party.members.iter().map(|m| (m.place, m.space)))
            .any(|(place, space)| projector.contains(place + shift(space), NO_MARGIN))
    }

    #[cfg(test)]
    pub(super) fn party_in_view(&self, rig: &CameraRig, frame: &Frame, target: &Target, offered: Option<Vec3>) -> bool {
        let projector = ScreenProjector::new(rig, frame);
        self.party_in_view_with(&projector, frame, target, offered)
    }

    /// `PullToParty` (0x0076FDD0): with no pan kept (under 1e-6 squared) the speed is 0. Else, toward the member
    /// nearest the focus on the ground: the speed grows by 30 m/s a second while the party is out of view and falls by
    /// 900 to nothing while it is in, and the pan moves along the way from the focus to that member by the speed.
    pub(super) fn pull_to_party(&mut self, frame: &Frame, in_view: bool, dt: f32) {
        if self.pan.length_squared() < PAN_MIN_SQ {
            self.pull_speed = 0.0;
            return;
        }
        let Some(first) = frame.party.members.first() else {
            return;
        };
        self.pull_speed = if in_view {
            (self.pull_speed - PARTY_PULL * PARTY_PULL * dt).max(0.0)
        } else {
            self.pull_speed + PARTY_PULL * dt
        };
        if self.pull_speed <= 0.0 {
            return;
        }
        // Member 0 unless another is strictly nearer than it and than 65505 squared metres (0x0076FE46, 0x0076FECA).
        let (mut best, mut nearest) = (NEAREST_START, first.place);
        for member in &frame.party.members {
            let d = member.place - self.focus;
            let squared = d.x * d.x + d.y * d.y;
            if squared < best {
                best = squared;
                nearest = member.place;
            }
        }
        self.pan += (nearest - self.focus).normalized() * (self.pull_speed * dt);
    }

    /// The camera's forward and right on the ground (+0x110, +0x120, which `TacticalStep` makes each frame it pans):
    /// the orientation's y axis flattened and normalised, and its cross with up.
    fn flat_axes(rig: &CameraRig) -> (Vec3, Vec3) {
        let mut forward = rig.orientation.y_axis();
        forward.z = 0.0;
        let forward = forward.normalized();
        (forward, forward.cross(Vec3::new(0.0, 0.0, 1.0)))
    }

    /// `PlayerPan` (0x007703F0). Keys and edge: the kept offset moves along the camera's flat right and forward at 20
    /// m/s, each axis by itself. A middle drag that moved: on its first frame the anchor is the cursor less the pan's
    /// input, the cursor read as its axis pair, (-1, -1) where it has none; the anchor and the cursor are unprojected
    /// onto the horizontal plane through the focus, each hit zero where its ray runs along it, and the drag's offset is
    /// the first point less the second. Either way the kept offset takes the creature's move since last
    /// frame. The new offsets are kept only if the party would stay in view and the camera clear of the level
    /// (`PanClearsLevel` 0x0076F420: true in a level of rooms, else a sphere at the camera's place moved as the offsets
    /// move); otherwise the anchor becomes the cursor and the present drag is folded into the kept offset.
    fn player_pan_with(
        &mut self,
        rig: &CameraRig,
        projector: &ScreenProjector,
        frame: &Frame,
        target: &Target,
        read: &Read,
        dt: f32,
    ) {
        let (mut pan, mut drag, mut anchor) = (self.pan, self.drag, self.drag_anchor);
        if read.pan_key {
            let (forward, right) = Self::flat_axes(rig);
            let step = PAN_SPEED * dt;
            pan += right * (read.pan[0] * step) + forward * (step * read.pan[1]);
        } else if read.pan != [0.0; 2] {
            // `InputAxisPair(0x2B)` answers (-1, -1) with no cursor (`OnWindowMessage` 0x00414970), a pixel like another.
            let cursor = frame.input.cursor.unwrap_or([-1; 2]);
            let anchor = *anchor.get_or_insert([cursor[0] - read.pan[0] as i32, cursor[1] - read.pan[1] as i32]);
            // Both hits start at zero (0x007703F0), which a parallel `IntersectSegment` (0x004D4300) leaves.
            let ground = |pixel| (frame.ground_under)(pixel, self.focus.z).unwrap_or_default();
            let (held, under) = (ground(anchor), ground(cursor));
            drag = Vec3::new(held.x - under.x, held.y - under.y, 0.0);
        }
        pan.x += self.target_was.x - target.place.x;
        pan.y += self.target_was.y - target.place.y;
        let (offsets, present) = (pan + drag, self.pan + self.drag);
        let moved = Vec3::new(
            rig.place[0] + offsets.x - present.x,
            rig.place[1] + offsets.y - present.y,
            rig.place[2],
        );
        if self.party_in_view_with(projector, frame, target, Some(target.place + offsets))
            && (self.room_level || CameraRig::is_sphere_clear(&frame.around, moved, false))
        {
            self.pan = pan;
            self.drag = drag;
            self.drag_anchor = anchor;
        } else {
            self.drag_anchor = Some(frame.input.cursor.unwrap_or([-1; 2]));
            self.pan += self.drag;
            self.drag = Vec3::ZERO;
        }
    }

    #[cfg(test)]
    pub(super) fn player_pan(&mut self, rig: &CameraRig, frame: &Frame, target: &Target, read: &Read, dt: f32) {
        let projector = ScreenProjector::new(rig, frame);
        self.player_pan_with(rig, &projector, frame, target, read, dt);
    }

    /// `KeepInView` (0x00770BB0): a drag left over is folded into the kept offset and its anchor cleared. Then the kept
    /// offset takes the creature's flat move since last frame, so the view holds still, where a hostile target is in
    /// the centre (`IsHostileTargetInCentre` 0x00770A10: on the screen inside 33% of its width and height) and every
    /// selected member is on the screen inside a quarter of the width, if the creature moved along the camera's right,
    /// and of the height, if along its forward; or, failing that, where the creature itself is off the screen. Last,
    /// the kept offset is no longer than the creature's flat distance from the focus.
    fn keep_in_view_with(&mut self, rig: &CameraRig, projector: &ScreenProjector, frame: &Frame, target: &Target) {
        if self.drag_anchor.take().is_some() {
            self.pan += self.drag;
            self.drag = Vec3::ZERO;
        }
        let moved = Vec3::new(
            self.target_was.x - target.place.x,
            self.target_was.y - target.place.y,
            0.0,
        );
        let margins = |fraction: f32| {
            [
                (frame.client[0] * fraction).trunc(),
                (frame.client[1] * fraction).trunc(),
            ]
        };
        let mut holds = !projector.contains(target.place, NO_MARGIN);
        if !holds {
            let centre = margins(HOSTILE_MARGIN);
            if frame
                .party
                .hostile_targets
                .iter()
                .any(|&hostile| projector.contains(hostile, centre))
            {
                let margin = if moved.x == 0.0 && moved.y == 0.0 {
                    NO_MARGIN
                } else {
                    let (forward, right) = Self::flat_axes(rig);
                    let quarter = margins(SELECTED_MARGIN);
                    let along = |axis: Vec3| moved.project_onto(axis).length() > 0.0;
                    [
                        if along(right) { quarter[0] } else { 0.0 },
                        if along(forward) { quarter[1] } else { 0.0 },
                    ]
                };
                holds = frame
                    .party
                    .members
                    .iter()
                    .filter(|m| m.selected)
                    .all(|m| projector.contains(m.place, margin));
            }
        }
        if holds {
            self.pan += moved;
        }
        let (x, y) = (self.focus.x - target.place.x, self.focus.y - target.place.y);
        if self.pan.length_squared() > x * x + y * y {
            self.pan = Vec3::new(x, y, 0.0);
        }
    }

    #[cfg(test)]
    pub(super) fn keep_in_view(&mut self, rig: &CameraRig, frame: &Frame, target: &Target) {
        let projector = ScreenProjector::new(rig, frame);
        self.keep_in_view_with(rig, &projector, frame, target);
    }
}
