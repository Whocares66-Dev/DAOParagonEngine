//! `CutscenePlayer`: its actors' order, its clock, its states, the skip, the henchman's actions, the teardown.

use crate::conversation::cutscene::actions::ActionKind;
use crate::conversation::cutscene::actions::MOVIE_EXTENSION;
use crate::conversation::cutscene::actor::set_stage_place;
use crate::conversation::cutscene::actor_realign::SEEK_NEAR;
use crate::math::Quat;
use crate::math::Vec3;

/// The times a step advances through (`CutscenePlayer::CollectStepTimes` 0x007DA0F0 over `Actor::CollectStepTimes` 0x007D8B00):
/// each action's start and stop that lies in [`before`, `t`], once each in the order met, then the `extra` times (an actor's
/// follower pose's end, `+0x4D8 + +0x4D0` (the pose's start, read from the file by the constructor 0x007DFC60, and its clip's length, which
/// `UpdateFollowerAniHack` 0x007D6140 sets) while it has a pose (+0x450) and a positive length: 0x007D8CED; [`follower_pose_end`]), the whole sorted
/// ascending, and `t` itself added when there is none or the last is more than 1e-4 ([`SEEK_NEAR`], a double, the sum not
/// rounded to a float) below it. `before` is the window's start ([`step_window_start`]). `intervals` are the actions'
/// (start, stop). `substeps` are the 1/30 s times a seeking step's head-tracking actions add ([`seek_substeps`]), kept as they come, not
/// limited to the window or sorted before the sort here (0x007D8DF0..0x007D8E8A push them without the window's test).
pub fn step_times(
    intervals: impl IntoIterator<Item = (f32, f32)>,
    extra: impl IntoIterator<Item = f32>,
    substeps: &[f32],
    before: f32,
    t: f32,
) -> Vec<f32> {
    let mut times: Vec<f32> = Vec::new();
    // `Actor::CollectStepTimes` (0x007D8B00) takes a time at the step before too: `prev <= x` (FCOMPP of prev against x,
    // `TEST AH, 0x41` / `JP` at 0x007D8B5C, 0x007D8C48 and 0x007D8D20 let equality through), then `x <= time` (`TEST AH, 0x1`
    // at 0x007D8B96, 0x007D8C80 and 0x007D8D2C); a NaN passes neither.
    let mut add = |x: f32| {
        if before <= x && x <= t && !times.contains(&x) {
            times.push(x);
        }
    };
    for (start, stop) in intervals {
        add(start);
        add(stop);
    }
    extra.into_iter().for_each(&mut add);
    for &x in substeps {
        if !times.contains(&x) {
            times.push(x);
        }
    }
    times.sort_by(f32::total_cmp);
    // `FADD double [0x00B10B98]` at 0x007DA1B7, the sum compared unrounded with `t` (`FCOMPP`, `TEST AH, 0x41` at 0x007DA1C6).
    if times
        .last()
        .is_none_or(|&last| f64::from(last) + SEEK_NEAR < f64::from(t))
    {
        times.push(t);
    }
    times
}

/// Where a step's window starts (`CutscenePlayer::CollectStepTimes` 0x007DA0F0, 0x007DA145..0x007DA154): the time less the
/// step's seconds (`Step`'s `dt`, the clock's [`ClockStep::dt`]), rounded to a float, which each actor's `CollectStepTimes`
/// (0x007D8B00) is given as the time before ([`step_times`]' `before`). A cut's first step is by none (the clock's warm-up,
/// [`Clock::update`]), so its window is its time alone.
pub fn step_window_start(t: f32, dt: f32) -> f32 {
    t - dt
}

/// `CutscenePlayer::FindActorById` (0x007D0470): the first actor whose id is `id`.
pub fn find_actor_by_id(ids: &[i32], id: i32) -> Option<usize> {
    ids.iter().position(|&a| a == id)
}

/// `CutscenePlayer::FindActorByTag` (0x007D0510): the first actor whose tag is `tag` (exact).
pub fn find_actor_by_tag(tags: &[&str], tag: &str) -> Option<usize> {
    tags.iter().position(|&a| a == tag)
}

/// `CutscenePlayer::FindActorJumpedToPlaceAt` (0x007D0360): of the actors' JumpToPlace (25) actions with this tag that began by
/// `time` (start <= time), the actor whose action ends the latest (its stop at or past the best so far, from 0, so a later actor
/// wins a tie). `jumps[a]` are actor `a`'s (tag, start, stop).
pub fn find_actor_jumped_to_place_at(jumps: &[Vec<(&str, f32, f32)>], tag: &str, time: f32) -> Option<usize> {
    let (mut best, mut found) = (0.0f32, None);
    for (a, actor) in jumps.iter().enumerate() {
        for &(t, start, stop) in actor {
            if t == tag && start <= time && best <= stop {
                best = stop;
                found = Some(a);
            }
        }
    }
    found
}

/// `CutscenePlayer::MoveHenchmanActorsToEnd` (0x007D7E00): the actors whose tag starts `HENCHMAN ` go to the end of the list in
/// their order, and those moved are then put in ascending order of the tenth character of the tag (the number; 0 for a tag no
/// longer than nine characters), a smaller one swapped to the front of the rest as the exe's double loop does.
pub fn move_henchman_actors_to_end(tags: &[String]) -> Vec<usize> {
    let key = |i: usize| tags[i].encode_utf16().nth(9).unwrap_or(0);
    let (mut order, mut henchmen): (Vec<usize>, Vec<usize>) = (Vec::new(), Vec::new());
    for (i, tag) in tags.iter().enumerate() {
        if tag.starts_with("HENCHMAN ") {
            henchmen.push(i);
        } else {
            order.push(i);
        }
    }
    for i in 0..henchmen.len() {
        for j in i + 1..henchmen.len() {
            if key(henchmen[j]) < key(henchmen[i]) {
                henchmen.swap(i, j);
            }
        }
    }
    order.extend(henchmen);
    order
}

/// `CutscenePlayer::MoveCrustActorsToEnd` (0x007D80A0): the actors with a crust parent (+0x508 not -1) go to the end of the list
/// in their order.
pub fn move_crust_actors_to_end(has_crust: &[bool]) -> Vec<usize> {
    let (mut order, crust): (Vec<usize>, Vec<usize>) = (0..has_crust.len()).partition(|&i| !has_crust[i]);
    order.extend(crust);
    order
}

/// `CutscenePlayer::SortActors` (0x007E2D70): the actors in an order where each follows the actors it depends on
/// (`Actor::CollectDependencies` 0x007D7180: a LinkToActor's target; `deps[a]` are the indices actor `a` waits for), each
/// round taking the first actor with none left and removing it from the rest's lists; then the first actor with the flag at
/// +0x24 is moved to the front. The exe walks a map keyed by the actors' addresses, so the order of independent actors is
/// INFERRED as the list's (0x007E2DFD: the map's key is the actor's address, a runtime value); a cycle takes the first remaining
/// entry in that order (0x007E2ECB).
pub fn sort_actors(deps: &[Vec<usize>], first_flag: &[bool]) -> Vec<usize> {
    let mut left: Vec<usize> = (0..deps.len()).collect();
    let mut waiting: Vec<Vec<usize>> = deps.to_vec();
    let mut order = Vec::with_capacity(deps.len());
    while !left.is_empty() {
        let at = left.iter().position(|&a| waiting[a].is_empty()).unwrap_or(0);
        let a = left.remove(at);
        order.push(a);
        for w in &mut waiting {
            w.retain(|&d| d != a);
        }
    }
    if let Some(at) = order.iter().position(|&a| first_flag[a]) {
        let a = order.remove(at);
        order.insert(0, a);
    }
    order
}

/// What each actor waits for in [`sort_actors`] (`Actor::CollectDependencies` 0x007D7180): the actor its camera aims at
/// (`CameraTarget`, field 5209 read into +0x80 at 0x007E01FD, where it is not -1), then the target of each of its LinkToActor
/// actions (`ActionLinkToActor::CollectDependencies` 0x007D7210, the one action that adds any), each found by id
/// (`FindActorById` 0x007D0470, the first of that id); an id no actor has adds nothing. `ids[a]` is actor `a`'s id,
/// `camera_targets[a]` its camera target and `links[a]` its LinkToActor actions' targets, in its actions' order.
pub fn actor_dependencies(ids: &[i32], camera_targets: &[Option<i32>], links: &[Vec<i32>]) -> Vec<Vec<usize>> {
    (0..ids.len())
        .map(|a| {
            camera_targets[a]
                .iter()
                .chain(&links[a])
                .filter_map(|&id| find_actor_by_id(ids, id))
                .collect()
        })
        .collect()
}

/// The order a cut's actors are bound in, as the player's list (+0x1CC) stands when its state 1 binds them (`CutscenePlayer::
/// Update` 0x007E3D30, state 0 at 0x007E3DD8 and 0x007E3DDF): [`move_henchmen_to_end`], then [`move_crust_to_end`] over what
/// that left. `tags[a]` is actor `a`'s mapping tag and `has_crust[a]` whether it has a crust parent; each answer is a list of
/// the actors' indices.
pub fn bind_order(tags: &[String], has_crust: &[bool]) -> Vec<usize> {
    let moved = move_henchman_actors_to_end(tags);
    let crust: Vec<bool> = moved.iter().map(|&a| has_crust[a]).collect();
    move_crust_actors_to_end(&crust).into_iter().map(|i| moved[i]).collect()
}

/// The order a cut's actors are stepped in: [`sort_actors`] over the bind order, once the binds are done and nothing is pending
/// (state 1, 0x007E3F45), before any step. Every step advances the actors in this order (`CutscenePlayer::Step` 0x007DD4C0
/// walks +0x1CC), so where two set the same thing at one time (the active camera, the subtitle, the fog) the later one's
/// stands, and a linked actor reads its target's place after the target has moved. `deps[a]` and `master[a]` are actor
/// `a`'s ([`actor_dependencies`]; `Master`, field 5223 read into +0x24 at 0x007DFFE1).
pub fn step_order(bind: &[usize], deps: &[Vec<usize>], master: &[bool]) -> Vec<usize> {
    let position = |a: usize| bind.iter().position(|&b| b == a);
    let waits: Vec<Vec<usize>> = bind
        .iter()
        .map(|&a| deps[a].iter().filter_map(|&d| position(d)).collect())
        .collect();
    let first: Vec<bool> = bind.iter().map(|&a| master[a]).collect();
    sort_actors(&waits, &first).into_iter().map(|i| bind[i]).collect()
}

/// A cut player's clock (`CutscenePlayer::Update` 0x007E3D30, state 3 while the area's chunk queue is empty): the seconds
/// accumulated (+0x10), the time shown on the cut's frames (+0xC), whether it has reached its last frame (+0x18), the warm-up
/// count (+0x114), the frames a second (+0x4), the last frame (+0x14) and the seek target (+0x1B0, 0 for none).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clock {
    pub acc: f32,
    pub t: f32,
    pub ended: bool,
    warm_up: u32,
    pub fps: f32,
    last_frame: i32,
    seek_target: f32,
}

/// What one update of the clock answers: the seconds `Step` goes through, its `playAll` flag (0x007E43F8: `local_64`), and
/// whether the update ran a seek (every actor's `ResetActions` and the voice state +0xE8 cleared, 0x007E4306 not taken).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClockStep {
    pub dt: f32,
    pub play_all: bool,
    pub reset: bool,
}

impl Clock {
    /// The clock of a cut loaded (`CutscenePlayer::Load` 0x007E1910): the last frame is the frames a second times the run time,
    /// truncated (`_ftol2_sse` at 0x007E1B27, stored at 0x007E1B38).
    pub fn new(fps: f32, run_time: f32) -> Self {
        Clock {
            acc: 0.0,
            t: 0.0,
            ended: false,
            warm_up: 0,
            fps,
            last_frame: (f64::from(fps) * f64::from(run_time)) as i32,
            seek_target: 0.0,
        }
    }

    /// One update (state 3, 0x007E42BB): the first steps by none with `playAll` false (0x007E43CC: the count to 1), the second
    /// by none and takes the seconds so far (0x007E42D9: the count to 2), and every later one adds the frame's seconds
    /// (0x007E42EB). From the second on, a seek target above the seconds (0x007E4306 not taken) makes them the target, resets
    /// the actors and steps with `playAll` false; the target is then cleared (0x007E4377). The frame shown is the nearest to the
    /// seconds (`_ftol2_sse` of `acc * fps + 0.5`, 0x007E438C, the half at 0x00AE70F8); until the clock has ended a frame at or
    /// past the last is the last, and the clock ends there (0x007E439F, 0x007E43A6). Once it has ended nothing clamps it: a cut
    /// held at its end (+0x110, a line's cut) runs on past its last frame. The step's seconds are the time shown less the time
    /// before (0x007E43C1).
    pub fn update(&mut self, dt: f32) -> ClockStep {
        let dt = match self.warm_up {
            0 => {
                self.warm_up = 1;
                return ClockStep {
                    dt: 0.0,
                    play_all: false,
                    reset: false,
                };
            }
            1 => {
                // `mov [esi+0x114], 2` in `CutscenePlayer::Update` 0x007E3D30.
                self.warm_up = 2;
                0.0
            }
            _ => dt,
        };
        self.acc += dt;
        let mut play_all = true;
        let mut reset = false;
        // `fcompp` of the seconds against +0x1B0 at 0x007E42FF, `jnz` at 0x007E4306.
        if self.acc < self.seek_target {
            self.acc = self.seek_target;
            play_all = false;
            reset = true;
        }
        self.seek_target = 0.0;
        // `fadd qword [0x00AE70F8]` (0.5) at 0x007E438C, then `_ftol2_sse`.
        let mut frame = (f64::from(self.acc) * f64::from(self.fps) + 0.5) as i32;
        if !self.ended && frame >= self.last_frame {
            frame = self.last_frame;
            self.ended = true;
        }
        let t = frame as f32 / self.fps;
        let step = t - self.t;
        self.t = t;
        ClockStep {
            dt: step,
            play_all,
            reset,
        }
    }

