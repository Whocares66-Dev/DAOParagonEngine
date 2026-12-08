//! The camera rig's near fade: the list of the objects it has faded (`CameraRig`'s +0xA8, a map from object id to the
//! target its alpha moves toward) and the frame's pass over it (`CameraRig::FadeNearbyObjects` 0x006C4130). The alpha
//! moved is the object's own fade ([`get_object_fade`], [`set_object_fade`]), the one a hide's and a show's fade move
//! too. The host gives the objects the camera's sphere meets (the app's camera/near_fade.rs).

use crate::gui::GameMode;
use crate::world::World;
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

/// `CameraRig::GetObjectFade` (0x006C2550): the fade the object's model was last given (`CCObject::GetAppliedFade`
/// 0x00695140, [`crate::world::objects::scene::scene_alpha`]), 1 for an id `CClientExoApp::GetObjectById` (0x005D5BE0)
/// finds no object for (the `FLD1` at 0x006C2555).
pub fn get_object_fade(world: &World, object: u32) -> f32 {
    if world.object(object).is_some() {
        crate::world::objects::scene::scene_alpha(world, object)
    } else {
        1.0
    }
}

/// `CameraRig::SetObjectFade` (0x006C2520): the alpha stored as the object's fade (`CCObject::SetFade` 0x00695060,
/// [`crate::world::objects::scene::set_fade`]), nothing for an id `GetObjectById` finds no object for. The flag it
/// passes, false (+0x1A4), is not modelled.
///
/// Left: an object out of the scene (hidden, its fade ended at nothing: [`crate::world::objects::scene::in_scene`]) is
/// not written. The exe's write there moves a number no model draws, the hide having taken the model out of the scene
/// (`CCObject::SetVisible` 0x0069A950, 0x0069AA2D-0x0069AA58; `UpdateFade` 0x00695A90's end, slot 67); here an alpha
/// above 0 is what keeps a model in the scene, so the write would bring a hidden object back into the picture.
pub fn set_object_fade(world: &mut World, object: u32, alpha: f32) {
    if world.object(object).is_some() && crate::world::objects::scene::in_scene(world, object) {
        crate::world::objects::scene::set_fade(world, object, alpha);
    }
}

/// The objects the near fade holds, by the host's key for an object (the exe's object id): each one's target.
pub struct NearFade<K> {
    /// Each held object's target (the map's value at the rig's +0xA8). The alpha is not here: each pass reads it off
    /// the object and writes it back (`CameraRig::GetObjectFade` 0x006C2550, `SetObjectFade` 0x006C2520).
    pub targets: HashMap<K, f32>,
}

impl<K> Default for NearFade<K> {
    fn default() -> Self {
        Self {
            targets: HashMap::new(),
        }
    }
}

impl<K: Copy + Eq + Hash> NearFade<K> {
    /// `CameraRig::IsFadedObject` (0x006C37A0): whether the rig holds the object in its fade list (`this + 0xA8`, a map
    /// from object id; an entry leaves it when its alpha is back at 1, as [`Self::fade_nearby_objects`] removes it).
    /// The cursor's pick passes over such an object (`GameModeExplore::PickUnderCursor` 0x0070EAA0, the call at
    /// 0x0070EBF4).
    pub fn is_faded_object(&self, object: K) -> bool {
        self.targets.contains_key(&object)
    }

