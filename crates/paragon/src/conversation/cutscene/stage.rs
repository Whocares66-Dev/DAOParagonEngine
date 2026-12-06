//! The cutscene's stage: the view of the place it plays at, its camera's tag, the henchman's actions.

use crate::conversation::cutscene::JUMP_TO_PLACE;
use crate::vector::ToCore;
use crate::vector::ToGlam;
use bevy::prelude::*;
use paragon_core::conversation::cutscene::step;
use paragon_formats::cutscene::{Action, Cutscene, JumpToCamera, Kind};
use paragon_formats::stage::Stage;

/// The tag of the stage camera a JumpToCamera goes to (its first run, 0x007DF35F to 0x007DF45D;
/// lib-agent-2, DAOLib dev/CUTSCENES.md, #203): with CutsceneActionStageCameraHenchman (5571, which
/// wins) the default camera (StagePlaceDefaultCamera) of the place the henchman's actor is first
/// sent to by a JumpToPlace, or the action's own tag where that actor has none, or "" where there
/// is no henchman's actor; with CutsceneActionStageCameraDefault (5570) the default camera of the
/// place the action's tag names (0x007D1E10, "" where no place has it); else the tag itself.
pub(super) fn camera_tag(x: &JumpToCamera, file: &Stage, cut: &Cutscene, henchman: Option<usize>) -> String {
    let default_of = |place: &str| file.place(place).map(|p| p.default_camera.clone()).unwrap_or_default();
    if x.henchman {
        let Some(actor) = henchman.and_then(|i| cut.actors.get(i)) else {
            return String::new();
        };
        return match actor.actions.iter().find(|a| a.kind.number() == JUMP_TO_PLACE) {
            Some(first) => default_of(place_tag(first)),
            None => x.tag.clone(),
        };
    }
    if x.place_default {
        return default_of(&x.tag);
    }
    x.tag.clone()
}

/// The place a JumpToPlace (25) names (its Tag, 1); empty for an action of another type.
fn place_tag(x: &Action) -> &str {
    match &x.kind {
        Kind::JumpToPlace(jump) => &jump.tag,
        _ => "",
    }
}

/// What a stage camera's look-at reads of the cut (`ActionJumpToCamera::PlaceStageCamera` 0x007DEAF0): the stage, the cut's actors
/// in the player's list order (+0x1CC, [`Playing::step_order`]), their heights by actor, and the ground.
pub(super) struct StageView<'a> {
    pub(super) stage: (Vec3, Quat),
    pub(super) file: Option<&'a Stage>,
    pub(super) cut: &'a Cutscene,
    pub(super) order: &'a [usize],
    pub(super) heights: &'a [f32],
    pub(super) ground: Option<&'a crate::movement::ground::Ground>,
}