    /// `CutscenePlayer::SeekToNextSkipMarker` (0x007CF2E0): the first marker (the skip markers' starts, in order) the seconds
    /// have not reached (`acc < marker`, 0x007CF31A) becomes the seek target (+0x1B0, stored at 0x007CF340), and the next
    /// update goes there; false when there is none.
    pub fn seek_to_next_skip_marker(&mut self, markers: &[f32]) -> bool {
        match markers.iter().copied().find(|&m| self.acc < m) {
            Some(m) => {
                self.seek_target = m;
                true
            }
            None => false,
        }
    }
}

/// A cutscene player's state numbers (`CutscenePlayer` +0x94): 3 playing, 5 seeking fast, 6 failed to load, 7 ending.
pub const STATE_PLAYING: u32 = 3;
pub const STATE_SEEKING: u32 = 5;
pub const STATE_FAILED: u32 = 6;
pub const STATE_ENDING: u32 = 7;
/// The state `CutscenePlayer::Load` (0x007E1910) leaves a cut that loaded in (the store at 0x007E21DF).
pub const STATE_LOADED: u32 = 0;

/// Part of `CutscenePlayer::Load` (0x007E1910): the state (+0x94) a load ends in. A cut whose area-required byte (field 5019,
/// 0x139B, 1 where unwritten, read at 0x007E1A0F) is set fails where no area is current ([`STATE_FAILED`], 0x007E1A21) and
/// reads nothing more; any other loads ([`STATE_LOADED`]).
pub fn load_state(area_required: bool, area_current: bool) -> u32 {
    if area_required && !area_current {
        STATE_FAILED
    } else {
        STATE_LOADED
    }
}

/// What `CutscenePlayer::Skip` (0x007CD0F0) writes: bit 1 of the flags byte (+0x99) cleared, the state set to ending (7), and
/// the skipped flag (+0x119) set when the cut's run time (+8, `CutscenePlayer::Load` 0x007E1ABF: the last frame is the frames a
/// second times it, 0x007E1B24) is at or before the time shown (+0xC). `CutscenePlayer::Start` (0x007CD0D0) clears it
/// (0x007CD0E1); Skip never does. It is called by a script cutscene's skip with no marker left (0x00691E3F) and by
/// `CutscenePlayer::Update` once the clock has ended, for a cut not held at its end (+0x110 clear, 0x007E440B-0x007E441C).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SkipEffect {
    pub clear_flag_bit_1: bool,
    pub state: u32,
    pub set_skipped: bool,
}

pub fn skip(start: f32, now: f32) -> SkipEffect {
    SkipEffect {
        clear_flag_bit_1: true,
        state: STATE_ENDING,
        set_skipped: start <= now,
    }
}

/// `GameModeCutscene::HandleMessage_SkipCutsceneMessage` (0x00691D60): a script cutscene's skip, given to its player.
/// - The player first seeks to its next skip marker (`SeekToNextSkipMarker` 0x007CF2E0, called at 0x00691E23). If there is
///   one, that is all the skip does (the JNZ at 0x00691E2A).
/// - If no marker is left, the player's +0x1B4 byte is set (0x00691E32). This is `stop_on_release`: as the cut is let go,
///   its sounds stop instead of playing out, and its faces' fades are cancelled. Then the player is skipped to its end
///   (`CutscenePlayer::Skip` 0x007CD0F0, called at 0x00691E3F, which sets the ending state 7: the clock is ended).
///
/// Returns true when it sought a marker.
pub fn handle_message_skip_cutscene_message(clock: &mut Clock, markers: &[f32], stop_on_release: &mut bool) -> bool {
    if clock.seek_to_next_skip_marker(markers) {
        return true;
    }
    *stop_on_release = true;
    clock.ended = true;
    false
}

/// A stage's bounds (`Stage::GetBounds` 0x007D2170, `CutscenePlayer::GetStageBounds` 0x007D2CA0 for a stage file whose header
/// reads `GFF V4.0`): the minimum and maximum of every place's and camera's position turned by the stage's orientation and
/// moved by its position, widened by 1.0 on each axis; none for a stage with no place or camera. The initial box is
/// +-65505.
pub fn stage_bounds(
    points: &[Vec3],
    stage_position: Vec3,
    stage_orientation: crate::math::Quat,
) -> Option<(Vec3, Vec3)> {
    if points.is_empty() {
        return None;
    }
    let (mut min, mut max) = ([65505.0f32; 3], [-65505.0f32; 3]);
    for p in points {
        let moved = (stage_orientation.rotate(*p) + stage_position).to_array();
        for i in 0..3 {
            min[i] = min[i].min(moved[i]);
            max[i] = max[i].max(moved[i]);
        }
    }
    Some((
        Vec3::from_array(min.map(|v| v - 1.0)),
        Vec3::from_array(max.map(|v| v + 1.0)),
    ))
}

/// `CutscenePlayer::Update` (0x007E3D30), a cut naming a movie of its own (field 5008, the player's +0x124): the movie plays
/// in place of the cut. `ending` is the player's state 7 as this branch sets it. Answers what the update answers where it
/// makes no step, none where the cut plays on.
/// - With no movie (the size +0x138 0, `JZ` at 0x007E4221) the player stays in state 3 and steps.
/// - With one, at the end of state 2 once the actors are bound (0x007E421A-0x007E427E), the state becomes 7 (0x007E4243) and
///   the name with [`MOVIE_EXTENSION`] (`operator+` with 0x00B235F8 at 0x007E424D, with no test for a '.', unlike
///   [`action_play_movie`]) goes to `ForScript_PlayMovie` (0x006DC680, CALL at 0x007E426D): queued (`QueueMovie` 0x006DC660), the
///   movie mode filed unforced ([`crate::interface::Interface::play_movie`]). That update makes no step (0x007E42A8) and
///   answers true (state 7 is above 2, 0x007E44D2 to 0x007E44F5).
/// - Every update after it, in state 7, does nothing and answers false (0x007E458F-0x007E45A7): the cutscene mode marks
///   itself finished (`GameModeCutscene::Update` 0x00692C60); the dialogue mode ignores the answer (CALL at 0x0068DF79), and
///   its `IsFinished` (0x007CD290) stays false, the clock's end (+0x18) never being set.
///
/// Left: the test of EclipseGame +0x259 (0x007E422C), which keeps the cut playing while set: only the `capturemovie`
/// command-line switch sets it (0x00404CEA, cleared by the constructor at 0x0040DF0C).
pub fn update_cut_movie(movie: &str, ending: &mut bool, world: &mut crate::world::World) -> Option<bool> {
    if *ending {
        return Some(false);
    }
    if movie.is_empty() {
        return None;
    }
    *ending = true; // MOV dword ptr [ESI + 0x94], 7 at 0x007E4243
    world.interface.movies.push(format!("{movie}{MOVIE_EXTENSION}")); // QueueMovie 0x006DC660, CALL at 0x006DC6BA
    world.play_movie(); // CALL 0x006DC680 at 0x007E426D
    Some(true)
}

/// The target id that marks a head-tracking action as aimed at the cutscene's henchman: the literal 0xEE6B2800 `ApplyHenchmanActions`
/// compares each head-tracking action's target (+0x28) with (`CMP dword ptr [EAX + 0x28], 0xee6b2800` at 0x007DF2B1), as a signed
/// word, -0x1194D800.
pub const HENCHMAN_TARGET: i32 = -0x1194_d800;

/// An actor's list as `Actor::CreateAction` (0x007DDAA0) and `Actor::AddAction` (0x007DEAC0) build it from the file: an action
/// whose type byte (field 5300; `kind` reads it, 0 where the field is absent) the switch has no case for makes nothing (the
/// bounds test at 0x007DDB00 and the table's default, both to 0x007DDFAB, [`ActionKind::from_number`] none), and `AddAction`
/// pushes only a made action (0x007DEAD6). The others keep the file's order. A dropped action gives the step no time, no
/// category crossing and no update.
pub fn keep_created_actions<A>(actions: &mut Vec<A>, kind: impl Fn(&A) -> u8) {
    actions.retain(|x| ActionKind::from_number(kind(x)).is_some());
}

/// `CutscenePlayer::ApplyHenchmanActions` (0x007DF120), whole, over the actors' action lists (`actors[a]`, the player's +0x1CC
/// vector) with the henchman actor's index and its id (`Actor+0x1C`, the value 0x007DF2C3 stores). `template` is the cut's own
/// henchman list (CutsceneHenchmanActions, +0x230). `kind` reads an action's type byte (+0xC) and `target` its head-tracking
/// target (+0x28). No henchman actor (+0x22C null, 0x007DF12E) does nothing. In order:
/// 1. the henchman's animation actions (type 4, [`ActionKind::PlayAnimation`], the compare at 0x007DF193) are removed from the last
///    down to index 1: the first action is never examined (the loop ends at 0x007DF1AC, and is skipped at 0x007DF155 with fewer
///    than two), whatever its type;
/// 2. each template action is added to the henchman's list (`Actor::AddAction` 0x007DEAC0, at 0x007DF205), so it comes after the
///    actions kept; one of a type `CreateAction` (0x007DDAA0) makes nothing of ([`ActionKind::from_number`] none) is not added
///    (`AddAction` pushes only a made action, 0x007DEAD6);
/// 3. then every actor's actions, the henchman's own now included, from the last down: a head-tracking action (type 28, the compare
///    at 0x007DF2A8) whose target is [`HENCHMAN_TARGET`] (0x007DF2B1) is removed from the henchman's own list (0x007DF2BB, taken
///    through `VectorRemoveValue`) and on any other actor aimed at the henchman's id.
pub fn apply_henchman_actions<A: Clone>(
    actors: &mut [Vec<A>],
    henchman: usize,
    henchman_id: i32,
    template: &[A],
    kind: impl Fn(&A) -> u8,
    target: impl Fn(&mut A) -> &mut i32,
) {
    let Some(own) = actors.get_mut(henchman) else {
        return;
    };
    for i in (1..own.len()).rev() {
        if kind(&own[i]) == ActionKind::PlayAnimation as u8 {
            own.remove(i);
        }
    }
    own.extend(
        template
            .iter()
            .filter(|x| ActionKind::from_number(kind(*x)).is_some())
            .cloned(),
    );
    for (a, list) in actors.iter_mut().enumerate() {
        for i in (0..list.len()).rev() {
            if kind(&list[i]) != ActionKind::Headtracking as u8 || *target(&mut list[i]) != HENCHMAN_TARGET {
                continue;
            }
            if a == henchman {
                list.remove(i);
            } else {
                *target(&mut list[i]) = henchman_id;
            }
        }
    }
}

/// Whether `BindObjectToActor` is told to put the creature back when the cut lets go (`Actor::Bind` 0x007E36B0, at 0x007E3815..
/// 0x007E3832): always when the cut has no conversation (+0x23C); in a conversation's line cut only for the party leader and only
/// when the cut's flag at +0x11D is set. The party leader is `PartyLeader` (+0x1E8 of the party).
pub fn bind_put_back(has_conversation: bool, leader_flag: bool, leader: u32, object: u32) -> bool {
    !has_conversation || (leader_flag && leader == object)
}

/// Where `CutscenePlayer::Teardown` (0x007E10A0) leaves an object it bound, by its bind record (0x007E1381..0x007E1553).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TeardownPlace {
    /// Its place and orientation when bound (the record's +4 and +0x10, 0x007E1513..0x007E154E): an object the record
    /// puts back (+0x38, [`bind_put_back`]), and a placeable (slot 0x24 not null, 0x007E138B) whatever the byte.
    Bound,
    /// Where it stands now (`SetPosition` with its own +0x120, 0x007E1503; its orientation untouched): a creature whose
    /// place or orientation is no longer the record's, so something moved it during the cut (a script's jump).
    Current,
    /// Its actor's final place on the stage, its orientation that place's turn flattened (0x007E1402..0x007E14CA): a
    /// creature still exactly where it was bound (`Vector3::Equals` 0x004D4EB0 of both, 0x007E13D5 and 0x007E13FC). Only
    /// here is a creature's attached areas of effect carried to it (`CCCreature::ReattachAreasOfEffect` 0x006B3070,
    /// CALL at 0x007E14FC, for a creature with an area: [`crate::scripting::commands::Functions::carry_attached`]).
    Stage,
}

