//! The camera rig's near fade: the list of the objects it has faded (`CameraRig`'s +0xA8, a map from object id to the
//! target its alpha moves toward) and the frame's pass over it (`CameraRig::FadeNearbyObjects` 0x006C4130). The host
//! gives the objects the camera's sphere meets and draws each alpha (the app's camera/near_fade.rs).

use crate::gui::GameMode;
use std::collections::HashMap;
use std::hash::Hash;

/// The radius of the sphere about the camera's place that `FadeNearbyObjects` asks the scene for (the float at
/// 0x00AFF3E8, loaded at 0x006C41AC), metres.
pub const NEAR_FADE_RADIUS: f32 = 0.25;
/// The groups the sphere is asked under (`PUSH 0x2` at 0x006C41B2): the .phy's Creatures flag, which a creature's body
/// shapes carry (DAOLib dev/COLLISION.md section 1).
pub const NEAR_FADE_MASK: u32 = 0x2;
/// `s_nearFadeTargetAlpha` (0x00C038E8, loaded at 0x006C41E5): the alpha an object touching the camera fades to.
pub const NEAR_FADE_ALPHA: f32 = 0.05;
/// `s_nearFadeRate` (0x00C038EC, loaded at 0x006C4216): how far an alpha moves toward its target in a second.
pub const NEAR_FADE_RATE: f32 = 5.0;

/// The objects the near fade holds, by the host's key for an object (the exe's object id): each one's alpha and target.
pub struct NearFade<K> {
    /// Each held object's (alpha, target). The exe's list holds the target alone and reads the alpha off the object
    /// (`CameraRig::GetObjectFade` 0x006C2550); here the alpha is beside it.
    pub alphas: HashMap<K, (f32, f32)>,
}

impl<K> Default for NearFade<K> {
    fn default() -> Self {
        Self { alphas: HashMap::new() }
    }
}

impl<K: Copy + Eq + Hash> NearFade<K> {
    /// `CameraRig::IsFadedObject` (0x006C37A0): whether the rig holds the object in its fade list (`this + 0xA8`, a map from
    /// object id; an entry leaves it when its alpha is back at 1, as [`Self::fade_nearby_objects`] removes it). The cursor's
    /// pick passes over such an object (`GameModeExplore::PickUnderCursor` 0x0070EAA0, the call at 0x0070EBF4).
    pub fn is_faded_object(&self, object: K) -> bool {
        self.alphas.contains_key(&object)
    }

    /// `CameraRig::SetNearFadeTarget` (0x006C3C80): the target the object's alpha moves toward, written in the rig's fade
    /// list (`this + 0xA8`, by 0x005007F0, which adds the object when the list has not got it). With no object (the exe's
    /// id of -1) every object the list holds is given the target, and none is added. An object added starts from the
    /// alpha it has, 1 (the exe keeps the alpha on the object, +0x194; here it is beside the target).
    pub fn set_near_fade_target(&mut self, target: f32, object: Option<K>) {
        match object {
            Some(object) => self.alphas.entry(object).or_insert((1.0, 1.0)).1 = target,
            None => {
                for held in self.alphas.values_mut() {
                    held.1 = target;
                }
            }
        }
    }