impl StageView<'_> {
    /// Over the actors in the player's list order, core's port of `CutscenePlayer::FindActorJumpedToPlaceAt` (0x007D0360,
    /// [`paragon_core::conversation::cutscene::actor_list::find_actor_jumped_to_place_at`]): the actor with a JumpToPlace (25) action of this tag begun by `time` that
    /// stops the latest. This only gathers the stage's actors for it.
    fn jumped_to(&self, tag: &str, time: f32) -> Option<usize> {
        // `ApplyLookAtHeight` takes each place's actor so (the call at 0x007DE095).
        let jumps: Vec<Vec<(&str, f32, f32)>> = self
            .order
            .iter()
            .map(|&a| {
                self.cut.actors[a]
                    .actions
                    .iter()
                    .filter(|x| x.kind.number() == JUMP_TO_PLACE)
                    .map(|x| (place_tag(x), x.start, x.stop))
                    .collect()
            })
            .collect();
        paragon_core::conversation::cutscene::actor_list::find_actor_jumped_to_place_at(&jumps, tag, time)
            .map(|k| self.order[k])
    }

    /// `Actor::GetStagePlacePosition` (0x007D3600) of a tag in the world: the stage's place put by the stage's turn and place
    /// (`RotateVector` of the stage's orientation, plus its position: 0x007DC8B4..); a place the stage lacks is at its origin
    /// (the out vector is zeroed first). The sum is core's [`paragon_core::conversation::cutscene::actor::set_stage_place`], as `ApplyLookAtPitch` makes it
    /// (0x007DE2E3..0x007DE329).
    fn get_stage_place_position(&self, tag: &str) -> paragon_core::math::Vec3 {
        paragon_core::conversation::cutscene::actor::set_stage_place(
            self.stage_local_place(tag).core(),
            self.stage.0.core(),
            self.stage.1.core(),
        )
    }

    /// The stage file's place of a tag, in the stage's frame; the origin where the stage lacks it.
    fn stage_local_place(&self, tag: &str) -> Vec3 {
        self.file
            .and_then(|f| f.place(tag))
            .map_or(Vec3::ZERO, |p| Vec3::from_array(p.position))
    }

    /// `Action::GetGroundDelta` (0x007DC890), core's [`step::get_ground_delta`] over the area's ground (none meets nothing).
    fn get_ground_delta(&self, tag: &str) -> f32 {
        let stage = (self.stage.0.core(), self.stage.1.core());
        step::get_ground_delta(self.stage_local_place(tag).core(), stage, |p, range| {
            self.ground.and_then(|g| g.trace_ground_height(p.to_array(), range))
        })
    }

    /// `PlaceStageCamera`'s follow-up for the camera's LookingAtType (0x007DEC12; `ApplyLookAtPitch`'s call at 0x007DEC25): type 2 pitches toward the place it looks at
    /// (`ApplyLookAtPitch` 0x007DE220, [`paragon_core::conversation::cutscene::actions::apply_look_at_pitch`], with LookingFrom as A and LookingAt as B, 0x007DEAF0's two
    /// strings), type 1 and 3 lift its height (`ApplyLookAtHeight` 0x007DE060, [`paragon_core::conversation::cutscene::actions::apply_look_at_height`], an actor's height less 1.75 at 0x007DE0BE: the primary place, then
    /// each secondary, the text cut at spaces ([`paragon_core::conversation::cutscene::actions::look_at_seconds`])), anything
    /// else nothing. `time` is the action's start (+0x4), at which the actors are looked for. The pose is what the stage put:
    /// its position and orientation.
    pub(super) fn place_stage_camera(
        &self,
        camera: &paragon_formats::stage::Camera,
        time: f32,
        position: Vec3,
        orientation: Quat,
    ) -> (Vec3, Quat) {
        let height_of = |tag: &str| {
            self.jumped_to(tag, time)
                .map(|a| paragon_core::conversation::cutscene::actor::get_height(self.heights.get(a).copied()))
        };
        match camera.looking_at_type {
            2 => {
                let (a, b) = (camera.looking_from.as_str(), camera.looking_at_primary.as_str());
                let (Some(height_b), Some(height_a)) = (height_of(b), height_of(a)) else {
                    return (position, orientation);
                };
                let (position, turn) = paragon_core::conversation::cutscene::actions::apply_look_at_pitch(
                    position.core(),
                    orientation.core(),
                    &paragon_core::conversation::cutscene::actions::PitchPlaces {
                        height_a,
                        ground_delta_a: self.get_ground_delta(a),
                        ground_delta_b: self.get_ground_delta(b),
                        height_b,
                        place_a: self.get_stage_place_position(a),
                        place_b: self.get_stage_place_position(b),
                    },
                );
                (position.glam(), turn.glam())
            }
            1 | 3 => {
                let places: Vec<paragon_core::conversation::cutscene::actions::LookPlace> =
                    std::iter::once(camera.looking_at_primary.as_str())
                        .chain(paragon_core::conversation::cutscene::actions::look_at_seconds(
                            &camera.looking_at_secondary,
                        ))
                        .map(|tag| paragon_core::conversation::cutscene::actions::LookPlace {
                            ground_delta: self.get_ground_delta(tag),
                            actor_height: height_of(tag),
                        })
                        .collect();
                (
                    position
                        + Vec3::Z
                            * paragon_core::conversation::cutscene::actions::apply_look_at_height(
                                camera.looking_at_type,
                                &places,
                            ),
                    orientation,
                )
            }
            _ => (position, orientation),
        }
    }
}