/// `CutscenePlayer::Teardown` (0x007E10A0), the choice for a bound object: `put_back` its record's byte, `bound` the place and
/// facing the record kept (none: taken as unmoved), the object's own as the world holds them now. None for an object
/// that is neither a creature nor a placeable (both casts null, the `JZ` at 0x007E1359): the teardown passes it by. The
/// exe keeps a record for no such object (`BindObjectToActor` 0x007E30B0 makes one only where a cast answers, the `JZ` at
/// 0x007E312D), so its teardown never meets one.
pub fn teardown_place(
    world: &crate::world::World,
    object: u32,
    put_back: bool,
    bound: Option<(Vec3, f32)>,
) -> Option<TeardownPlace> {
    let o = world.get(object)?;
    match o.kind {
        crate::world::state::object::ObjectType::Placeable => Some(TeardownPlace::Bound),
        crate::world::state::object::ObjectType::Creature if put_back => Some(TeardownPlace::Bound),
        crate::world::state::object::ObjectType::Creature => Some(match bound {
            Some(was) if (o.position, o.facing()) != was => TeardownPlace::Current,
            _ => TeardownPlace::Stage,
        }),
        _ => None,
    }
}

/// `CutscenePlayer::Teardown` (0x007E10A0), [`TeardownPlace::Stage`] (0x007E1402..0x007E14CA): the world place and facing in
/// degrees of the bind record's stage end place (+0x1C and +0x28: the actor's FinalPos and FinalOri, fields 5221 and 5222,
/// which `BindObjectToActor` copies from its +0x100 and +0x110 at 0x007E3292, zero and no turn in a file without them).
/// The place is the stage's (+0xA0) plus the end place turned by the stage's orientation (+0xB0; `RotateVector` CALL
/// 0x007E142D, `ADDPS` at 0x007E144C). The orientation is the stage's times the end turn (`Multiply` CALL 0x007E1455)
/// turning the forward axis (0, 1, 0), its z dropped (0x007E14A0) and the rest normalized (0x007E14A5): a direction on the
/// ground, here its bearing (`Vector3::ToAngle` 0x004EE570), as the world holds a facing. Whether a track moved the actor
/// is not asked.
pub fn teardown_stage_place(stage: (Vec3, Quat), final_position: Vec3, final_orientation: Quat) -> (Vec3, f32) {
    let (stage_position, stage_orientation) = stage;
    let forward = (stage_orientation * final_orientation).rotate(Vec3::Y);
    (
        set_stage_place(final_position, stage_position, stage_orientation),
        Vec3::new(forward.x, forward.y, 0.0).to_angle(),
    )
}

/// `CutscenePlayer::AddActor` (0x007E0D20): an actor whose id (+0x1C) is -1 is dropped at once (destroyed, none answered), any
/// other is kept in the list.
pub fn actor_kept(id: i32) -> bool {
    id != -1
}

/// A new `CutscenePlayer`'s starting values (the two constructors 0x007E26E0 and 0x007E2A70, which differ only in where the file
/// is read from): the field of view its view starts at, 45 degrees (+0x90), its state 2 (+0x94), the frame rate 30 (+4), and the
/// flag at +0x11B on (the mapped creatures' animation sounds are dispatched). The game's own override of the frame rate
/// (`EclipseGame` +0x254) replaces 30 when it is not 0.
pub const PLAYER_DEFAULT_FOV: f32 = 45.0;
pub const PLAYER_DEFAULT_STATE: u32 = 2;

/// What a cut resource must be to load (`CutscenePlayer` constructor 0x007E26E0): longer than 0x1C bytes and headed `GFF V4.0`;
/// anything else leaves the player in state 6 (failed).
pub fn is_cut_header(data: &[u8]) -> bool {
    data.len() > 0x1C && &data[0..4] == b"GFF " && &data[4..8] == b"V4.0"
}

/// `CutscenePlayer::CutscenePlayer` (0x007E26E0): the state (+0x94) the constructor leaves a player of the cut resource
/// `resource` (none where `Resources::Find` finds nothing, 0x007E29ED) in before any load: [`STATE_FAILED`] (0x007E29F1) for
/// none or for data [`is_cut_header`] refuses, else [`PLAYER_DEFAULT_STATE`] (0x007E278F), the data then handed to
/// `CutscenePlayer::Load` (0x007E1910, [`load_state`]) with its resources (`PUSH 1` at 0x007E2A3D).
pub fn cutscene_player(resource: Option<&[u8]>) -> u32 {
    if resource.is_some_and(is_cut_header) {
        PLAYER_DEFAULT_STATE
    } else {
        STATE_FAILED
    }
}