    /// `CameraRig::SetNearFadeTarget` (0x006C3C80): the target the object's alpha moves toward, written in the rig's
    /// fade list (`this + 0xA8`, by 0x005007F0, which adds the object when the list has not got it). With no object
    /// (the exe's id of -1) every object the list holds is given the target, and none is added.
    pub fn set_near_fade_target(&mut self, target: f32, object: Option<K>) {
        match object {
            Some(object) => _ = self.targets.insert(object, target),
            None => {
                for held in self.targets.values_mut() {
                    *held = target;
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
    /// Then each held object's alpha, read off the object (`CameraRig::GetObjectFade` 0x006C2550, the call at
    /// 0x006C4299: `get_object_fade`, [`get_object_fade`] for the host's key), moves toward its target by
    /// [`NEAR_FADE_RATE`] x `dt` (0x006C4216-0x006C4231) and stops on it: an alpha at or under its target goes up and
    /// is the target once it is not below it, one over its target goes down and is the target once it is not above it
    /// (0x006C42DC-0x006C4311). The alpha is handed back to the object (`CameraRig::SetObjectFade` 0x006C2520, the
    /// call at 0x006C4320, made for every held object on every pass: `set_object_fade`, [`set_object_fade`]). An
    /// object whose alpha is then exactly 1 leaves the list (0x006C4354-0x006C43E5). So the near fade starts from
    /// whatever a hide or a show last left on the object and they go on from what it leaves, and an id with no object,
    /// reading 1 (0x006C2555), leaves the list on its next pass with a target of 1.
    ///
    /// Left:
    /// - The corpse's decay writes the same stored fade in the exe (`UpdateCorpseDecay` 0x006BC670 through `SetFade`
    ///   0x00695060); here it is kept apart (`CorpseDecay::fade`, `party::scene_alpha`'s doc), so a corpse's fade and
    ///   the near fade do not meet.
    /// - The list is walked in key order (`std::map`, from its leftmost node, 0x006C423F-0x006C4246); each object's
    ///   step reads and writes its own entry and object alone, so the order changes nothing.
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
        mut get_object_fade: impl FnMut(K) -> f32,
        mut set_object_fade: impl FnMut(K, f32),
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
        self.targets.retain(|&object, target| {
            let was = get_object_fade(object);
            let alpha = if was > *target {
                let down = was - step;
                if down > *target { down } else { *target }
            } else {
                let up = was + step;
                if up < *target { up } else { *target }
            };
            set_object_fade(object, alpha);
            alpha != 1.0
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rig's list and the objects it fades: each object's own fade, which `GetObjectFade` (0x006C2550) reads and
    /// `SetObjectFade` (0x006C2520) writes; an object not here reads 1.
    #[derive(Default)]
    struct Bench {
        list: NearFade<u32>,
        fades: HashMap<u32, f32>,
    }

    impl Bench {
        /// A held object's (alpha, target): the alpha the object's, the target the list's.
        fn held(&self, object: u32) -> (f32, f32) {
            (
                self.fades.get(&object).copied().unwrap_or(1.0),
                self.list.targets[&object],
            )
        }

        /// One pass with the sphere's query given: every (object, alpha before, alpha after) written to the objects,
        /// in object order.
        fn pass_asking(
            &mut self,
            dt: f32,
            mode: GameMode,
            overlap_sphere: impl FnOnce(&mut Vec<u32>, f32, u32),
        ) -> Vec<(u32, f32, f32)> {
            let mut written = Vec::new();
            let fades = std::cell::RefCell::new(&mut self.fades);
            self.list.fade_nearby_objects(
                dt,
                mode,
                overlap_sphere,
                |object| fades.borrow().get(&object).copied().unwrap_or(1.0),
                |object, now| {
                    let was = fades.borrow_mut().insert(object, now).unwrap_or(1.0);
                    written.push((object, was, now));
                },
            );
            written.sort_by_key(|w| w.0);
            written
        }
    }

    /// A list holding the objects given, each with its (alpha, target): the alpha is put on the object.
    fn holding(held: &[(u32, (f32, f32))]) -> Bench {
        let mut bench = Bench::default();
        for &(object, (alpha, target)) in held {
            bench.fades.insert(object, alpha);
            bench.list.targets.insert(object, target);
        }
        bench
    }

    /// One pass in a mode with the sphere meeting `met`: every (object, alpha before, alpha after) written to the
    /// objects, in object order.
    fn pass(near: &mut Bench, dt: f32, mode: GameMode, met: &[u32]) -> Vec<(u32, f32, f32)> {
        near.pass_asking(dt, mode, |hits, _, _| hits.extend_from_slice(met))
    }

    /// A world in explore (where a hide fades, `SetVisible` 0x0069A950) with one placeable shown and whole.
    fn fading_world() -> (World, u32) {
        let mut w = World::default();
        w.game_mode_controller_mut().set_mode_for_test(GameMode::Explore);
        let here = w.place(w.hero()).unwrap().area;
        let p = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "p",
            "",
            here,
            crate::math::Vec3::ZERO,
        );
        (w, p)
    }

    /// One pass over the world's objects in explore, the sphere meeting `met`.
    fn pass_world(near: &mut NearFade<u32>, w: &mut World, dt: f32, met: &[u32]) {
        let w = std::cell::RefCell::new(w);
        near.fade_nearby_objects(
            dt,
            GameMode::Explore,
            |hits, _, _| hits.extend_from_slice(met),
            |object| get_object_fade(&w.borrow(), object),
            |object, alpha| set_object_fade(&mut w.borrow_mut(), object, alpha),
        );
    }

    /// The near fade moves the object's one fade (`GetObjectFade` 0x006C2550 reads `CCObject::GetAppliedFade`
    /// 0x00695140, `SetObjectFade` 0x006C2520 writes `CCObject::SetFade` 0x00695060), the one a hide's fade moves
    /// (`CCObject::UpdateFade` 0x00695A90, which steps from `GetAppliedFade` too): an object the camera touches as it
    /// is hidden fades out from where the near fade had brought it, and the near fade goes on from where the hide's
    /// step left it; neither starts again from 1.
    #[test]
    fn fade_nearby_objects_0x006c4130_moves_the_objects_one_fade_which_a_hide_goes_on_from() {
        use crate::world::objects::scene::scene_alpha;
        use crate::world::objects::scene::set_visible;
        use crate::world::objects::scene::tick_scene;
        let (mut w, p) = fading_world();
        let mut near = NearFade::<u32>::default();
        pass_world(&mut near, &mut w, 0.1, &[p]);
        assert_eq!(scene_alpha(&w, p), 1.0 - NEAR_FADE_RATE * 0.1);
        // The hide's step takes its 100 ms over 500 off the near fade's 0.5.
        set_visible(
            &mut crate::scripting::delivery::functions(&mut w).game,
            p,
            false,
            0.0,
            0.0,
        );
        tick_scene(&mut w, 0.1, 0.1);
        let hidden = scene_alpha(&w, p);
        assert!((hidden - 0.3).abs() < 1e-6, "{hidden}");
        // The near fade's next step is from there.
        pass_world(&mut near, &mut w, 0.02, &[p]);
        let near_again = scene_alpha(&w, p);
        assert!(
            (near_again - (hidden - NEAR_FADE_RATE * 0.02)).abs() < 1e-6,
            "{near_again}"
        );
    }

    /// `GetObjectFade` (0x006C2550) reads the object's fade as another writer left it: a held object that leaves the
    /// camera's sphere goes back up from that alpha at the near fade's rate, and leaves the list at 1.
    #[test]
    fn fade_nearby_objects_0x006c4130_takes_a_held_object_back_up_from_the_fade_it_has() {
        use crate::world::objects::scene::scene_alpha;
        use crate::world::objects::scene::set_fade;
        let (mut w, p) = fading_world();
        let mut near = NearFade::<u32>::default();
        pass_world(&mut near, &mut w, 0.1, &[p]);
        assert!(near.is_faded_object(p));
        set_fade(&mut w, p, 0.25);
        pass_world(&mut near, &mut w, 0.1, &[]);
        assert_eq!(scene_alpha(&w, p), 0.25 + NEAR_FADE_RATE * 0.1);
        pass_world(&mut near, &mut w, 1.0, &[]);
        assert_eq!(scene_alpha(&w, p), 1.0);
        assert!(!near.is_faded_object(p));
    }

    /// A hidden object whose fade has ended is out of the scene (`CCObject::SetVisible` 0x0069A950 and `UpdateFade`
    /// 0x00695A90's end take its model out): the near fade's step back toward 1 for an object it still holds does not
    /// put it back in the picture.
    #[test]
    fn set_object_fade_0x006c2520_does_not_bring_a_hidden_object_back_into_the_scene() {
        use crate::world::objects::scene::in_scene;
        use crate::world::objects::scene::scene_alpha;
        use crate::world::objects::scene::set_visible;
        use crate::world::objects::scene::tick_scene;
        let (mut w, p) = fading_world();
        let mut near = NearFade::<u32>::default();
        near.set_near_fade_target(NEAR_FADE_ALPHA, Some(p));
        set_visible(
            &mut crate::scripting::delivery::functions(&mut w).game,
            p,
            false,
            0.0,
            0.0,
        );
        tick_scene(&mut w, 1.0, 1.0);
        assert!(!in_scene(&w, p));
        pass_world(&mut near, &mut w, 0.1, &[]);
        assert_eq!(scene_alpha(&w, p), 0.0);
        assert!(!in_scene(&w, p));
    }

    /// `GetObjectFade` (0x006C2550, the `FLD1` at 0x006C2555) and `SetObjectFade` (0x006C2520): an id with no object
    /// reads 1 and is written nowhere, so a held object that is gone leaves the list on the next pass that does not
    /// meet it.
    #[test]
    fn get_object_fade_0x006c2550_an_id_with_no_object_reads_one_and_leaves_the_list() {
        let (mut w, p) = fading_world();
        let gone = p + 1000;
        assert!(w.object(gone).is_none());
        assert_eq!(get_object_fade(&w, gone), 1.0);
        set_object_fade(&mut w, gone, 0.5);
        assert_eq!(get_object_fade(&w, gone), 1.0);
        let mut near = NearFade::<u32>::default();
        near.set_near_fade_target(NEAR_FADE_ALPHA, Some(gone));
        pass_world(&mut near, &mut w, 0.1, &[]);
        assert!(!near.is_faded_object(gone));
    }

    /// The modes whose sphere is not asked (0x006C417A-0x006C418F: 6, 4, 5).
    const SCENE_MODES: [GameMode; 3] = [GameMode::FlyCam, GameMode::Dialog, GameMode::Cutscene];

    /// `SetNearFadeTarget(1, -1)` at 0x006C416A: every held object's target is 1 before anything else, and none is
    /// added.
    #[test]
    fn every_held_object_is_first_given_a_target_of_one() {
        let mut near = holding(&[(3, (0.5, NEAR_FADE_ALPHA)), (4, (NEAR_FADE_ALPHA, NEAR_FADE_ALPHA))]);
        pass(&mut near, 0.0, GameMode::Explore, &[]);
        assert_eq!(near.list.targets.len(), 2);
        assert_eq!(near.held(3), (0.5, 1.0));
        assert_eq!(near.held(4), (NEAR_FADE_ALPHA, 1.0));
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
            near.pass_asking(0.0, mode, |hits, radius, mask| {
                asked.push((hits.is_empty(), radius, mask));
            });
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
            near.pass_asking(dt, mode, |hits, _, _| {
                asked = true;
                hits.push(9);
            });
            assert!(!asked, "{mode:?}");
            assert!(!near.list.is_faded_object(9), "{mode:?}");
            assert_eq!(near.held(3), (0.5 + NEAR_FADE_RATE * dt, 1.0), "{mode:?}");
        }
    }

    /// 0x006C41D0-0x006C4203: each hit's object is given 0.05 (0x00C038E8); one the list has not got is added, one
    /// named by several hits is held once, and a held one not met keeps the 1 of the reset.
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
        assert_eq!(near.list.targets.len(), 3);
        assert_eq!(near.held(3).1, 1.0);
        assert_eq!(near.held(4).1, NEAR_FADE_ALPHA);
        assert_eq!(near.held(5), (1.0 - step, NEAR_FADE_ALPHA));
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
        assert_eq!(near.held(3), (0.5 + step, 1.0), "not met: up toward 1");
        assert_eq!(near.held(4), (0.75 - step, NEAR_FADE_ALPHA), "met: down toward 0.05");
        // A frame twice as long moves twice as far.
        let mut near = holding(&[(4, (0.75, 1.0))]);
        pass(&mut near, 2.0 * dt, GameMode::Combat, &[4]);
        assert_eq!(near.held(4).0, 0.75 - 2.0 * step);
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

    /// 0x006C4354-0x006C43E5: an object whose alpha after the step is exactly 1 leaves the list, having been handed
    /// that 1; any other stays, one at 0.05 for as long as the sphere meets it.
    #[test]
    fn an_object_back_at_one_leaves_the_list_and_any_other_stays() {
        let mut near = holding(&[(3, (0.5, 1.0)), (4, (NEAR_FADE_ALPHA, 1.0)), (5, (0.125, 1.0))]);
        let written = pass(&mut near, 0.125, GameMode::Explore, &[4]);
        assert!(written.contains(&(3, 0.5, 1.0)));
        assert!(!near.list.is_faded_object(3));
        assert!(near.list.is_faded_object(4) && near.list.is_faded_object(5));
        for _ in 0..3 {
            pass(&mut near, 1.0, GameMode::Explore, &[4]);
            assert!(near.list.is_faded_object(4));
        }
        assert!(!near.list.is_faded_object(5));
        // No longer met: back up to 1 and gone.
        pass(&mut near, 1.0, GameMode::Explore, &[]);
        assert!(near.list.targets.is_empty());
    }

    /// The JZ at 0x006C4239: with nothing held and nothing met no object is written and the list stays empty.
    #[test]
    fn an_empty_list_with_nothing_met_does_nothing() {
        for mode in [GameMode::Explore, GameMode::Dialog] {
            let mut near = Bench::default();
            assert!(pass(&mut near, 0.05, mode, &[]).is_empty());
            assert!(near.list.targets.is_empty());
        }
    }

    /// An object met in the frame before a scene mode: with the sphere unasked (0x006C417D) it gets only the reset's 1,
    /// so what touched the camera as a cutscene began fades back in during it.
    #[test]
    fn an_object_held_at_the_near_alpha_fades_back_in_through_a_cutscene() {
        let mut near = Bench::default();
        pass(&mut near, 1.0, GameMode::Explore, &[7]);
        assert_eq!(near.held(7), (NEAR_FADE_ALPHA, NEAR_FADE_ALPHA));
        let written = pass(&mut near, 1.0, GameMode::Cutscene, &[7]);
        assert_eq!(written, [(7, NEAR_FADE_ALPHA, 1.0)]);
        assert!(!near.list.is_faded_object(7));
    }

    /// The contract's property 8, the near fade (`FadeNearbyObjects` 0x006C4130, `IsFadedObject` 0x006C37A0). Exact:
    /// which objects the rig holds, and the modes it asks the scene in. To a tolerance: the alpha's rate.
    #[test]
    fn a_body_at_the_lens_fades_to_a_twentieth_at_five_a_second_and_back_0x006c4130() {
        const BODY: u32 = 7;
        let near = |hits: &mut Vec<u32>, radius: f32, mask: u32| {
            assert_eq!((radius, mask), (0.25, 2));
            hits.push(BODY);
        };
        let mut bench = Bench::default();
        // Within 0.25 m of the camera: toward 0.05 at 5 a second, and held, so the cursor does not pick it.
        bench.pass_asking(0.1, GameMode::Explore, near);
        assert!((bench.fades[&BODY] - 0.5).abs() < 1e-6);
        assert!(bench.list.is_faded_object(BODY));
        bench.pass_asking(0.1, GameMode::Explore, near);
        assert_eq!(bench.fades[&BODY], 0.05);
        // Gone from the lens: back toward 1 at the same rate, and let go on arriving.
        bench.pass_asking(0.1, GameMode::Explore, |_, _, _| ());
        assert!((bench.fades[&BODY] - 0.55).abs() < 1e-6);
        assert!(bench.list.is_faded_object(BODY));
        bench.pass_asking(0.1, GameMode::Explore, |_, _, _| ());
        assert_eq!(bench.fades[&BODY], 1.0);
        assert!(!bench.list.is_faded_object(BODY));
        // A conversation, a cutscene and the fly camera ask the scene nothing.
        for mode in [GameMode::Dialog, GameMode::Cutscene, GameMode::FlyCam] {
            bench.pass_asking(0.1, mode, |_, _, _| panic!("the scene was asked in {mode:?}"));
            assert!(!bench.list.is_faded_object(BODY));
        }
    }
}