/// The stage of a line's cut: with StageAtCurrentLocation the speaker's place, heading from the
/// speaker to the hero (0x007CD030, 0x007CD040); else the area's StageList entry of the line's
/// ConversationStageName (exact name) nearest the hero, its heading's yaw alone (0x007D2AA0); else none.
/// An empty ConversationStageName is none either way.
///
/// A stage the area does not have is none as well, and `None` is the exe's false: 0x007D2AA0 (ID 20798) returns 0 before it sets the stage, which
/// keeps the player's constructor's identity (0x007E27A7), and its caller in ID 13898 (0x0068E584) does not test
/// the result and plays the cut all the same, so its actors and camera are put in the world's own frame (DAOLib
/// dev/CUTSCENES.md, "The stage"). The exterior's `pre210_flemeth` opened inside Flemeth's hut is such a cut: its
/// stage `pre210st_flemeth` is the exterior's, and the scene plays at the world's origin, some 58 m from the hut's
/// level, in the cleared black frame (#199). Checked in the running game (#292): Wynne's `1p_200_noparty_wynne` lines 259
/// to 265, forced in the Brecilian forest with the party-at-camp flag set, play in the black frame and end with the party
/// at the origin (room -3) there too; the stage is the party camp's (`cam100ar_camp_plains`' StageList), and the line is
/// reached only while the camp's flag is set, which the hero's leaving the camp clears (`paragon_core::scripting::events::controlled_exits_area`).
///
/// `stage_res_ref` is the cut's own CutsceneStageResRef (5017), `stage_name` the line's ConversationStageName and
/// `at_speaker` its ConversationStageAtCurrentLocation. A cut that names no stage of its own is never staged
/// (0x007D2ADF): of the install's line cuts, 30 lines of 27 conversations name a stage for a .cut with none (the mage
/// origin's `jowan_attacks`, the Landsmeet's `den600cs_loghain_execution`, the Proving's `bdc140cs_everd_victory`), and
/// those play in the world's frame their tracks were made in.
///
/// `CutscenePlayer::SetStageByTag` (0x007D2AA0): `None` is its false, after which the cut's stage resource (.stg) is not bound
/// (the find of the type 3 resource, 0x007D2C16, and the store to +0xC0 are on the success path alone, 0x007D2BBC) and the cut's places and
/// cameras have no file to resolve against.
pub(super) fn set_stage_by_tag(
    stage_res_ref: &str,
    stage_name: &str,
    at_speaker: bool,
    area: Option<&crate::world::area::Area>,
    hero: Vec3,
    speaker: Option<Vec3>,
) -> Option<(Vec3, Quat)> {
    // The area's StageList as `ReadAreaFields` keeps it: each entry's facing is its orientation's `GetYAxis` (0x00682A70).
    let entries: Vec<paragon_core::game_modes::staging::StageEntry> = area
        .map(|a| {
            a.stages
                .iter()
                .map(|s| paragon_core::game_modes::staging::StageEntry {
                    tag: &s.tag,
                    at: s.at.core(),
                    facing: paragon_core::math::Quat::from_xyzw(s.turn.x, s.turn.y, s.turn.z, s.turn.w).y_axis(),
                })
                .collect()
        })
        .unwrap_or_default();
    let stage = paragon_core::game_modes::staging::set_stage_by_tag(
        stage_res_ref,
        stage_name,
        at_speaker,
        &entries,
        hero.core(),
        speaker.map(|s| s.core()),
    );
    if stage.is_none() && !stage_res_ref.is_empty() && !stage_name.is_empty() && !at_speaker {
        warn!("line cut: no stage {stage_name} in the area");
    }
    stage.map(|(at, turn)| (at.glam(), Quat::from_xyzw(turn.x, turn.y, turn.z, turn.w)))
}