/// Part of `CutscenePlayer::Load` (0x007E1910): the player's flag +0x11B, set by the constructors, is the cut's field 5012
/// (0x1394) read as a byte, 1 where the file has none (the default at 0x007E20B2, `ReadByte` at 0x007E20CB), and on for any
/// byte but 0 (`SETNZ` at 0x007E20DB, stored at 0x007E20E1). `field` is the file's byte, none for a file without it.
pub fn load_fires_clip_events(field: Option<u8>) -> bool {
    field.is_none_or(|byte| byte != 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversation::cutscene::actor::follower_pose_end;
    use crate::conversation::cutscene::keep_out::KeepOut;
    use crate::conversation::cutscene::tests_support::PREV;
    use crate::conversation::cutscene::tests_support::TIME;
    use crate::conversation::cutscene::tests_support::near;
    use crate::math::Vec2;

    /// Fixture: a cut resource of `len` bytes headed `head` (the rest zero).
    fn cut_bytes(head: &[u8], len: usize) -> Vec<u8> {
        let mut data = head.to_vec();
        data.resize(len, 0);
        data
    }

    /// 0x007E29ED..0x007E29F1: no resource found, the player is failed (state 6).
    #[test]
    fn cutscene_player_0x007e26e0_a_cut_not_found_fails() {
        assert_eq!(cutscene_player(None), STATE_FAILED);
    }

    /// `CMP EBP, 0x1C; JBE` at 0x007E2A1C: the data must be longer than 0x1C bytes; 0x1C itself fails, one more loads.
    #[test]
    fn cutscene_player_0x007e26e0_a_cut_of_0x1c_bytes_or_fewer_fails() {
        assert_eq!(
            cutscene_player(Some(cut_bytes(b"GFF V4.0", 0x1C).as_slice())),
            STATE_FAILED
        );
        assert_eq!(
            cutscene_player(Some(cut_bytes(b"GFF V4.0", 8).as_slice())),
            STATE_FAILED
        );
        assert_eq!(cutscene_player(Some(&[][..])), STATE_FAILED);
        assert_eq!(
            cutscene_player(Some(cut_bytes(b"GFF V4.0", 0x1D).as_slice())),
            PLAYER_DEFAULT_STATE
        );
    }

    /// 0x007E2A1E, 0x007E2A26: the first word must be `GFF ` (0x20464647) and the second `V4.0` (0x302E3456), byte for byte.
    #[test]
    fn cutscene_player_0x007e26e0_a_cut_not_headed_gff_v4_0_fails() {
        for head in [
            b"GFF V4.1",
            b"GFF V3.2",
            b"gff V4.0",
            b"GFF v4.0",
            b"ERF V4.0",
            b"GFFV4.0 ",
        ] {
            assert_eq!(
                cutscene_player(Some(cut_bytes(head, 0x40).as_slice())),
                STATE_FAILED,
                "{head:?}"
            );
        }
        assert_eq!(0x2046_4647u32.to_le_bytes(), *b"GFF ");
        assert_eq!(0x302E_3456u32.to_le_bytes(), *b"V4.0");
    }

    /// 0x007E2A3D..0x007E2A46: a cut that passes is left in the constructor's state for `Load` 0x007E1910, whose own state
    /// ([`load_state`]) then stands: loaded, or failed where its area is required and none is current.
    #[test]
    fn cutscene_player_0x007e26e0_a_good_cut_is_handed_to_the_load() {
        let state = cutscene_player(Some(cut_bytes(b"GFF V4.0", 0x40).as_slice()));
        assert_eq!(state, PLAYER_DEFAULT_STATE);
        assert_ne!(state, STATE_FAILED);
        assert_eq!(load_state(true, true), STATE_LOADED);
        assert_eq!(load_state(true, false), STATE_FAILED);
    }

    /// `CutscenePlayer::CutscenePlayer` 0x007E2A70 (a cut held in a conversation, `MakeLineCutscene` 0x007F0960) hands its
    /// struct to `Load` 0x007E1910 at once (0x007E2D4D): no size or header test, so its state is [`load_state`]'s alone, a
    /// load wherever the area allows, though the same bytes on their own would fail [`cutscene_player`]'s test.
    #[test]
    fn cutscene_player_0x007e2a70_a_struct_cut_is_loaded_with_no_header_test() {
        assert_eq!(
            cutscene_player(Some(cut_bytes(b"GFF V4.0", 0x1C).as_slice())),
            STATE_FAILED
        );
        assert_eq!(load_state(false, false), STATE_LOADED);
        assert_eq!(load_state(true, true), STATE_LOADED);
        assert_eq!(load_state(true, false), STATE_FAILED, "Load's own failure still stands");
    }

    /// 0x007E278F: a new player is in state 2, neither loaded (0), playing, failed nor ending.
    #[test]
    fn cutscene_player_0x007e26e0_starts_in_state_2() {
        assert_eq!(PLAYER_DEFAULT_STATE, 2);
        for other in [STATE_LOADED, STATE_PLAYING, STATE_SEEKING, STATE_FAILED, STATE_ENDING] {
            assert_ne!(PLAYER_DEFAULT_STATE, other);
        }
    }

    /// 0x007E2783: the view's field of view starts at 45 degrees (the float 0x42340000 at 0x00B1D57C).
    #[test]
    fn cutscene_player_0x007e26e0_starts_its_view_at_45_degrees() {
        assert_eq!(PLAYER_DEFAULT_FOV, f32::from_bits(0x4234_0000));
        assert_eq!(PLAYER_DEFAULT_FOV, 45.0);
    }

    /// `CutscenePlayer::Skip` 0x007CD0F0: +0x119 set where the run time (+8) is at or before the time shown (+0xC),
    /// equal included (`TEST AH, 0x41` takes C3); not where the time shown is short of it.
    #[test]
    fn skip_sets_skipped_only_where_the_time_shown_has_reached_the_run_time() {
        assert!(skip(10.0, 10.0).set_skipped);
        assert!(skip(10.0, 10.5).set_skipped);
        assert!(!skip(10.0, 9.9).set_skipped);
        assert!(
            !skip(10.0, 0.0).set_skipped,
            "a skip early in the cut leaves +0x119 clear"
        );
    }

    /// The step's times over one action's (start, stop), with nothing else.
    fn times_of(start: f32, stop: f32) -> Vec<f32> {
        step_times([(start, stop)], [], &[], PREV, TIME)
    }

    /// 0x007D8B52..0x007D8B99: a start is taken from `prev <= start` (FCOMPP, `TEST AH, 0x41` / `JP`: equality passes) to
    /// `start <= time` (`TEST AH, 0x1` / `JNZ`): both ends included.
    #[test]
    fn collect_step_times_0x007d8b00_takes_a_start_from_prev_to_time_both_included() {
        assert_eq!(times_of(PREV, 9.0), [PREV, TIME], "a start at prev");
        assert_eq!(times_of(1.5, 9.0), [1.5, TIME]);
        assert_eq!(times_of(TIME, 9.0), [TIME], "a start at time, once");
    }

    /// 0x007D8B5F, 0x007D8B99: a start before prev or after time is no step time.
    #[test]
    fn collect_step_times_0x007d8b00_leaves_a_start_outside_the_window() {
        assert_eq!(times_of(0.5, 9.0), [TIME]);
        assert_eq!(times_of(3.0, 9.0), [TIME]);
    }

    /// 0x007D8C3E..0x007D8C83: a stop has the same window, [prev, time].
    #[test]
    fn collect_step_times_0x007d8b00_takes_a_stop_from_prev_to_time_both_included() {
        assert_eq!(times_of(-5.0, PREV), [PREV, TIME], "a stop at prev");
        assert_eq!(times_of(-5.0, 1.5), [1.5, TIME]);
        assert_eq!(times_of(-5.0, TIME), [TIME]);
        assert_eq!(times_of(-5.0, 0.5), [TIME], "before prev");
        assert_eq!(times_of(-5.0, 3.0), [TIME], "after time");
    }

    /// 0x007D8B5F, 0x007D8C4B: an unordered compare sets C0, C2 and C3, so a start or stop that is not a number is skipped.
    #[test]
    fn collect_step_times_0x007d8b00_takes_no_time_that_is_not_a_number() {
        assert_eq!(times_of(f32::NAN, f32::NAN), [TIME]);
        assert_eq!(step_times([], [f32::NAN], &[], PREV, TIME), [TIME]);
    }

    /// `VectorContains` (0x007D3830) before every push: a time already there, from another action, the same action, a pose
    /// end or a substep, is not added again.
    #[test]
    fn collect_step_times_0x007d8b00_adds_each_time_once() {
        assert_eq!(
            step_times([(1.5, 1.5), (1.5, 1.8), (1.2, 1.8)], [1.2], &[1.5, 1.8], PREV, TIME),
            [1.2, 1.5, 1.8, TIME]
        );
    }

    /// 0x007DA138..0x007DA154: each actor's window starts at the time less `Step`'s seconds, so a step by none (the clock's
    /// warm-up, the cut's first) has its time alone: an action that starts and stops before 0 adds nothing to it.
    #[test]
    fn collect_step_times_0x007da0f0_the_window_starts_at_the_time_less_the_steps_seconds() {
        assert_eq!(step_window_start(TIME, TIME - PREV), PREV);
        let mut clock = Clock::new(30.0, 10.0);
        let first = clock.update(0.5);
        let start = step_window_start(clock.t, first.dt);
        assert_eq!(start, 0.0, "the warm-up steps by none");
        assert_eq!(step_times([(-1.0, -0.5)], [], &[], start, clock.t), [0.0]);
        clock.update(0.5);
        let later = clock.update(0.5);
        assert_eq!(
            step_window_start(clock.t, later.dt),
            0.0,
            "a later step starts where the last one ended"
        );
        assert_eq!(step_times([(0.0, 0.2)], [], &[], 0.0, clock.t), [0.0, 0.2, clock.t]);
    }

    /// 0x007DA100..0x007DA15F: every actor adds to one list, in the player's order; a time two actors share is listed once.
    #[test]
    fn collect_step_times_0x007da0f0_pools_every_actors_times_once() {
        let first_actor = [(1.2, 1.6)];
        let second_actor = [(1.6, 1.4)];
        let times = step_times(first_actor.into_iter().chain(second_actor), [], &[], PREV, TIME);
        assert_eq!(times, [1.2, 1.4, 1.6, TIME]);
    }

    /// 0x007DA18B: the gathered times are sorted ascending before the step's own time is considered.
    #[test]
    fn collect_step_times_0x007da0f0_sorts_the_times_ascending() {
        let times = step_times([(1.8, 1.3)], [1.5], &[1.9, 1.1], PREV, TIME);
        assert_eq!(times, [1.1, 1.3, 1.5, 1.8, 1.9, TIME]);
    }

    /// 0x007DA195..0x007DA1A5: with no time from any actor the step's only time is its own.
    #[test]
    fn collect_step_times_0x007da0f0_with_no_times_steps_to_its_time_alone() {
        assert_eq!(step_times([], [], &[], PREV, TIME), [TIME]);
        assert_eq!(times_of(5.0, 6.0), [TIME]);
    }

    /// 0x007DA1B5..0x007DA1CE: the time is added only where the last time plus 1e-4 is below it; within 1e-4 it is not.
    #[test]
    fn collect_step_times_0x007da0f0_adds_its_time_only_past_1e4_above_the_last() {
        assert_eq!(times_of(1.5, 1.5), [1.5, TIME]);
        assert_eq!(times_of(1.99995, 1.99995), [1.99995], "within 1e-4 of the time");
        assert_eq!(times_of(TIME, TIME), [TIME], "the time itself, once");
    }

    /// 0x007DA1B7..0x007DA1C2: the 1e-4 is the double at 0x00B10B98 and the sum is not rounded to a float. 0.9999 plus 1e-4
    /// is below 1 in double, so 1 is added, where the float sum rounds up to 1 and would leave it out.
    #[test]
    fn collect_step_times_0x007da0f0_tests_the_margin_in_double() {
        let last = 0.9999_f32;
        assert!(f64::from(last) + SEEK_NEAR < 1.0);
        assert!(last + 0.0001_f32 >= 1.0, "the float sum would leave the time out");
        assert_eq!(step_times([(last, last)], [], &[], 0.5, 1.0), [last, 1.0]);
    }

    /// 0x007D8CED..0x007D8D48: an actor with a pose and a length above 0 adds its pose's end, its start plus its length, in
    /// the same window as the actions' times, both ends included.
    #[test]
    fn collect_step_times_0x007d8b00_adds_the_pose_end_from_prev_to_time() {
        assert_eq!(follower_pose_end(true, 0.5, 1.0), Some(1.5));
        let with_end =
            |start: f32, length: f32| step_times([], follower_pose_end(true, length, start), &[], PREV, TIME);
        assert_eq!(with_end(1.0, 0.5), [1.5, TIME]);
        assert_eq!(with_end(0.5, 0.5), [PREV, TIME], "an end at prev");
        assert_eq!(with_end(1.5, 0.5), [TIME], "an end at time, once");
    }

    /// CutscenePlayer::Skip 0x007CD0F0 clears bit 1 of +0x99 (AND 0xFD at 0x007CD0F3) whatever the times are.
    #[test]
    fn skip_always_clears_flag_bit_1() {
        for (start, now) in [(0.0, 1.0), (1.0, 1.0), (2.0, 1.0), (f32::NAN, 1.0)] {
            assert!(skip(start, now).clear_flag_bit_1, "{start} {now}");
        }
    }

    /// CutscenePlayer::Skip 0x007CD0F0 writes the ending state (7) at 0x007CD0FD whatever the times are.
    #[test]
    fn skip_always_sets_the_ending_state() {
        for (start, now) in [(0.0, 1.0), (1.0, 1.0), (2.0, 1.0), (1.0, f32::NAN)] {
            assert_eq!(skip(start, now).state, STATE_ENDING, "{start} {now}");
        }
    }

    /// CutscenePlayer::Skip 0x007CD0F0: a start before the time sets C0 alone, odd parity, so the skipped flag is set.
    #[test]
    fn skip_marks_skipped_when_the_start_is_before_the_time() {
        assert!(skip(0.0, 1.0).set_skipped);
        assert!(skip(-3.0, 0.0).set_skipped);
    }

    /// CutscenePlayer::Skip 0x007CD0F0: a start equal to the time sets C3 alone, odd parity, so the skipped flag is set.
    #[test]
    fn skip_marks_skipped_when_the_start_is_the_time() {
        assert!(skip(1.0, 1.0).set_skipped);
        assert!(skip(0.0, 0.0).set_skipped);
    }

    /// CutscenePlayer::Skip 0x007CD0F0: a start after the time sets neither bit, so JP at 0x007CD10E jumps past the flag.
    #[test]
    fn skip_leaves_skipped_when_the_start_is_after_the_time() {
        assert!(!skip(2.0, 1.0).set_skipped);
        assert!(!skip(0.001, 0.0).set_skipped);
    }

    /// CutscenePlayer::Skip 0x007CD0F0: an unordered compare sets C0 and C3, even parity, so a NaN time leaves the flag.
    #[test]
    fn skip_leaves_skipped_when_a_time_is_nan() {
        assert!(!skip(f32::NAN, 1.0).set_skipped);
        assert!(!skip(1.0, f32::NAN).set_skipped);
        assert!(!skip(f32::NAN, f32::NAN).set_skipped);
    }

    /// CutscenePlayer::Skip 0x007CD0F0 only ever stores 1 at +0x119 (0x007CD110): the untaken path writes nothing, so the whole
    /// effect of a skip past the time is the flag bit and the state, with no skipped flag to write.
    #[test]
    fn skip_never_clears_the_skipped_flag() {
        assert_eq!(
            skip(2.0, 1.0),
            SkipEffect {
                clear_flag_bit_1: true,
                state: STATE_ENDING,
                set_skipped: false,
            }
        );
        assert_eq!(
            skip(1.0, 2.0),
            SkipEffect {
                clear_flag_bit_1: true,
                state: STATE_ENDING,
                set_skipped: true,
            }
        );
    }

    /// `CutscenePlayer::GetStageBounds` (0x007D2CA0): with no stage file it answers false (0x007D2CE8) and writes nothing,
    /// so the box `ShowLine` keeps walkers out of stands as it was.
    #[test]
    fn get_stage_bounds_without_a_stage_file_leaves_the_box() {
        let mut keep = KeepOut::default();
        keep.around(Vec3::new(2.0, 3.0, 0.0), Vec3::new(4.0, 1.0, 0.0));
        let before = (keep.min, keep.max);
        keep.from_stage(None);
        assert_eq!((keep.min, keep.max), before);
    }

    /// `CutscenePlayer::GetStageBounds` (0x007D2CA0): with a stage file it answers `Stage::GetBounds` with the stage's position
    /// (+0xA0) as the move and its orientation (+0xB0) as the turn (0x007D2CD3..0x007D2CE0), and that becomes the box.
    #[test]
    fn get_stage_bounds_sets_the_box_from_the_stage_turned_then_moved() {
        let quarter = Quat::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), std::f32::consts::FRAC_PI_2);
        let bounds = stage_bounds(&[Vec3::new(2.0, 0.0, 0.0)], Vec3::new(10.0, 20.0, 0.0), quarter);
        let mut keep = KeepOut::default();
        keep.around(Vec3::ZERO, Vec3::new(1.0, 1.0, 0.0));
        keep.from_stage(bounds);
        // (2, 0) turned a quarter is (0, 2); moved to (10, 22); widened by one.
        assert!((keep.min - Vec2::new(9.0, 21.0)).length() < 1e-4, "{:?}", keep.min);
        assert!((keep.max - Vec2::new(11.0, 23.0)).length() < 1e-4, "{:?}", keep.max);
    }

    /// `CutscenePlayer::GetStageBounds` (0x007D2CA0): a stage file with no place or camera gets false from `Stage::GetBounds`,
    /// which it passes on (0x007D2CE5), so the box stands as it was.
    #[test]
    fn get_stage_bounds_of_an_empty_stage_leaves_the_box() {
        let mut keep = KeepOut::default();
        keep.around(Vec3::new(2.0, 3.0, 0.0), Vec3::new(4.0, 1.0, 0.0));
        let before = (keep.min, keep.max);
        keep.from_stage(stage_bounds(&[], Vec3::new(10.0, 20.0, 0.0), Quat::IDENTITY));
        assert_eq!((keep.min, keep.max), before);
    }

    /// `Actor::CollectDependencies` (0x007D7180): an actor with a camera target depends on the actor of that id
    /// (0x007D7188..0x007D71AF); one with none (-1) adds nothing for it.
    #[test]
    fn collect_dependencies_takes_the_camera_target() {
        let ids = [5, 6];
        let deps = actor_dependencies(&ids, &[Some(6), None], &[vec![], vec![]]);
        assert_eq!(deps, vec![vec![1], vec![]]);
    }

    /// `Actor::CollectDependencies` (0x007D7180): after the camera target, each action is asked in order (0x007D71B4..
    /// 0x007D7206), a LinkToActor adding its target (0x007D7210), so the links follow the camera target in action order.
    #[test]
    fn collect_dependencies_puts_the_camera_target_before_the_links_in_action_order() {
        let ids = [1, 2, 3, 4];
        let deps = actor_dependencies(
            &ids,
            &[Some(4), None, None, None],
            &[vec![3, 2], vec![], vec![], vec![]],
        );
        assert_eq!(deps[0], vec![3, 2, 1]);
    }

    /// `Actor::CollectDependencies` (0x007D7180): an id no actor has adds nothing, as a camera target (0x007D71A6) or as a
    /// link's target (0x007D7228).
    #[test]
    fn collect_dependencies_drops_an_id_no_actor_has() {
        let ids = [1, 2];
        let deps = actor_dependencies(&ids, &[Some(9), None], &[vec![8, 2], vec![]]);
        assert_eq!(deps[0], vec![1]);
    }

    /// `ActionLinkToActor::CollectDependencies` (0x007D7210): a link adds the actor of its target id (+0x28, `FindActorById`
    /// 0x007D0470) to its actor's dependencies.
    #[test]
    fn link_to_actor_collect_dependencies_adds_the_linked_actor() {
        let ids = [7, 8];
        let deps = actor_dependencies(&ids, &[None, None], &[vec![], vec![7]]);
        assert_eq!(deps, vec![vec![], vec![0]]);
    }

    /// `ActionLinkToActor::CollectDependencies` (0x007D7210): a link to an id no actor has adds nothing (the JZ at 0x007D7228).
    #[test]
    fn link_to_actor_collect_dependencies_adds_nothing_for_a_missing_id() {
        let ids = [7, 8];
        let deps = actor_dependencies(&ids, &[None, None], &[vec![9], vec![]]);
        assert_eq!(deps[0], Vec::<usize>::new());
    }

    /// `ActionLinkToActor::CollectDependencies` (0x007D7210): a link to an id two actors share adds the first of them
    /// (`FindActorById` 0x007D0470).
    #[test]
    fn link_to_actor_collect_dependencies_takes_the_first_actor_of_a_shared_id() {
        let ids = [1, 5, 5];
        let deps = actor_dependencies(&ids, &[None, None, None], &[vec![5], vec![], vec![]]);
        assert_eq!(deps[0], vec![1]);
    }

    /// `CutscenePlayer::SortActors` (0x007E2D70) over `CollectDependencies` (0x007D7180): an actor comes after the one its
    /// camera aims at and the one it is linked to.
    #[test]
    fn collect_dependencies_puts_a_camera_target_and_a_link_target_first_in_the_sort() {
        let ids = [1, 2, 3];
        let deps = actor_dependencies(&ids, &[Some(2), None, None], &[vec![3], vec![], vec![]]);
        let order = sort_actors(&deps, &[false, false, false]);
        assert_eq!(order, vec![1, 2, 0]);
    }

    /// `CutscenePlayer::SortActors` (0x007E2D70): each round takes an actor with nothing left to wait for and drops it from
    /// the others' lists (0x007E2E41..0x007E2FD8), so a chain comes out target first.
    #[test]
    fn sort_actors_0x007e2d70_puts_each_actor_after_what_it_depends_on() {
        assert_eq!(sort_actors(&[vec![1], vec![2], vec![]], &[false; 3]), vec![2, 1, 0]);
    }

    /// `CutscenePlayer::SortActors` (0x007E2D70): the walk stops at the first remaining entry with an empty list
    /// (0x007E2E61), so free actors keep their order and a freed one waits behind earlier free ones.
    #[test]
    fn sort_actors_0x007e2d70_takes_the_first_free_actor() {
        assert_eq!(sort_actors(&[vec![], vec![], vec![]], &[false; 3]), vec![0, 1, 2]);
        assert_eq!(sort_actors(&[vec![2], vec![], vec![]], &[false; 3]), vec![1, 2, 0]);
    }

    /// `CutscenePlayer::SortActors` (0x007E2D70): when every remaining actor still waits (a cycle, or an actor waiting on
    /// itself), the first remaining one is taken (0x007E2ECB/0x007E2F05) and every actor still comes out once.
    #[test]
    fn sort_actors_0x007e2d70_breaks_a_cycle_with_the_first_remaining_actor() {
        assert_eq!(sort_actors(&[vec![1], vec![0], vec![]], &[false; 3]), vec![2, 0, 1]);
        assert_eq!(sort_actors(&[vec![0], vec![]], &[false; 2]), vec![1, 0]);
        assert_eq!(sort_actors(&[vec![0]], &[false]), vec![0]);
    }

    /// `CutscenePlayer::SortActors` (0x007E2D70): the placed actor is removed from the lists by value
    /// (`ListRemoveValue` 0x00745230 -> `std::list::remove` 0x00744D50, which removes every copy), so an actor that waits
    /// twice on one actor is free as soon as that one is placed.
    #[test]
    fn sort_actors_0x007e2d70_removes_every_copy_of_a_placed_actor() {
        assert_eq!(sort_actors(&[vec![1, 1], vec![], vec![]], &[false; 3]), vec![1, 0, 2]);
    }

    /// `CutscenePlayer::SortActors` (0x007E2D70): after the sort, the first Master actor (+0x24) in the sorted order is moved
    /// to the front (`RemoveAt`, then `InsertAt` 0, 0x007E2FE6..0x007E3058); a later Master stays where it is.
    #[test]
    fn sort_actors_0x007e2d70_moves_the_first_master_in_sorted_order_to_the_front() {
        // Sorted: [0, 2, 1]; actor 2 is the first Master in that order, though actor 1 has the lower index.
        assert_eq!(
            sort_actors(&[vec![], vec![2], vec![]], &[false, true, true]),
            vec![2, 0, 1]
        );
    }

    /// `CutscenePlayer::SortActors` (0x007E2D70): with no Master actor the search runs off the list's end (0x007E2FF9) and the
    /// sorted order stands.
    #[test]
    fn sort_actors_0x007e2d70_keeps_the_sorted_order_with_no_master() {
        assert_eq!(sort_actors(&[vec![1], vec![], vec![]], &[false; 3]), vec![1, 0, 2]);
    }

    /// `Stage::GetBounds` (0x007D2170): no places and no cameras is no bounds (0x007D21AD).
    #[test]
    fn stage_bounds_none_without_points() {
        assert_eq!(stage_bounds(&[], Vec3::new(1.0, 2.0, 3.0), Quat::IDENTITY), None);
    }

    /// `Stage::GetBounds` (0x007D2170): each point is the stage's place plus the point turned by the stage's orientation
    /// (`RotateVector`, then `ADDPS`), not turned after the move.
    #[test]
    fn stage_bounds_turns_each_point_then_moves_it() {
        let quarter = Quat::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), std::f32::consts::FRAC_PI_2);
        let (min, max) = stage_bounds(&[Vec3::new(1.0, 0.0, 0.0)], Vec3::new(10.0, 0.0, 0.0), quarter).unwrap();
        assert!(near(min, Vec3::new(9.0, 0.0, -1.0)), "{min:?}");
        assert!(near(max, Vec3::new(11.0, 2.0, 1.0)), "{max:?}");
    }

    /// `Stage::GetBounds` (0x007D2170): the box is the per-axis minimum and maximum over all the points, each axis on its own.
    #[test]
    fn stage_bounds_is_the_per_axis_extent_of_all_points() {
        let points = [
            Vec3::new(3.0, -4.0, 0.0),
            Vec3::new(-2.0, 5.0, 1.0),
            Vec3::new(0.0, 0.0, -6.0),
        ];
        let (min, max) = stage_bounds(&points, Vec3::ZERO, Quat::IDENTITY).unwrap();
        assert_eq!(min, Vec3::new(-3.0, -5.0, -7.0));
        assert_eq!(max, Vec3::new(4.0, 6.0, 2.0));
    }

    /// `Stage::GetBounds` (0x007D2170): the extent is widened by 1.0 on each axis, both ends (0x007D227E..0x007D22A7).
    #[test]
    fn stage_bounds_widens_by_one_each_side() {
        let (min, max) = stage_bounds(
            &[Vec3::new(0.0, 0.0, 0.0), Vec3::new(4.0, 2.0, 1.0)],
            Vec3::new(10.0, 0.0, 0.0),
            Quat::IDENTITY,
        )
        .unwrap();
        assert_eq!((min, max), (Vec3::new(9.0, -1.0, -1.0), Vec3::new(15.0, 3.0, 2.0)));
    }

    /// `Stage::GetBounds` (0x007D2170): a lone point gives the box one each side of it.
    #[test]
    fn stage_bounds_of_a_lone_point() {
        let (min, max) = stage_bounds(&[Vec3::new(2.0, -3.0, 0.5)], Vec3::ZERO, Quat::IDENTITY).unwrap();
        assert_eq!((min, max), (Vec3::new(1.0, -4.0, -0.5), Vec3::new(3.0, -2.0, 1.5)));
    }

    /// `Stage::GetBounds` (0x007D2170): the box starts at min 65505 and max -65505 (0x00B07ECC, 0x00B23194), so points all
    /// beyond them leave the start in place before the widening.
    #[test]
    fn stage_bounds_starts_from_plus_minus_65505() {
        let (min, max) = stage_bounds(&[Vec3::new(70000.0, -70000.0, 0.0)], Vec3::ZERO, Quat::IDENTITY).unwrap();
        assert_eq!(min, Vec3::new(65504.0, -70001.0, -1.0));
        assert_eq!(max, Vec3::new(70001.0, -65504.0, 1.0));
    }

    /// `FindActorByTag` (0x007D0510) returns at the first actor whose name is the tag (0x007D0586), in the array's order.
    #[test]
    fn find_actor_by_tag_0x007d0510_finds_the_first_named_actor() {
        assert_eq!(find_actor_by_tag(&["a", "b", "b", "a"], "b"), Some(1));
        assert_eq!(find_actor_by_tag(&["a", "b", "b", "a"], "a"), Some(0));
        assert_eq!(find_actor_by_tag(&["x", "y", "z"], "z"), Some(2));
    }

    /// The names are compared by `std::operator==` (0x004C0DE0, a `wstring::compare`): exact, with case and whitespace.
    #[test]
    fn find_actor_by_tag_0x007d0510_compares_exactly() {
        let names = ["guard", "Captain"];
        for tag in ["captain", "CAPTAIN", "Guard", " guard", "guard ", "guar", "guards"] {
            assert_eq!(find_actor_by_tag(&names, tag), None, "{tag}");
        }
        assert_eq!(find_actor_by_tag(&names, "Captain"), Some(1));
    }

    /// No actor named the tag, or no actors at all, is no actor (the null at 0x007D059E).
    #[test]
    fn find_actor_by_tag_0x007d0510_finds_nothing_without_a_name_match() {
        assert_eq!(find_actor_by_tag(&["a", "b"], "c"), None);
        assert_eq!(find_actor_by_tag(&[], "a"), None);
        assert_eq!(find_actor_by_tag(&[], ""), None);
    }

    /// Builds the tag list `move_henchman_actors_to_end` takes.
    fn tags(list: &[&str]) -> Vec<String> {
        list.iter().map(|t| t.to_string()).collect()
    }

    /// `MoveHenchmanActorsToEnd` (0x007D7E00): each actor whose tag starts `HENCHMAN ` is pushed to the end (0x007D7E88) and
    /// removed from its slot (0x007D7E90), so every henchman comes after every other actor.
    #[test]
    fn move_henchman_actors_to_end_0x007d7e00_puts_henchmen_after_the_rest() {
        let tags = tags(&["HENCHMAN 1", "a", "HENCHMAN 2", "b"]);
        assert_eq!(move_henchman_actors_to_end(&tags), [1, 3, 0, 2]);
        assert_eq!(
            move_henchman_actors_to_end(&self::tags(&["a", "b"])),
            [0, 1],
            "no henchman, nothing moves"
        );
    }

    /// 0x007D7E95..0x007D7E9E: after a removal the index steps back, so the actor moved up into the slot is checked too; two
    /// henchmen side by side both go, and the other actors keep their order.
    #[test]
    fn move_henchman_actors_to_end_0x007d7e00_keeps_the_others_in_order() {
        let tags = tags(&["x", "HENCHMAN 1", "HENCHMAN 2", "y", "z"]);
        assert_eq!(move_henchman_actors_to_end(&tags), [0, 3, 4, 1, 2]);
    }

    /// StartsWith (0x004C2E50) with `HENCHMAN `, 9: the prefix is matched case for case and with its space; a tag of just the
    /// nine characters matches, one shorter or spelled otherwise stays where it is.
    #[test]
    fn move_henchman_actors_to_end_0x007d7e00_matches_the_exact_prefix() {
        let tags = tags(&["henchman 1", "HENCHMAN1", "HENCHMAN_1", "HENCHMAN", "HENCHMAN ", "pc"]);
        assert_eq!(move_henchman_actors_to_end(&tags), [0, 1, 2, 3, 5, 4]);
    }

    /// 0x007D7F4F..0x007D7FD6: the henchmen are put in ascending order of the tag's tenth unit alone; a nine-unit tag reads its
    /// terminator there, 0, and comes first; `HENCHMAN 19` goes before `HENCHMAN 2` (its tenth unit is `1`).
    #[test]
    fn move_henchman_actors_to_end_0x007d7e00_orders_henchmen_by_the_tenth_unit() {
        let tags = tags(&["HENCHMAN 3", "HENCHMAN ", "HENCHMAN 19", "HENCHMAN 2"]);
        assert_eq!(move_henchman_actors_to_end(&tags), [1, 2, 3, 0]);
    }

    /// 0x007D7FD9: slot i is swapped with each later slot j whose key is strictly smaller, not a stable sort: of `2a`, `2b`,
    /// `1`, the `1` swaps with `2a` (the first slot), which lands after `2b`.
    #[test]
    fn move_henchman_actors_to_end_0x007d7e00_swaps_a_smaller_key_into_place() {
        let tags = tags(&["HENCHMAN 2a", "HENCHMAN 2b", "HENCHMAN 1"]);
        assert_eq!(move_henchman_actors_to_end(&tags), [2, 1, 0]);
    }

    /// `MoveCrustActorsToEnd` (0x007D80A0): each actor with a crust parent (+0x508 not -1, 0x007D80EA) is pushed to the end
    /// (0x007D8113) and removed from its slot (0x007D811B), so they all come after the rest, in the order they had.
    #[test]
    fn move_crust_actors_to_end_0x007d80a0_puts_crust_actors_after_the_rest() {
        assert_eq!(move_crust_actors_to_end(&[true, false, true, false]), [1, 3, 0, 2]);
        assert_eq!(
            move_crust_actors_to_end(&[false, false]),
            [0, 1],
            "no crust actor, nothing moves"
        );
        assert_eq!(
            move_crust_actors_to_end(&[true, true]),
            [0, 1],
            "all crust, their order kept"
        );
        assert_eq!(move_crust_actors_to_end(&[]), [] as [usize; 0]);
    }

    /// 0x007D8123: after a removal the index steps back, so the actor moved up into the slot is checked too; crust actors side
    /// by side all go, and the others keep their order.
    #[test]
    fn move_crust_actors_to_end_0x007d80a0_keeps_the_others_in_order() {
        assert_eq!(
            move_crust_actors_to_end(&[false, true, true, false, false]),
            [0, 3, 4, 1, 2]
        );
    }

    /// CutscenePlayer::Update (0x007E3D30) runs `MoveCrustActorsToEnd` (0x007E3DDF) over the list `MoveHenchmanActorsToEnd`
    /// (0x007E3DD8) left: a crust henchman goes after the henchmen without one, and the henchmen keep their number order.
    #[test]
    fn move_crust_actors_to_end_0x007d80a0_runs_over_the_henchman_order() {
        let tags: Vec<String> = ["HENCHMAN 1", "a", "HENCHMAN 3", "HENCHMAN 2", "b"]
            .map(String::from)
            .to_vec();
        assert_eq!(bind_order(&tags, &[true, false, false, false, true]), [1, 3, 2, 4, 0]);
    }

    /// 0x00691E23 / 0x00691E2A: with a marker the seconds have not reached, the skip seeks there and does nothing else: the
    /// cut is not ended, +0x1B4 is left clear.
    #[test]
    fn skip_cutscene_message_with_a_marker_ahead_only_seeks() {
        let mut clock = Clock::new(30.0, 10.0);
        clock.acc = 1.0;
        let mut stop_on_release = false;
        assert!(handle_message_skip_cutscene_message(
            &mut clock,
            &[0.5, 3.0, 6.0],
            &mut stop_on_release
        ));
        assert_eq!(clock.seek_target, 3.0, "the first marker above the seconds");
        assert!(!clock.ended);
        assert!(!stop_on_release);
    }

    /// 0x00691E32 / 0x00691E3F: with no marker left, or none at all, +0x1B4 is set and the cut is skipped to its end.
    #[test]
    fn skip_cutscene_message_with_no_marker_left_sets_the_byte_and_ends() {
        for markers in [&[][..], &[1.0, 2.0][..]] {
            let mut clock = Clock::new(30.0, 10.0);
            clock.acc = 2.0;
            let mut stop_on_release = false;
            assert!(!handle_message_skip_cutscene_message(
                &mut clock,
                markers,
                &mut stop_on_release
            ));
            assert!(clock.ended, "skipped to its end");
            assert!(stop_on_release, "+0x1B4 set");
            assert_eq!(clock.seek_target, 0.0, "no seek");
        }
    }

    /// A marker the seconds stand exactly on is passed over (SeekToNextSkipMarker's strict less-than): with it the last,
    /// the skip ends the cut.
    #[test]
    fn skip_cutscene_message_on_the_last_marker_ends() {
        let mut clock = Clock::new(30.0, 10.0);
        clock.acc = 4.0;
        let mut stop_on_release = false;
        assert!(!handle_message_skip_cutscene_message(
            &mut clock,
            &[2.0, 4.0],
            &mut stop_on_release
        ));
        assert!(clock.ended && stop_on_release);
    }

    /// Skip after skip: each goes to the next marker in turn, and only the one after the last ends the cut.
    #[test]
    fn skip_cutscene_message_goes_through_the_markers_then_ends() {
        let markers = [2.0, 5.0];
        let mut clock = Clock::new(30.0, 10.0);
        let mut stop_on_release = false;
        for &m in &markers {
            assert!(handle_message_skip_cutscene_message(
                &mut clock,
                &markers,
                &mut stop_on_release
            ));
            assert_eq!(clock.seek_target, m);
            assert!(!clock.ended && !stop_on_release);
            // The update that runs the seek brings the seconds to the marker.
            clock.acc = m;
        }
        assert!(!handle_message_skip_cutscene_message(
            &mut clock,
            &markers,
            &mut stop_on_release
        ));
        assert!(clock.ended && stop_on_release);
    }

    /// `Actor::Bind` 0x007E36B0 (0x007E37EF..0x007E3837): the put-back flag it hands `BindObjectToActor` is set where the cut
    /// has no conversation (+0x23C zero, the JZ at 0x007E37FC), whoever the object is; in a conversation's cut only where
    /// the cut's +0x11D flag is set (0x007E37FE) and the object is the party's leader (0x007E3827).
    #[test]
    fn actor_bind_0x007e36b0_puts_back_all_of_a_scripts_cut_and_a_flagged_lines_leader() {
        assert!(bind_put_back(false, false, 1, 2));
        assert!(bind_put_back(false, true, 1, 1));
        assert!(bind_put_back(true, true, 2, 2));
        assert!(!bind_put_back(true, true, 1, 2), "not the leader");
        assert!(!bind_put_back(true, false, 2, 2), "the leader, the flag clear");
    }

    /// 0x007E0D72, 0x007E0DA5: an actor whose id (+0x1C) is -1 is destroyed and none is answered.
    #[test]
    fn add_actor_0x007e0d20_drops_an_actor_of_id_minus_one() {
        assert!(!actor_kept(-1));
    }

    /// The file's id is unsigned (`CutsceneActor::id`); its all-ones value is the -1 the exe compares against.
    #[test]
    fn add_actor_0x007e0d20_takes_an_unsigned_all_ones_id_as_minus_one() {
        assert!(!actor_kept(u32::MAX.cast_signed()));
        assert!(actor_kept(0x7FFF_FFFF_u32.cast_signed()));
    }

    /// `CutscenePlayer::Update` (0x007E3D30), state 2: a cut with a movie of its own (+0x138 not 0, 0x007E421A) hands it to
    /// `ForScript_PlayMovie` with ".bik" appended (0x00B235F8, 0x007E424D): queued, the OnMovie ducking played and the movie
    /// mode filed unforced and its not-finished byte set; the player goes to state 7 (0x007E4243) and that update, with no
    /// step made, answers true (0x007E44F5).
    #[test]
    fn update_0x007e3d30_a_cut_with_its_own_movie_asks_for_it_and_answers_true() {
        let mut ending = false;
        let mut world = crate::world::World::default();
        let before = world.game_mode_controller.mode();
        assert_eq!(update_cut_movie("intro", &mut ending, &mut world), Some(true));
        assert!(ending, "state 7");
        assert_eq!(world.interface.movies, vec![format!("intro{MOVIE_EXTENSION}")]);
        assert!(world.interface.movie.active);
        assert!(world.game_mode_controller.request_waiting());
        assert_eq!(world.game_mode_controller.mode(), before, "filed, not switched");
        assert!(
            world
                .interface
                .sounds
                .contains(&crate::gui::sound::SoundRequest::Engine(
                    crate::audio::ducking::ON_MOVIE
                ))
        );
    }

    /// `CutscenePlayer::Update` (0x007E3D30): once its own movie was asked for, the player's later updates (state 7,
    /// 0x007E458F) do nothing: the movie is asked for once.
    #[test]
    fn update_0x007e3d30_asks_for_the_cut_movie_once() {
        let mut ending = false;
        let mut world = crate::world::World::default();
        update_cut_movie("intro", &mut ending, &mut world);
        let asked = (world.interface.movies.clone(), world.interface.sounds.len());
        update_cut_movie("intro", &mut ending, &mut world);
        update_cut_movie("intro", &mut ending, &mut world);
        assert_eq!((world.interface.movies.clone(), world.interface.sounds.len()), asked);
        assert!(ending);
    }

    /// `CutscenePlayer::Update` (0x007E3D30): the state 7 its own movie sets (0x007E4243) is not the clock's end (+0x18, set
    /// only at 0x007E43AC): the clock is as it was, so a line's cut is not finished by it (`IsFinished` 0x007CD290 reads +0x18,
    /// and the dialogue mode ignores the update's answer, 0x0068DF79).
    #[test]
    fn update_0x007e3d30_the_cut_movie_does_not_end_the_clock() {
        let clock = Clock::new(30.0, 10.0);
        let mut ending = false;
        let mut world = crate::world::World::default();
        update_cut_movie("intro", &mut ending, &mut world);
        update_cut_movie("intro", &mut ending, &mut world);
        assert_eq!(clock, Clock::new(30.0, 10.0), "no step, no end");
        assert!(!crate::conversation::cutscene::player::is_finished(
            clock.ended,
            false,
            false
        ));
    }

    /// `CutscenePlayer::Update` (0x007E3D30): with no movie of its own (+0x138 0, 0x007E4221) nothing is queued, the state
    /// stays 3 (0x007E41D6) and the cut steps, every update.
    #[test]
    fn update_0x007e3d30_a_cut_with_no_movie_plays_on() {
        let mut ending = false;
        let mut world = crate::world::World::default();
        for _ in 0..3 {
            assert_eq!(update_cut_movie("", &mut ending, &mut world), None);
        }
        assert!(!ending);
        assert!(world.interface.movies.is_empty() && world.interface.sounds.is_empty());
        assert!(!world.interface.movie.active && !world.game_mode_controller.request_waiting());
    }

    /// `CutscenePlayer::Update` (0x007E3D30): in state 7 the update makes no step and answers false (0x007E458F-0x007E45A7),
    /// from the update after the one that set it, which answers true (0x007E44D2, 0x007E44F5).
    #[test]
    fn update_0x007e3d30_answers_false_in_the_ending_state() {
        let mut ending = false;
        let mut world = crate::world::World::default();
        assert_eq!(update_cut_movie("intro", &mut ending, &mut world), Some(true));
        assert_eq!(update_cut_movie("intro", &mut ending, &mut world), Some(false));
        assert_eq!(update_cut_movie("intro", &mut ending, &mut world), Some(false));
        // The state alone decides it, whatever the name.
        assert_eq!(update_cut_movie("", &mut true, &mut world), Some(false));
    }

    /// `CutscenePlayer::Update` (0x007E3D30), state 3: the first update (warm-up 0) steps by none with `playAll` false and adds
    /// none of the frame's seconds (0x007E43CC-0x007E43F3).
    #[test]
    fn update_0x007e3d30_the_first_update_steps_by_none_and_adds_nothing() {
        let mut clock = Clock::new(30.0, 10.0);
        let step = clock.update(0.5);
        assert_eq!(
            step,
            ClockStep {
                dt: 0.0,
                play_all: false,
                reset: false
            }
        );
        assert_eq!((clock.acc, clock.t), (0.0, 0.0));
    }

    /// `CutscenePlayer::Update` (0x007E3D30), state 3: the second update (warm-up 1) steps by none with `playAll` true
    /// (0x007E42D9), and every later one adds the frame's seconds (0x007E42EB).
    #[test]
    fn update_0x007e3d30_the_second_update_adds_none_and_later_ones_add_the_frame() {
        let mut clock = Clock::new(10.0, 10.0);
        clock.update(0.5);
        let second = clock.update(0.5);
        assert_eq!((second.dt, second.play_all, clock.acc), (0.0, true, 0.0));
        clock.update(0.5);
        assert_eq!(clock.acc, 0.5);
        clock.update(0.25);
        assert_eq!(clock.acc, 0.75);
    }

    /// `CutscenePlayer::Update` (0x007E3D30), state 3: the frame is `ftol(seconds * fps + 0.5)` (0x007E4389-0x007E4392, the
    /// half at 0x00AE70F8), so the nearest frame; the time shown is frame / fps, and the step's seconds are that time less the
    /// one before (0x007E43B0-0x007E43C7).
    #[test]
    fn update_0x007e3d30_shows_the_nearest_frame_and_steps_by_the_time_shown() {
        let mut clock = Clock::new(10.0, 10.0);
        clock.update(0.0);
        clock.update(0.0);
        let first = clock.update(0.14);
        assert!((clock.t - 0.1).abs() < 1e-6, "1.4 frames show frame 1");
        assert!((first.dt - 0.1).abs() < 1e-6);
        let second = clock.update(0.02);
        assert!((clock.t - 0.2).abs() < 1e-6, "1.6 frames show frame 2");
        assert!((second.dt - 0.1).abs() < 1e-6);
        let third = clock.update(0.0);
        assert_eq!(third.dt, 0.0, "the same frame steps by none");
    }
}