    /// `CameraRig::FadeNearbyObjects` (0x006C4130), the rig's pass over its fade list each update, with the rig's `dt`
    /// (`CameraRig::Update` 0x006C4C60 gives it).
    ///
    /// Every held object is first given a target of 1 (`SetNearFadeTarget(1, -1)`, 0x006C416A). Then, unless the game
    /// mode (`CClientExoApp::GetGameMode` 0x005D5E70) is the fly camera, a conversation or a cutscene (6, 4, 5:
    /// 0x006C417A-0x006C418F), the scene is asked for what a sphere of [`NEAR_FADE_RADIUS`] about the camera's place
    /// (the rig's +0x70) meets under [`NEAR_FADE_MASK`] (`World::OverlapSphere` 0x00648C00, into a list built empty at
    /// 0x006C41A7), and the object of each hit (the hit's +0x28) is given a target of [`NEAR_FADE_ALPHA`]
    /// (0x006C41D0-0x006C4203), which adds it when the list has not got it. `overlap_sphere` is that query: the hits'
    /// list, the radius and the mask; the centre is the host's.
    ///
    /// Then each held object's alpha moves toward its target by [`NEAR_FADE_RATE`] x `dt` (0x006C4216-0x006C4231) and
    /// stops on it: an alpha at or under its target goes up and is the target once it is not below it, one over its
    /// target goes down and is the target once it is not above it (0x006C42DC-0x006C4311). The alpha is handed to the
    /// object (`CameraRig::SetObjectFade` 0x006C2520, the call at 0x006C4320, made for every held object on every
    /// pass): `set_object_fade` takes the object, the alpha it had and the one it now has. An object whose alpha is
    /// then exactly 1 leaves the list (0x006C4354-0x006C43E5).
    ///
    /// Left:
    /// - The alpha is the list's, not the object's applied fade (+0x194, which `GetObjectFade` 0x006C2550 reads at
    ///   0x006C4299 and the corpse's decay and the visibility fade also write through `SetFade` 0x00695060): Paragon
    ///   keeps each fade's alpha apart (`party::scene_alpha`'s doc). An id with no object reads 1 there (0x006C2555)
    ///   and so leaves the list on its next pass; the host lets go of an object that is gone before the pass.
    /// - The list is walked in key order (`std::map`, from its leftmost node, 0x006C423F-0x006C4246); each object's step
    ///   reads and writes its own entry and object alone, so the order changes nothing.
    /// - The `_invalid_parameter_noinfo` calls (0x006C4273, 0x006C427D, 0x006C42B0, 0x006C42C2, 0x006C4344, 0x006C43BC)
    ///   are the checked iterator's, taken only for an iterator of no container or at the end: the loop sets the
    ///   container at 0x006C4248 and leaves at the end (0x006C4349-0x006C434F) before any read. The reads of +0xB4 and
    ///   +0xB8 (0x006C4287, 0x006C42D0) are for the iterator's flag being clear at the loop's head, which the loop's
    ///   test (0x006C43EA) rules out.
    /// - The bound walks and the range erase (0x006C4365-0x006C43E5, 0x0050B9A0) are `std::map`'s erase by key: the key
    ///   is unique, so the one entry goes.
    /// - ECX at the call of `World::OverlapSphere` (the app's +0x10C, 0x006C4195-0x006C41C1) is a leftover: the callee
    ///   loads its own (`CALL 0x00648B30` first) and takes four stack arguments.
    pub fn fade_nearby_objects(
        &mut self,
        dt: f32,
        mode: GameMode,
        overlap_sphere: impl FnOnce(&mut Vec<K>, f32, u32),
        mut set_object_fade: impl FnMut(K, f32, f32),
    ) {
        self.set_near_fade_target(1.0, None);
        if !matches!(mode, GameMode::FlyCam | GameMode::Dialog | GameMode::Cutscene) {
            let mut hits = Vec::new();
            overlap_sphere(&mut hits, NEAR_FADE_RADIUS, NEAR_FADE_MASK);
            for object in hits {
                self.set_near_fade_target(NEAR_FADE_ALPHA, Some(object));
            }
        }
        let step = NEAR_FADE_RATE * dt;
        self.alphas.retain(|&object, (alpha, target)| {
            let was = *alpha;
            *alpha = if was > *target {
                let down = was - step;
                if down > *target { down } else { *target }
            } else {
                let up = was + step;
                if up < *target { up } else { *target }
            };
            set_object_fade(object, was, *alpha);
            *alpha != 1.0
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A list holding the objects given, each with its (alpha, target).
    fn holding(held: &[(u32, (f32, f32))]) -> NearFade<u32> {
        let mut near = NearFade::default();
        near.alphas.extend(held.iter().copied());
        near
    }

    /// One pass in a mode with the sphere meeting `met`: every (object, alpha before, alpha after) handed to the
    /// objects, in object order.
    fn pass(near: &mut NearFade<u32>, dt: f32, mode: GameMode, met: &[u32]) -> Vec<(u32, f32, f32)> {
        let mut written = Vec::new();
        near.fade_nearby_objects(
            dt,
            mode,
            |hits, _, _| hits.extend_from_slice(met),
            |object, was, now| written.push((object, was, now)),
        );
        written.sort_by_key(|w| w.0);
        written
    }

    /// The modes whose sphere is not asked (0x006C417A-0x006C418F: 6, 4, 5).
    const SCENE_MODES: [GameMode; 3] = [GameMode::FlyCam, GameMode::Dialog, GameMode::Cutscene];

    /// `SetNearFadeTarget(1, -1)` at 0x006C416A: every held object's target is 1 before anything else, and none is added.
    #[test]
    fn every_held_object_is_first_given_a_target_of_one() {
        let mut near = holding(&[(3, (0.5, NEAR_FADE_ALPHA)), (4, (NEAR_FADE_ALPHA, NEAR_FADE_ALPHA))]);
        pass(&mut near, 0.0, GameMode::Explore, &[]);
        assert_eq!(near.alphas.len(), 2);
        assert_eq!(near.alphas[&3], (0.5, 1.0));
        assert_eq!(near.alphas[&4], (NEAR_FADE_ALPHA, 1.0));
    }

    /// 0x006C417A-0x006C41C7: in any mode but 4, 5 and 6 the scene is asked once, for 0.25 m (0x00AFF3E8) under mask 2
    /// (0x006C41B2), into a list built empty (0x006C41A7).
    #[test]
    fn outside_the_scene_modes_the_sphere_is_asked_once_for_a_quarter_metre_under_mask_two() {
        assert_eq!((NEAR_FADE_RADIUS, NEAR_FADE_MASK), (0.25, 2));
        for mode in [
            GameMode::Invalid,
            GameMode::Explore,
            GameMode::Combat,
            GameMode::Dead,
            GameMode::Gui,
            GameMode::Fixed,
            GameMode::Pregame,
            GameMode::Loading,
            GameMode::Movie,
            GameMode::CharGen,
            GameMode::PartyPicker,
        ] {
            let mut near = holding(&[(3, (0.5, 1.0))]);
            let mut asked = Vec::new();
            near.fade_nearby_objects(
                0.0,
                mode,
                |hits, radius, mask| asked.push((hits.is_empty(), radius, mask)),
                |_, _, _| {},
            );
            assert_eq!(asked, [(true, 0.25, 2)], "{mode:?}");
        }
    }

    /// The jumps to 0x006C4216 for a game mode of 6, 4 or 5: the sphere is not asked, nothing is given the near target,
    /// and what is held still steps back toward 1.
    #[test]
    fn in_a_conversation_a_cutscene_or_the_fly_camera_the_sphere_is_not_asked() {
        for mode in SCENE_MODES {
            let mut near = holding(&[(3, (0.5, NEAR_FADE_ALPHA))]);
            let mut asked = false;
            let dt = 0.05;
            near.fade_nearby_objects(
                dt,
                mode,
                |hits, _, _| {
                    asked = true;
                    hits.push(9);
                },
                |_, _, _| {},
            );
            assert!(!asked, "{mode:?}");
            assert!(!near.is_faded_object(9), "{mode:?}");
            assert_eq!(near.alphas[&3], (0.5 + NEAR_FADE_RATE * dt, 1.0), "{mode:?}");
        }
    }

    /// 0x006C41D0-0x006C4203: each hit's object is given 0.05 (0x00C038E8); one the list has not got is added, one named
    /// by several hits is held once, and a held one not met keeps the 1 of the reset.
    #[test]
    fn each_hits_object_is_given_the_near_target_and_added_once() {
        assert_eq!(NEAR_FADE_ALPHA, 0.05);
        let mut near = holding(&[(3, (0.5, 1.0)), (4, (0.5, 1.0))]);
        let dt = 0.05;
        let step = NEAR_FADE_RATE * dt;
        let written = pass(&mut near, dt, GameMode::Explore, &[4, 5, 5, 4]);
        assert_eq!(
            written,
            [(3, 0.5, 0.5 + step), (4, 0.5, 0.5 - step), (5, 1.0, 1.0 - step)]
        );
        assert_eq!(near.alphas.len(), 3);
        assert_eq!(near.alphas[&3].1, 1.0);
        assert_eq!(near.alphas[&4].1, NEAR_FADE_ALPHA);
        assert_eq!(near.alphas[&5], (1.0 - step, NEAR_FADE_ALPHA));
    }

    /// 0x006C4216-0x006C4231 and the compare at 0x006C42E4: the step is 5 a second (0x00C038EC) times dt; an alpha over
    /// its target comes down by it, one under it goes up by it.
    #[test]
    fn an_alpha_moves_toward_its_target_by_five_a_second() {
        assert_eq!(NEAR_FADE_RATE, 5.0);
        let dt = 0.05;
        let step = NEAR_FADE_RATE * dt;
        let mut near = holding(&[(3, (0.5, NEAR_FADE_ALPHA)), (4, (0.75, 1.0))]);
        pass(&mut near, dt, GameMode::Combat, &[4]);
        assert_eq!(near.alphas[&3], (0.5 + step, 1.0), "not met: up toward 1");
        assert_eq!(near.alphas[&4], (0.75 - step, NEAR_FADE_ALPHA), "met: down toward 0.05");
        // A frame twice as long moves twice as far.
        let mut near = holding(&[(4, (0.75, 1.0))]);
        pass(&mut near, 2.0 * dt, GameMode::Combat, &[4]);
        assert_eq!(near.alphas[&4].0, 0.75 - 2.0 * step);
    }

    /// 0x006C42ED-0x006C4309: the alpha stops on its target, from above and from below, and one already there stays.
    #[test]
    fn an_alpha_stops_on_its_target_and_does_not_pass_it() {
        let mut near = holding(&[(3, (0.5, 1.0)), (4, (0.75, 1.0)), (5, (NEAR_FADE_ALPHA, 1.0))]);
        let written = pass(&mut near, 1.0, GameMode::Explore, &[4, 5]);
        assert_eq!(
            written,
            [
                (3, 0.5, 1.0),
                (4, 0.75, NEAR_FADE_ALPHA),
                (5, NEAR_FADE_ALPHA, NEAR_FADE_ALPHA)
            ]
        );
    }

    /// The call of `SetObjectFade` at 0x006C4320 is made for every held object on every pass, moved or not, with the
    /// alpha it now has.
    #[test]
    fn every_held_object_is_handed_its_alpha_on_every_pass() {
        let dt = 0.05;
        let step = NEAR_FADE_RATE * dt;
        let mut near = holding(&[(3, (0.5, 1.0)), (4, (NEAR_FADE_ALPHA, NEAR_FADE_ALPHA))]);
        let written = pass(&mut near, dt, GameMode::Explore, &[4, 6]);
        assert_eq!(
            written,
            [
                (3, 0.5, 0.5 + step),
                (4, NEAR_FADE_ALPHA, NEAR_FADE_ALPHA),
                (6, 1.0, 1.0 - step)
            ]
        );
        let again = pass(&mut near, 0.0, GameMode::Explore, &[4, 6]);
        assert_eq!(
            again,
            [
                (3, 0.5 + step, 0.5 + step),
                (4, NEAR_FADE_ALPHA, NEAR_FADE_ALPHA),
                (6, 1.0 - step, 1.0 - step)
            ]
        );
    }

    /// 0x006C4354-0x006C43E5: an object whose alpha after the step is exactly 1 leaves the list, having been handed that
    /// 1; any other stays, one at 0.05 for as long as the sphere meets it.
    #[test]
    fn an_object_back_at_one_leaves_the_list_and_any_other_stays() {
        let mut near = holding(&[(3, (0.5, 1.0)), (4, (NEAR_FADE_ALPHA, 1.0)), (5, (0.125, 1.0))]);
        let written = pass(&mut near, 0.125, GameMode::Explore, &[4]);
        assert!(written.contains(&(3, 0.5, 1.0)));
        assert!(!near.is_faded_object(3));
        assert!(near.is_faded_object(4) && near.is_faded_object(5));
        for _ in 0..3 {
            pass(&mut near, 1.0, GameMode::Explore, &[4]);
            assert!(near.is_faded_object(4));
        }
        assert!(!near.is_faded_object(5));
        // No longer met: back up to 1 and gone.
        pass(&mut near, 1.0, GameMode::Explore, &[]);
        assert!(near.alphas.is_empty());
    }

    /// The JZ at 0x006C4239: with nothing held and nothing met no object is written and the list stays empty.
    #[test]
    fn an_empty_list_with_nothing_met_does_nothing() {
        for mode in [GameMode::Explore, GameMode::Dialog] {
            let mut near = NearFade::<u32>::default();
            assert!(pass(&mut near, 0.05, mode, &[]).is_empty());
            assert!(near.alphas.is_empty());
        }
    }

    /// An object met in the frame before a scene mode: with the sphere unasked (0x006C417D) it gets only the reset's 1,
    /// so what touched the camera as a cutscene began fades back in during it.
    #[test]
    fn an_object_held_at_the_near_alpha_fades_back_in_through_a_cutscene() {
        let mut near = NearFade::<u32>::default();
        pass(&mut near, 1.0, GameMode::Explore, &[7]);
        assert_eq!(near.alphas[&7], (NEAR_FADE_ALPHA, NEAR_FADE_ALPHA));
        let written = pass(&mut near, 1.0, GameMode::Cutscene, &[7]);
        assert_eq!(written, [(7, NEAR_FADE_ALPHA, 1.0)]);
        assert!(!near.is_faded_object(7));
    }
}