/// `CutscenePlayer::ApplyHenchmanActions` (0x007DF120, called from `BindObjectToActor` at 0x007E31CF when the henchman's actor is first
/// bound), whole, as core's [`paragon_core::conversation::cutscene::actor_list::apply_henchman_actions`]: the henchman actor's animation actions after the first removed, the
/// cut's own henchman list (CutsceneHenchmanActions, +0x230) added to it, and the head-tracking actions aimed at
/// [`paragon_core::conversation::cutscene::actor_list::HENCHMAN_TARGET`] (0x007DF2B1) removed from the henchman's list and aimed at its id (`Actor+0x1C`) on every other actor.
///
/// Core's rule reads and writes a head tracking's target as the exe holds it, a signed id (-1 for none): each action goes
/// to it beside that id ([`TrackedAction`]) and comes back with the target it was given.
pub(super) fn apply_henchman_actions(cut: &mut Cutscene, henchman: usize) {
    let id = i32::try_from(cut.actors[henchman].id).unwrap_or(-1);
    let mut lists: Vec<Vec<TrackedAction>> = cut
        .actors
        .iter_mut()
        .map(|a| {
            std::mem::take(&mut a.actions)
                .into_iter()
                .map(TrackedAction::of)
                .collect()
        })
        .collect();
    let template: Vec<TrackedAction> = cut.henchman_actions.iter().cloned().map(TrackedAction::of).collect();
    paragon_core::conversation::cutscene::actor_list::apply_henchman_actions(
        &mut lists,
        henchman,
        id,
        &template,
        |x| x.action.kind.number(),
        |x| &mut x.target,
    );
    for (actor, list) in cut.actors.iter_mut().zip(lists) {
        actor.actions = list.into_iter().map(TrackedAction::into_action).collect();
    }
}

/// An action with its head tracking's target (+0x28) as the exe holds it, a signed id, -1 for none (and for an action that
/// is no head tracking, whose target nothing reads).
#[derive(Clone)]
struct TrackedAction {
    action: Action,
    target: i32,
}

/// The id a head tracking's target of none is held as (+0x28): the -1 the exe compares against.
const NO_TARGET: i32 = -1;

impl TrackedAction {
    fn of(action: Action) -> Self {
        let target = match &action.kind {
            Kind::Headtracking(look) => look.target.map_or(NO_TARGET, u32::cast_signed),
            _ => NO_TARGET,
        };
        Self { action, target }
    }