/// Contracts of the cutscene player, through core's public API (the exe's address in each name).
#[cfg(test)]
mod cutscene_tests {
    use crate::conversation::cutscene::actions::ActionKind;
    use crate::conversation::cutscene::cut_player::Clock;
    use crate::conversation::cutscene::cut_player::HENCHMAN_TARGET;
    use crate::conversation::cutscene::cut_player::find_actor_by_id;
    use crate::conversation::cutscene::tests_support::Act;
    use crate::conversation::cutscene::tests_support::BYSTANDER;
    use crate::conversation::cutscene::tests_support::FRAME;
    use crate::conversation::cutscene::tests_support::HENCHMAN;
    use crate::conversation::cutscene::tests_support::HENCHMAN_ID;
    use crate::conversation::cutscene::tests_support::OTHER_KIND;
    use crate::conversation::cutscene::tests_support::SHORT;
    use crate::conversation::cutscene::tests_support::act;
    use crate::conversation::cutscene::tests_support::apply;
    use crate::conversation::cutscene::tests_support::look;
    use crate::rendering::shadow_maps::CREATED_REACHES;
    use crate::rendering::shadow_maps::ShadowReach;

    /// Fixture: no seconds.
    const NONE: f32 = 0.0;
    /// Fixture: the frames a second of the seek test's cut.
    const SEEK_FPS: f32 = 30.0;
    /// Fixture: the run time of the seek test's cut.
    const SEEK_RUN_TIME: f32 = 10.0;
    /// Fixture: the seek test's first skip marker.
    const FIRST_MARKER: f32 = 2.0;
    /// Fixture: the seek test's second skip marker.
    const SECOND_MARKER: f32 = 5.0;
    /// Fixture: the seek test's markers.
    const MARKERS: [f32; 2] = [FIRST_MARKER, SECOND_MARKER];

    /// CutscenePlayer::Update 0x007E3D30, state 3 (0x007E42A8 not taken): the warm-up count's switch (0x007E42C4, 0x007E42CD,
    /// 0x007E42D2): the first update steps by none (0x007E43CC), the second by none too (0x007E42D9), then the seconds add up
    /// (0x007E42EB) and the time shown is the nearest frame (0x007E438C). The clock ends at the last frame, the frames a second
    /// times the run time truncated (`CutscenePlayer::Load` 0x007E1B27), clamped there once (0x007E43A6); once ended no clamp is
    /// made (0x007E439F), so a cut held at its end (+0x110, 0x007E4418: no Skip once ended, 0x007E440F) runs on past its last
    /// frame.
    #[test]
    fn cutscene_player_update_runs_the_clock_past_the_end_once_ended() {
        let mut clock = Clock::new(30.0, 1.0);
        assert_eq!(clock.update(FRAME).dt, NONE, "the first update steps by none");
        assert_eq!(clock.update(FRAME).dt, NONE, "and the second");
        assert_eq!(clock.t, 0.0);
        let step = clock.update(FRAME).dt;
        assert!((clock.t - 0.5).abs() < 1e-6 && (step - 0.5).abs() < 1e-6);
        assert!(!clock.ended);
        clock.update(0.7);
        assert!(clock.ended, "at the last frame");
        assert!((clock.t - 1.0).abs() < 1e-6, "clamped to it the first time");
        clock.update(0.5);
        assert!(clock.t > 1.5, "once ended the time shown goes on past the last frame");
    }