    /// The action with the target it was given, a head tracking's put back as the file's id (none for -1).
    fn into_action(self) -> Action {
        let mut action = self.action;
        if let Kind::Headtracking(look) = &mut action.kind {
            look.target = (self.target != NO_TARGET).then_some(self.target.cast_unsigned());
        }
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversation::cutscene::tests_support::{
        action_of, blank_action, blank_actor, blank_cut, jump_to_place, look_at, snap_to_walkmesh,
    };
    use crate::conversation::cutscene::{ANIMATION, HEADTRACKING};
    use paragon_core::conversation::cutscene::actor_list::HENCHMAN_TARGET;
    use paragon_formats::cutscene::{Actor, Headtracking};
    use paragon_formats::stage::{Camera, Place};

    /// A head tracking's target as the exe holds it, a signed id (-1 for none); -1 for an action of another type.
    fn target_of(x: &Action) -> i32 {
        match &x.kind {
            Kind::Headtracking(look) => look.target.map_or(-1, u32::cast_signed),
            _ => -1,
        }
    }

    /// A stage camera jump to a tag with its two flags: the place's default camera (5570) and the henchman's (5571).
    fn camera_jump(tag: &str, place_default: bool, henchman: bool) -> JumpToCamera {
        JumpToCamera {
            tag: tag.into(),
            place_default,
            henchman,
        }
    }

    /// `CutscenePlayer::ApplyHenchmanActions` 0x007DF120 on a cut's actors: the henchman's later animations go (0x007DF193), the
    /// cut's own list is added (`Actor::AddAction`), and the head-tracking aimed at [`HENCHMAN_TARGET`] (0x007DF2B1) is dropped from
    /// the henchman's list and aimed at its id on the others (0x007DF2BB).
    #[test]
    fn apply_henchman_actions_changes_the_henchman_and_the_head_tracking() {
        /// Fixture: the henchman actor's id.
        const HENCHMAN_ID: u32 = 5;
        /// Fixture: another actor's id.
        const BYSTANDER_ID: u32 = 6;
        /// Fixture: a head-tracking target that is not the henchman target.
        const OTHER_TARGET: i32 = 9;
        /// Fixture: the start of the first animation.
        const FIRST: f32 = 1.0;
        /// Fixture: the start of the second animation.
        const SECOND: f32 = 2.0;
        /// Fixture: the start of the template's animation.
        const TEMPLATE: f32 = 3.0;
        // The exe's target is a signed id: the henchman target is a negative one, kept as its bits.
        let look = |target: i32| {
            blank_action(Kind::Headtracking(Headtracking {
                target: Some(target.cast_unsigned()),
                ..look_at(0)
            }))
        };
        let animation = |start: f32| Action {
            start,
            ..action_of(ANIMATION)
        };
        let actor = |id: u32, actions: Vec<Action>| Actor {
            id,
            actions,
            ..blank_actor()
        };
        let mut cut = Cutscene {
            actors: vec![
                actor(
                    HENCHMAN_ID,
                    vec![
                        animation(FIRST),
                        animation(SECOND),
                        look(HENCHMAN_TARGET),
                        look(OTHER_TARGET),
                    ],
                ),
                actor(BYSTANDER_ID, vec![look(HENCHMAN_TARGET), look(OTHER_TARGET)]),
            ],
            henchman_actions: vec![animation(TEMPLATE), look(HENCHMAN_TARGET)],
            ..blank_cut()
        };
        apply_henchman_actions(&mut cut, 0);
        let own = &cut.actors[0].actions;
        // The first animation stays, the second goes, the template's animation is added after them, and its head-tracking action aimed
        // at the henchman target is removed with the other (the walk follows the adding).
        assert_eq!(
            own.iter().map(|x| (x.kind.number(), x.start)).collect::<Vec<_>>(),
            [(ANIMATION, FIRST), (HEADTRACKING, 0.0), (ANIMATION, TEMPLATE)]
        );
        assert_eq!(target_of(&own[1]), OTHER_TARGET);
        assert_eq!(
            cut.actors[1].actions.iter().map(target_of).collect::<Vec<_>>(),
            [HENCHMAN_ID as i32, OTHER_TARGET]
        );
    }

    #[test]
    fn a_jump_to_camera_finds_its_camera_by_the_henchmans_place_then_a_place_then_its_tag() {
        let place = |tag: &str, camera: &str| Place {
            tag: tag.into(),
            position: [0.0; 3],
            orientation: [0.0, 0.0, 0.0, 1.0],
            default_camera: camera.into(),
        };
        let file = Stage {
            places: vec![place("node1", "cam2_1_2"), place("node2", "cam2_3_2")],
            cameras: vec![],
        };
        // The henchman's actor is sent to node2 first, then node1.
        let henchman = Actor {
            name: "OWNER".into(),
            actions: vec![
                blank_action(jump_to_place("node2")),
                blank_action(jump_to_place("node1")),
            ],
            ..blank_actor()
        };
        let cut = Cutscene {
            actors: vec![blank_actor(), henchman],
            ..blank_cut()
        };
        let camera = |default, henchman_flag, tag: &str| camera_jump(tag, default, henchman_flag);
        // alistair_main line 1351: the henchman flag, its tag an actor's.
        assert_eq!(
            camera_tag(&camera(false, true, "gen00fl_alistair"), &file, &cut, Some(1)),
            "cam2_3_2"
        );
        // The henchman flag wins over the default one; no henchman's actor, no camera.
        assert_eq!(
            camera_tag(&camera(true, true, "node1"), &file, &cut, Some(1)),
            "cam2_3_2"
        );
        assert_eq!(camera_tag(&camera(false, true, "node1"), &file, &cut, None), "");
        // An actor with no JumpToPlace leaves the action's own tag.
        assert_eq!(camera_tag(&camera(false, true, "cam9"), &file, &cut, Some(0)), "cam9");
        // The default flag: the tag is a place's.
        assert_eq!(camera_tag(&camera(true, false, "node1"), &file, &cut, None), "cam2_1_2");
        assert_eq!(camera_tag(&camera(true, false, "nowhere"), &file, &cut, None), "");
        // Neither: the tag is the camera's.
        assert_eq!(
            camera_tag(&camera(false, false, "cam1_2_1"), &file, &cut, None),
            "cam1_2_1"
        );
    }

    /// The default camera of the place a StageCameraDefault JumpToCamera's tag names, as
    /// `Stage::GetPlaceDefaultCamera` (0x007D1E10) gives it through `Stage::FindPlaceByTag` (0x007D19A0).
    fn place_default_camera(places: Vec<Place>, tag: &str) -> String {
        let file = Stage {
            places,
            cameras: vec![],
        };
        camera_tag(&camera_jump(tag, true, false), &file, &blank_cut(), None)
    }

    fn stage_place(tag: &str, camera: &str) -> Place {
        Place {
            tag: tag.into(),
            position: [0.0; 3],
            orientation: [0.0, 0.0, 0.0, 1.0],
            default_camera: camera.into(),
        }
    }

    #[test]
    fn get_place_default_camera_gives_the_matching_places_default_camera() {
        let places = vec![stage_place("a", "cam_a"), stage_place("b", "cam_b")];
        assert_eq!(place_default_camera(places.clone(), "b"), "cam_b");
        assert_eq!(place_default_camera(places, "a"), "cam_a");
    }

    #[test]
    fn get_place_default_camera_is_empty_where_no_place_has_the_tag() {
        assert_eq!(place_default_camera(vec![stage_place("a", "cam_a")], "c"), "");
        assert_eq!(place_default_camera(vec![], "a"), "");
    }

    #[test]
    fn get_place_default_camera_compares_tags_exactly_case_counting() {
        let places = vec![stage_place("Node", "cam_a")];
        assert_eq!(place_default_camera(places.clone(), "node"), "");
        assert_eq!(place_default_camera(places.clone(), "Nod"), "");
        assert_eq!(place_default_camera(places, "Node"), "cam_a");
    }

    #[test]
    fn get_place_default_camera_takes_the_first_place_with_the_tag() {
        let places = vec![stage_place("a", "first"), stage_place("a", "second")];
        assert_eq!(place_default_camera(places, "a"), "first");
    }

    #[test]
    fn get_place_default_camera_is_empty_for_a_place_without_one_and_stops_there() {
        // The first match ends the search even where its camera is empty: the later place's is not taken.
        let places = vec![stage_place("a", ""), stage_place("a", "second")];
        assert_eq!(place_default_camera(places, "a"), "");
    }

    /// `CutscenePlayer::SetStageByTag` (0x007D2AA0) answers false, and so binds no stage resource (0x007D2BBC), for an empty tag
    /// (0x007D2AED), a missing speaker with StageAtCurrentLocation (0x007D2B43) and an area with no entry of the name (0x007D2B90).
    #[test]
    fn set_stage_by_tag_fails_for_an_empty_tag_a_missing_speaker_and_an_unknown_stage() {
        assert!(set_stage_by_tag("st.stg", "", false, None, Vec3::ZERO, Some(Vec3::X)).is_none());
        assert!(
            set_stage_by_tag("", "st", true, None, Vec3::ZERO, Some(Vec3::X)).is_none(),
            "a cut naming no stage of its own (0x007D2ADF), even at a speaker who stands"
        );
        assert!(
            set_stage_by_tag("st.stg", "st", false, None, Vec3::ZERO, Some(Vec3::X)).is_none(),
            "no area"
        );
        assert!(set_stage_by_tag("st.stg", "st", true, None, Vec3::ZERO, None).is_none());
        let (at, _) = set_stage_by_tag("st.stg", "st", true, None, Vec3::new(0.0, 5.0, 0.0), Some(Vec3::X))
            .expect("the speaker's place");
        assert_eq!(at, Vec3::X);
    }

    /// `CutscenePlayer::SetStageSpeaker` (0x007CD040) keeps the speaker it is given as is (+0x120), and `SetStageByTag`
    /// reads it back (0x007D2B2F): a StageAtCurrentLocation stage stands at that speaker and faces from it to the hero.
    #[test]
    fn set_stage_speaker_places_the_stage_at_the_speaker_facing_the_hero() {
        let speaker = Vec3::new(1.0, 0.0, 0.0);
        let (at, turn) =
            set_stage_by_tag("st.stg", "st", true, None, Vec3::ZERO, Some(speaker)).expect("the speaker's stage");
        assert_eq!(at, speaker);
        // The stage's forward (+Y) points from the speaker to the hero, here along -X.
        let forward = turn * Vec3::Y;
        assert!((forward - Vec3::new(-1.0, 0.0, 0.0)).length() < 1e-5, "{forward:?}");
    }

    /// `CutscenePlayer::SetStageSpeaker` (0x007CD040) overwrites +0x120 on every call: the stage follows the last
    /// speaker set, and nothing of an earlier one is kept.
    #[test]
    fn set_stage_speaker_uses_the_last_speaker_set() {
        let hero = Vec3::new(0.0, 10.0, 0.0);
        let first = set_stage_by_tag("st.stg", "st", true, None, hero, Some(Vec3::new(3.0, 0.0, 0.0)))
            .expect("the first speaker");
        assert_eq!(first.0, Vec3::new(3.0, 0.0, 0.0));
        let (at, turn) =
            set_stage_by_tag("st.stg", "st", true, None, hero, Some(Vec3::ZERO)).expect("the second speaker");
        assert_eq!(at, Vec3::ZERO);
        // Facing straight from the second speaker to the hero (+Y): the identity, nothing of the first speaker's heading.
        // By component, not `angle_between`, whose arccosine near a dot of 1 is coarser than this bound.
        assert!(
            turn.abs_diff_eq(Quat::IDENTITY, 1e-5) || turn.abs_diff_eq(-Quat::IDENTITY, 1e-5),
            "{turn:?}"
        );
    }

    #[test]
    fn a_stage_camera_is_lifted_by_the_ground_under_its_looking_at_places_for_types_1_and_3_only() {
        let Some(ground) = crate::test_support::shared_ground("ost000a") else {
            return;
        };
        // Two places on Ostagar's ramp, at z 0 in a stage put at (648, 278): the ground isn't at 0.
        let place = |tag: &str, x: f32| Place {
            tag: tag.into(),
            position: [x, 0.0, 0.0],
            orientation: [0.0, 0.0, 0.0, 1.0],
            default_camera: String::new(),
        };
        let file = Stage {
            places: vec![place("actor1", 0.0), place("actor2", 4.0)],
            cameras: vec![],
        };
        let stage = (Vec3::new(648.0, 278.0, 0.0), Quat::IDENTITY);
        // Each actor jumped to the place of its name from the start.
        let actor = |name: &str| Actor {
            name: name.into(),
            actions: vec![Action {
                start: 0.0,
                stop: 1.0,
                ..blank_action(jump_to_place(name))
            }],
            ..blank_actor()
        };
        let cut = Cutscene {
            actors: vec![actor("actor1"), actor("actor2")],
            ..blank_cut()
        };
        let camera = |kind: u8, second: &str| Camera {
            tag: "cam".into(),
            position: [0.0; 3],
            orientation: [0.0, 0.0, 0.0, 1.0],
            fov: 35.0,
            looking_from: String::new(),
            looking_at_primary: "actor1".into(),
            looking_at_secondary: second.into(),
            looking_at_type: kind,
        };
        // SnapToWalkmesh's z (0x007DA4F0: TraceGroundHeight's highest accepted hit, 0x007D8EB0), 0 where it meets nothing: what
        // GetGroundDelta (0x007DC890) lifts by. The old oracle, GroundHeight (0x00685430), is another query.
        let under = |x: f32| {
            snap_to_walkmesh(Vec3::new(648.0 + x, 278.0, 0.0), |p, range| {
                ground.trace_ground_height(p, range)
            })
            .map_or(0.0, |s| s.z)
        };
        let view = StageView {
            stage,
            file: Some(&file),
            cut: &cut,
            order: &[0, 1],
            heights: &[],
            ground: Some(&ground),
        };
        let lift = |kind, second| {
            view.place_stage_camera(&camera(kind, second), 0.0, Vec3::ZERO, Quat::IDENTITY)
                .0
                .z
        };
        assert!(
            under(0.0).abs() > 0.1 && (under(4.0) - under(0.0)).abs() > 0.01,
            "uneven ground off the stage's z"
        );
        assert!((lift(3, "") - under(0.0)).abs() < 1e-4);
        // The secondaries are averaged with the primary; a tag no actor has is left out.
        let both = (under(0.0) + under(4.0)) / 2.0;
        assert!((lift(3, "actor2 nobody") - both).abs() < 1e-4);
        // Type 1 lifts as type 3 while every actor is the default 1.75 m.
        assert!((lift(1, "actor2") - both).abs() < 1e-4);
        assert_eq!(lift(0, "actor2"), 0.0);
        assert_eq!(lift(2, "actor2"), 0.0);
    }
}