    /// CutscenePlayer::Update 0x007E3D30, state 3: a seek target (+0x1B0, set by `SeekToNextSkipMarker` 0x007CF2E0 to the first marker
    /// the seconds have not reached, the FCOMPP at 0x007CF323) above the seconds once the frame's are added (0x007E4306 not taken) becomes them,
    /// the actors are reset and `Step` runs with `playAll` false; the target is cleared (0x007E436F), so the next update plays on.
    /// The first update never seeks (0x007E43CC), and a seek with no marker left answers false.
    #[test]
    fn cutscene_player_update_seeks_to_the_next_skip_marker() {
        let mut clock = Clock::new(SEEK_FPS, SEEK_RUN_TIME);
        assert!(clock.seek_to_next_skip_marker(&MARKERS));
        let first = clock.update(SHORT);
        assert!(
            !first.reset && !first.play_all,
            "the first update steps by none, playAll false"
        );
        let seek = clock.update(SHORT);
        assert!(
            seek.reset && !seek.play_all,
            "the second update goes to the marker, resetting"
        );
        assert!((clock.t - FIRST_MARKER).abs() < f32::EPSILON && (seek.dt - FIRST_MARKER).abs() < f32::EPSILON);
        let after = clock.update(FRAME);
        assert!(!after.reset && after.play_all, "the target is cleared");
        assert!(
            clock.seek_to_next_skip_marker(&MARKERS),
            "the marker past the seconds is the second"
        );
        clock.update(SHORT);
        assert!((clock.t - SECOND_MARKER).abs() < f32::EPSILON);
        assert!(!clock.seek_to_next_skip_marker(&MARKERS), "none left past the second");
    }

    /// `CutscenePlayer::SeekToNextSkipMarker` 0x007CF2E0: the first marker, in order, above the seconds (FCOMPP at 0x007CF323)
    /// is stored as the seek target (+0x1B0, 0x007CF351) and the answer is true (0x007CF357).
    #[test]
    fn seek_to_next_skip_marker_takes_the_first_marker_above_the_seconds() {
        let mut clock = Clock::new(SEEK_FPS, SEEK_RUN_TIME);
        clock.acc = 1.0;
        assert!(clock.seek_to_next_skip_marker(&MARKERS));
        assert_eq!(clock.seek_target, FIRST_MARKER);
        clock.acc = 3.0;
        assert!(clock.seek_to_next_skip_marker(&MARKERS));
        assert_eq!(clock.seek_target, SECOND_MARKER, "a marker passed is not a target");
    }

    /// `CutscenePlayer::SeekToNextSkipMarker` 0x007CF2E0: the test is strictly less-than (0x007CF323, TEST AH,5 / JNP), so a marker
    /// the seconds sit on is passed for the next.
    #[test]
    fn seek_to_next_skip_marker_passes_a_marker_equal_to_the_seconds() {
        let mut clock = Clock::new(SEEK_FPS, SEEK_RUN_TIME);
        clock.acc = FIRST_MARKER;
        assert!(clock.seek_to_next_skip_marker(&MARKERS));
        assert_eq!(clock.seek_target, SECOND_MARKER);
        clock.acc = SECOND_MARKER;
        assert!(
            !clock.seek_to_next_skip_marker(&MARKERS),
            "the last marker reached leaves none"
        );
    }

    /// `CutscenePlayer::SeekToNextSkipMarker` 0x007CF2E0: with no marker above the seconds, or none at all, the answer is false
    /// (0x007CF38C) and the seek target is not written (the path from 0x007CF36D stores nothing).
    #[test]
    fn seek_to_next_skip_marker_with_none_left_answers_false_and_keeps_the_target() {
        let mut clock = Clock::new(SEEK_FPS, SEEK_RUN_TIME);
        assert!(!clock.seek_to_next_skip_marker(&[]), "no markers at all");
        assert_eq!(clock.seek_target, 0.0);
        clock.acc = 1.0;
        assert!(clock.seek_to_next_skip_marker(&MARKERS));
        clock.acc = 6.0;
        assert!(!clock.seek_to_next_skip_marker(&MARKERS));
        assert_eq!(clock.seek_target, FIRST_MARKER, "the earlier target stays");
    }

    /// CutscenePlayer::Load 0x007E1910 (0x007E1B27: `_ftol2_sse` of fps * run time): the last frame is truncated, not rounded, so a
    /// run time of 0.99 s at 30 frames a second ends at frame 29.
    #[test]
    fn cutscene_player_update_ends_at_the_truncated_last_frame() {
        let mut clock = Clock::new(30.0, 0.99);
        clock.update(0.0);
        clock.update(0.0);
        clock.update(0.97);
        assert!(clock.ended, "frame 29 (0.9667 s) is the last");
        assert!((clock.t - 29.0 / 30.0).abs() < 1e-6);
    }

    /// FindActorJumpedToPlaceAt 0x007D0360: of the actors with a JumpToPlace (25) action of the tag begun by the time, the one whose
    /// action stops the latest; there is no test against the action's own stop.
    #[test]
    fn find_actor_jumped_to_place_at_takes_the_latest_stop_among_those_begun() {
        use crate::conversation::cutscene::cut_player::find_actor_jumped_to_place_at;
        let jumps = vec![
            vec![("a", 0.0, 3.0)],
            vec![("a", 1.0, 9.0), ("b", 0.0, 99.0)],
            vec![("a", 5.0, 50.0)],
        ];
        assert_eq!(find_actor_jumped_to_place_at(&jumps, "a", 2.0), Some(1));
        assert_eq!(find_actor_jumped_to_place_at(&jumps, "a", 6.0), Some(2));
        assert_eq!(find_actor_jumped_to_place_at(&jumps, "a", -1.0), None);
        assert_eq!(find_actor_jumped_to_place_at(&jumps, "c", 6.0), None);
    }

    /// FindActorJumpedToPlaceAt 0x007D0360: the tag is matched exactly (std::operator== at 0x007D041A); a tag differing in case,
    /// by a space or as a prefix picks no actor.
    #[test]
    fn find_actor_jumped_to_place_at_matches_the_tag_exactly() {
        use crate::conversation::cutscene::cut_player::find_actor_jumped_to_place_at;
        let jumps = vec![
            vec![("Place", 0.0, 4.0)],
            vec![("place ", 0.0, 5.0), ("Plac", 0.0, 6.0)],
        ];
        assert_eq!(find_actor_jumped_to_place_at(&jumps, "Place", 1.0), Some(0));
        assert_eq!(find_actor_jumped_to_place_at(&jumps, "place", 1.0), None);
        assert_eq!(find_actor_jumped_to_place_at(&jumps, "Pla", 1.0), None);
    }

    /// FindActorJumpedToPlaceAt 0x007D0360: an action counts from its start on (start <= time, the FCOMPP at 0x007D042A takes
    /// equality), and still counts after its own stop; a start of NaN never counts.
    #[test]
    fn find_actor_jumped_to_place_at_counts_an_action_from_its_start_and_past_its_stop() {
        use crate::conversation::cutscene::cut_player::find_actor_jumped_to_place_at;
        let jumps = vec![vec![("a", 2.0, 3.0)]];
        assert_eq!(find_actor_jumped_to_place_at(&jumps, "a", 2.0), Some(0));
        assert_eq!(find_actor_jumped_to_place_at(&jumps, "a", 1.5), None);
        assert_eq!(find_actor_jumped_to_place_at(&jumps, "a", 100.0), Some(0));
        let nan = vec![vec![("a", f32::NAN, 3.0)]];
        assert_eq!(find_actor_jumped_to_place_at(&nan, "a", 100.0), None);
    }

    /// FindActorJumpedToPlaceAt 0x007D0360: the best stop starts at 0 (0x007D0363), so an action stopping before 0 never counts and
    /// one stopping at 0 does; a later stop replaces an earlier one whatever the list order.
    #[test]
    fn find_actor_jumped_to_place_at_takes_the_latest_stop_from_zero() {
        use crate::conversation::cutscene::cut_player::find_actor_jumped_to_place_at;
        assert_eq!(
            find_actor_jumped_to_place_at(&[vec![("a", -5.0, -1.0)]], "a", 0.0),
            None
        );
        assert_eq!(
            find_actor_jumped_to_place_at(&[vec![("a", -5.0, 0.0)]], "a", 0.0),
            Some(0)
        );
        let jumps = vec![vec![("a", 0.0, 8.0)], vec![("a", 0.0, 2.0)]];
        assert_eq!(find_actor_jumped_to_place_at(&jumps, "a", 1.0), Some(0));
    }

    /// FindActorJumpedToPlaceAt 0x007D0360: a stop equal to the best so far replaces it (best <= stop at 0x007D043A), so of tied
    /// actors the later in the list wins, and a later action of an earlier actor taking the tie back wins again.
    #[test]
    fn find_actor_jumped_to_place_at_gives_a_tie_to_the_later() {
        use crate::conversation::cutscene::cut_player::find_actor_jumped_to_place_at;
        let jumps = vec![vec![("a", 0.0, 5.0)], vec![("a", 0.0, 5.0)], vec![("a", 0.0, 4.0)]];
        assert_eq!(find_actor_jumped_to_place_at(&jumps, "a", 1.0), Some(1));
        let within = vec![
            vec![("a", 0.0, 5.0)],
            vec![("a", 0.0, 5.0)],
            vec![("b", 0.0, 9.0), ("a", 0.0, 5.0)],
        ];
        assert_eq!(find_actor_jumped_to_place_at(&within, "a", 1.0), Some(2));
    }

    /// FindActorJumpedToPlaceAt 0x007D0360: with no actor, or no action of the tag begun, it answers none (local_c starts null at
    /// 0x007D0371).
    #[test]
    fn find_actor_jumped_to_place_at_answers_none_when_nothing_counts() {
        use crate::conversation::cutscene::cut_player::find_actor_jumped_to_place_at;
        assert_eq!(find_actor_jumped_to_place_at(&[], "a", 1.0), None);
        assert_eq!(find_actor_jumped_to_place_at(&[vec![], vec![]], "a", 1.0), None);
        assert_eq!(find_actor_jumped_to_place_at(&[vec![("a", 2.0, 9.0)]], "a", 1.0), None);
    }

    /// FindActorJumpedToPlaceAt 0x007D0360: the answer is the actor's position in the list it is given (the player's list at
    /// +0x1CC), an actor with no matching action keeping its place.
    #[test]
    fn find_actor_jumped_to_place_at_answers_the_position_in_the_list() {
        use crate::conversation::cutscene::cut_player::find_actor_jumped_to_place_at;
        let jumps = vec![vec![], vec![("b", 0.0, 7.0)], vec![], vec![("a", 0.0, 1.0)]];
        assert_eq!(find_actor_jumped_to_place_at(&jumps, "a", 1.0), Some(3));
    }

    /// FindActorById 0x007D0470: the actor whose id (+0x1C, compared at 0x007D04BE) is the one asked for, by its position.
    #[test]
    fn find_actor_by_id_answers_the_actor_of_that_id() {
        let ids = [4, -3, 9, 0];
        assert_eq!(find_actor_by_id(&ids, 9), Some(2));
        assert_eq!(find_actor_by_id(&ids, -3), Some(1));
        assert_eq!(find_actor_by_id(&ids, 0), Some(3));
    }

    /// FindActorById 0x007D0470: the walk runs from the list's front and stops at the first match (0x007D04C1), so of actors
    /// sharing an id the first answers.
    #[test]
    fn find_actor_by_id_takes_the_first_of_a_shared_id() {
        let ids = [1, 6, 2, 6, 6];
        assert_eq!(find_actor_by_id(&ids, 6), Some(1));
    }

    /// FindActorById 0x007D0470: an id no actor has, or an empty list, answers none (0x007D04FB).
    #[test]
    fn find_actor_by_id_answers_none_for_an_id_no_actor_has() {
        assert_eq!(find_actor_by_id(&[1, 2, 3], 4), None);
        assert_eq!(find_actor_by_id(&[1, 2, 3], -1), None);
        assert_eq!(find_actor_by_id(&[], 1), None);
    }

    /// Fixture: a head-tracking target of any id but 0xEE6B2800.
    const OTHER_TARGET: i32 = 9;
    /// Fixture: the literal `ApplyHenchmanActions` compares a head-tracking target with.
    const COMPARED_LITERAL: u32 = 0xEE6B_2800;

    /// Fixture: how close two floats are taken to be equal.
    const SLACK: f32 = 1e-4;

    /// 0x007DF1BC: each of the template's actions is added to the henchman, after the actions kept.
    #[test]
    fn apply_henchman_actions_adds_the_template_after_the_kept_actions() {
        let mut actors = vec![vec![act(ActionKind::PlayAnimation, 'a')], vec![]];
        apply(
            &mut actors,
            HENCHMAN,
            &[act(ActionKind::PlayAnimation, 'h'), act(ActionKind::SpeakLine, 'i')],
        );
        assert_eq!(
            actors[HENCHMAN].iter().map(|a| a.tag).collect::<Vec<_>>(),
            ['a', 'h', 'i'],
            "the template's animation is added after the strip, so it stays"
        );
        assert!(actors[BYSTANDER].is_empty());
    }

    /// 0x007DF2A8, 0x007DF2B1, 0x007DF2BB: a head-tracking action aimed at 0xEE6B2800 is removed from the henchman and aimed at its id on
    /// every other actor; other targets and other types stay; the template's own head-tracking action aimed at it is removed too (the
    /// walk follows the adding).
    #[test]
    fn apply_henchman_actions_retargets_the_henchman_target_to_the_henchman() {
        let mut other_kind = look(HENCHMAN_TARGET, 'd');
        other_kind.kind = OTHER_KIND;
        let mut actors = vec![
            vec![look(HENCHMAN_TARGET, 'a'), look(OTHER_TARGET, 'b')],
            vec![look(HENCHMAN_TARGET, 'c'), other_kind.clone(), look(OTHER_TARGET, 'e')],
        ];
        apply(&mut actors, HENCHMAN, &[look(HENCHMAN_TARGET, 'f')]);
        assert_eq!(actors[HENCHMAN], [look(OTHER_TARGET, 'b')]);
        assert_eq!(
            actors[BYSTANDER],
            [look(HENCHMAN_ID, 'c'), other_kind, look(OTHER_TARGET, 'e')]
        );
        assert_eq!(
            HENCHMAN_TARGET as u32, COMPARED_LITERAL,
            "the literal compared at 0x007DF2B1"
        );
    }

    /// 0x007DF2A4 and 0x007DF2AA must both match: a head-tracking action aimed elsewhere, and an action of another type holding
    /// 0xEE6B2800 where the target sits, are left as they are, on the henchman and on the others.
    #[test]
    fn apply_henchman_actions_0x007df120_needs_both_the_head_tracking_type_and_the_henchman_target() {
        let other_kind = Act {
            kind: ActionKind::Sound as u8,
            target: HENCHMAN_TARGET,
            tag: 'b',
        };
        let list = vec![look(OTHER_TARGET, 'a'), other_kind];
        let mut actors = vec![list.clone(), list.clone()];
        apply(&mut actors, HENCHMAN, &[]);
        assert_eq!(actors[HENCHMAN], list);
        assert_eq!(actors[BYSTANDER], list);
    }

    /// 0x007DF12E: no henchman actor, nothing is done.
    #[test]
    fn apply_henchman_actions_does_nothing_without_a_henchman_actor() {
        let mut actors = vec![vec![look(HENCHMAN_TARGET, 'a')]];
        apply(&mut actors, BYSTANDER, &[look(OTHER_TARGET, 'b')]);
        assert_eq!(actors, [vec![look(HENCHMAN_TARGET, 'a')]]);
    }

    /// Fixture: a shadow range of a cut.
    const RANGE: f32 = 12.0;

    /// CutscenePlayer::Load 0x007E219C and ShadowMaps::ResetMatrices 0x00452D1A: the cut's range squared becomes the far reach squared, and
    /// the old override is kept for the teardown, which leaves the far reach alone.
    #[test]
    fn cutscene_player_load_squares_the_shadow_range_into_the_far_reach() {
        let near = CREATED_REACHES.0;
        let mut reach = ShadowReach::default();
        let kept = reach.begin_cut(RANGE + near);
        reach.update(near);
        assert!((reach.update(near) - (RANGE + near)).abs() < SLACK);
        // The teardown puts back the override only: the far reach squared stays what the range made it (nothing in
        // ResetMatrices writes it back), until a level change stores another.
        reach.end_cut(kept);
        assert!((reach.update(near) - (RANGE + near)).abs() < SLACK);
        reach.set_detail_far(CREATED_REACHES.1);
        assert_eq!(reach.update(near), CREATED_REACHES.1);
    }
}

#[cfg(test)]
mod euler_tests {
    use super::*;
    use crate::conversation::cutscene::actor::dispatch_mapped_sounds;

    /// 0x007E20B2: the byte read for field 5012 defaults to 1, so a cut whose file has no such field fires its clips' events.
    #[test]
    fn load_0x007e1910_fires_clip_events_where_the_file_has_no_field() {
        assert!(load_fires_clip_events(None));
    }

    /// 0x007E20D0, 0x007E20DB: a byte of 0 clears the flag the constructor set.
    #[test]
    fn load_0x007e1910_a_zero_byte_stops_the_clip_events() {
        assert!(!load_fires_clip_events(Some(0)));
    }

    /// 0x007E20DB: `SETNZ`, so any byte but 0 sets the flag, not 1 alone.
    #[test]
    fn load_0x007e1910_any_other_byte_fires_the_clip_events() {
        assert!(load_fires_clip_events(Some(1)));
        assert!(load_fires_clip_events(Some(2)));
        assert!(load_fires_clip_events(Some(255)));
    }

    /// The flag Load stores at 0x007E20E1 is the one `DispatchMappedCreatureAnimationSounds` (0x007CE560) tests: a cut whose
    /// file writes 0 dispatches no clip sounds even for a mapped creature, and one without the field does.
    #[test]
    fn load_0x007e1910_a_cut_that_stops_its_events_silences_a_mapped_creature() {
        assert!(!dispatch_mapped_sounds(true, load_fires_clip_events(Some(0))));
        assert!(dispatch_mapped_sounds(true, load_fires_clip_events(None)));
        assert!(!dispatch_mapped_sounds(false, load_fires_clip_events(None)));
    }

    /// 0x007E1A14 to 0x007E1A2B: a cut that requires an area fails (state 6) where none is current.
    #[test]
    fn load_0x007e1910_fails_a_cut_that_requires_an_area_with_none_current() {
        assert_eq!(load_state(true, false), STATE_FAILED);
        assert_eq!(STATE_FAILED, 6);
    }

    /// 0x007E1A30: a cut that does not require an area loads with none current.
    #[test]
    fn load_0x007e1910_loads_a_cut_that_requires_no_area_with_none_current() {
        assert_eq!(load_state(false, false), STATE_LOADED);
    }

    /// 0x007E21DF: a cut that loads is left in state 0, whether or not it required the area that is current.
    #[test]
    fn load_0x007e1910_leaves_a_loaded_cut_in_state_zero() {
        assert_eq!(load_state(true, true), 0);
        assert_eq!(load_state(false, true), 0);
        assert_eq!(STATE_LOADED, 0);
    }

    /// 0x007E1A94: the run time read defaults to 0, so the last frame is 0 and the clock ends on its first frame shown.
    #[test]
    fn load_0x007e1910_a_file_without_a_run_time_ends_at_frame_zero() {
        let mut clock = Clock::new(30.0, 0.0);
        clock.update(0.0);
        assert!(!clock.ended, "the first update shows no frame");
        clock.update(0.0);
        assert!(clock.ended);
        assert_eq!(clock.t, 0.0);
    }

    /// 0x007E1B27: the product is truncated toward zero, so 24 frames a second over 1.99 s end at frame 47 (47.76), not 48.
    #[test]
    fn load_0x007e1910_truncates_the_last_frame() {
        let mut clock = Clock::new(24.0, 1.99);
        clock.update(0.0);
        clock.update(0.0);
        clock.update(1.99);
        assert!(clock.ended);
        assert!((clock.t - 47.0 / 24.0).abs() < 1e-6);
    }
}

#[cfg(test)]
mod teardown_tests {
    use super::*;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// A world with an area and one object of `kind` in it at `at` facing `facing`.
    fn one(kind: ObjectType, at: Vec3, facing: f32) -> (World, u32) {
        let mut w = World::default();
        let module = w.module();
        let area = w.add(ObjectType::Area, "area", "area", module, Vec3::ZERO);
        let o = w.add(kind, "o", "o", area, at);
        w.get_mut(o).unwrap().set_facing(facing);
        (w, o)
    }

    /// `CutscenePlayer::Teardown` (0x007E10A0): an object that is neither a creature (slot +0x10 null) nor a placeable (slot +0x24
    /// null) is passed by (the `JZ` at 0x007E1359 to 0x007E1714), whatever its record says; an id that is no object too.
    #[test]
    fn teardown_0x007e10a0_passes_by_an_object_neither_creature_nor_placeable() {
        for kind in [ObjectType::Item, ObjectType::Waypoint, ObjectType::Trigger] {
            let (w, o) = one(kind, Vec3::ZERO, 0.0);
            assert_eq!(teardown_place(&w, o, true, None), None, "{kind:?}");
            assert_eq!(teardown_place(&w, o, false, Some((Vec3::ZERO, 0.0))), None, "{kind:?}");
        }
        let (w, o) = one(ObjectType::Creature, Vec3::ZERO, 0.0);
        assert_eq!(teardown_place(&w, o + 1000, false, None), None);
    }

    /// 0x007E1381 and 0x007E138B: a placeable goes back to its bind place whatever the record's put-back byte (+0x38), even
    /// where it still stands exactly as bound; a creature goes back there when the byte is set, moved or not (0x007E1513).
    #[test]
    fn teardown_0x007e10a0_puts_back_a_placeable_always_and_a_creature_with_the_byte() {
        let at = Vec3::new(1.0, 2.0, 3.0);
        let (w, p) = one(ObjectType::Placeable, at, 90.0);
        let facing = w.get(p).unwrap().facing();
        for put_back in [false, true] {
            assert_eq!(
                teardown_place(&w, p, put_back, Some((at, facing))),
                Some(TeardownPlace::Bound)
            );
            assert_eq!(
                teardown_place(&w, p, put_back, Some((Vec3::ZERO, 0.0))),
                Some(TeardownPlace::Bound)
            );
        }
        let (w, c) = one(ObjectType::Creature, at, 90.0);
        let facing = w.get(c).unwrap().facing();
        assert_eq!(
            teardown_place(&w, c, true, Some((at, facing))),
            Some(TeardownPlace::Bound)
        );
        assert_eq!(
            teardown_place(&w, c, true, Some((Vec3::ZERO, 0.0))),
            Some(TeardownPlace::Bound)
        );
    }

    /// 0x007E13D5 and 0x007E13FC: a creature not put back whose place and orientation both exactly equal the record's goes to
    /// its stage end place (0x007E1402 on); with no record kept it is taken as unmoved.
    #[test]
    fn teardown_0x007e10a0_sends_an_unmoved_creature_to_the_stage() {
        let at = Vec3::new(1.0, 2.0, 3.0);
        let (w, c) = one(ObjectType::Creature, at, 45.0);
        let facing = w.get(c).unwrap().facing();
        assert_eq!(
            teardown_place(&w, c, false, Some((at, facing))),
            Some(TeardownPlace::Stage)
        );
        assert_eq!(teardown_place(&w, c, false, None), Some(TeardownPlace::Stage));
    }

    /// 0x007E142D..0x007E14A5: the stage end place is the stage's place plus FinalPos turned by the stage's orientation; the
    /// facing is the bearing of the forward axis (0, 1, 0) turned by stage x FinalOri with its z dropped, so a FinalOri pitched
    /// up adds nothing to it. On an identity stage the place is the stage's plus FinalPos and the facing FinalOri's own turn.
    #[test]
    fn teardown_0x007e10a0_stage_place_is_on_the_stage_and_its_facing_flat() {
        let quarter_z = Quat::from_xyzw(
            0.0,
            0.0,
            std::f32::consts::FRAC_1_SQRT_2,
            std::f32::consts::FRAC_1_SQRT_2,
        );
        let pitch = 30f32.to_radians() / 2.0;
        let pitched = Quat::from_xyzw(pitch.sin(), 0.0, 0.0, pitch.cos());
        let (at, facing) = teardown_stage_place(
            (Vec3::new(100.0, 0.0, 5.0), quarter_z),
            Vec3::new(10.0, 0.0, 2.0),
            pitched,
        );
        let want = Vec3::new(100.0, 10.0, 7.0);
        assert!((at.x - want.x).abs() < 1e-4 && (at.y - want.y).abs() < 1e-4 && (at.z - want.z).abs() < 1e-4);
        assert!((facing - 90.0).abs() < 1e-3, "{facing}");
        let (at, facing) = teardown_stage_place(
            (Vec3::new(1.0, 2.0, 3.0), Quat::IDENTITY),
            Vec3::new(10.0, 0.0, 0.0),
            quarter_z,
        );
        assert_eq!(at, Vec3::new(11.0, 2.0, 3.0));
        assert!((facing - 90.0).abs() < 1e-3, "{facing}");
    }

    /// `Vector3::Equals` (0x004D4EB0) of the place, then of the orientation: a difference in either leaves the creature where
    /// it stands now (`SetPosition` with its own place, 0x007E1503).
    #[test]
    fn teardown_0x007e10a0_leaves_a_moved_creature_where_it_stands() {
        let at = Vec3::new(1.0, 2.0, 3.0);
        let (w, c) = one(ObjectType::Creature, at, 45.0);
        let facing = w.get(c).unwrap().facing();
        let moved = Vec3::new(1.0, 2.0, 4.0);
        assert_eq!(
            teardown_place(&w, c, false, Some((moved, facing))),
            Some(TeardownPlace::Current),
            "place"
        );
        assert_eq!(
            teardown_place(&w, c, false, Some((at, facing + 10.0))),
            Some(TeardownPlace::Current),
            "orientation"
        );
    }
}
