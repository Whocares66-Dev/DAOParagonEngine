use crate::gui::ConversationRequest;
use crate::gui::script_commands::GUIS;
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::{OBJECT_INVALID, Value};

impl Functions<'_> {
    pub(crate) fn load_cutscene(&mut self, m: &mut Machine) -> Result<(), String> {
        // LoadCutscene(rCutscene, oPlayer, bPlayImmediately, aTags, aReplacements,
        // bActorsHaveWeapons): the cutscene is loaded and plays at once, in GM_CUTSCENE (5),
        // PlayCutscene doing nothing after (DAOLib dev/CUTSCENES.md); the host plays it and runs
        // its end script. oPlayer, bPlayImmediately and bActorsHaveWeapons are popped and not
        // used; each tag of aTags is the name of the actor played by the object at the same place of aReplacements,
        // bound as the cut loads (`BindObjectIdToActorByTag` 0x007E3390:
        // `cutscene::player::bind_object_id_to_actor_by_tag`). The cut's name is a resource: LoadCutscene pops it with
        // StackPopResource (CALL 0x00A2F5F0 at 0x0066D2A3), as shipped scripts push it (bhm000ar_generic_area's
        // `bhmcs_intro.cut`, the Harrowing's intro).
        let cutscene = m.stack_pop_resource()?; // CALL 0x00A2F5F0 at 0x0066D2A3
        m.pop_object()?; // CALL StackPopObject at 0x0066D2E3
        m.pop_int()?; // CALL StackPopInteger at 0x0066D322
        let tags = match m.pop()? {
            Value::Array(_, tags) => tags,
            v => return Err(format!("a string[] wanted, {v:?} found")),
        };
        let objects = match m.pop()? {
            Value::Array(_, objects) => objects,
            v => return Err(format!("an object[] wanted, {v:?} found")),
        };
        m.pop_int()?; // CALL StackPopInteger at 0x0066D35E
        let replacements = tags
            .to_vec()
            .iter()
            .zip(&objects.to_vec())
            .filter_map(|(t, o)| match (t, o) {
                (Value::String(t), Value::Object(o)) => Some((t.to_string(), *o)),
                _ => None,
            })
            .collect();
        // Loaded and its mode asked in the call (World::load_script_cutscene), so in the scripts' order (#599).
        if !self
            .game
            .world
            .load_script_cutscene(self.game.tables, cutscene.to_string(), replacements)
        {
            self.game.print(format!("cutscene {cutscene}: not loaded"));
        }
        Ok(())
    }

    /// The handler of the commands `GUIS` lists.
    pub(crate) fn play_cutscene(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        let Some(&(_, args, name)) = GUIS.iter().find(|g| g.0 == command) else {
            return Err(format!("script function {command} is not one GUIS lists"));
        };
        // The first argument, where it is a name, says which (the movie, the cutscene, ...).
        let mut what = None;
        for i in 0..args {
            if let (0, Value::String(s) | Value::Resource(s)) = (i, m.pop()?) {
                what = Some(s);
            }
        }
        let what = what.as_deref().unwrap_or_default();
        self.game.print(if what.is_empty() {
            format!("gui: {name}")
        } else {
            format!("gui: {name} {what}")
        });
        Ok(())
    }

    pub(crate) fn begin_slideshow(&mut self, m: &mut Machine) -> Result<(), String> {
        // BeginSlideshow(rConversation) (0x0065DC30, DAOLib dev/script_commands/dialog.md, dev/PLOTS.md): the name cut
        // at the first '.', a conversation built from it with no participants and forced (0x0068CEE0(-1, -1, name,
        // 1)) and game mode 4 asked for with it (0x006414A0). A conversation that does not open (`Conversation::Open`
        // 0x007EF310: no name, no resource, no conversation header) makes `Create` answer null (0x0068CF81), so no data
        // is made and no mode is asked for: nothing happens and the script goes on.
        let name = m.stack_pop_resource()?; // StackPopResource, 0x0065DC7A
        let stem = name.split('.').next().unwrap_or_default();
        self.game.print(format!("gui: slideshow {stem}"));
        let opens = self.game.tables.conversation_opens(stem); // `Conversation::Open` CALL 0x0068CF49
        if opens {
            self.game.world.ask_conversation(ConversationRequest {
                owner: OBJECT_INVALID,
                other: OBJECT_INVALID,
                tag: String::new(),
                file: stem.to_owned(),
                forced: true,
            });
        }
        Ok(())
    }

    pub(crate) fn play_movie(&mut self, m: &mut Machine) -> Result<(), String> {
        // PlayMovie(sMovie) (0x0065ECB0, ForScript_PlayMovie 0x006DC680, DAOLib
        // dev/script_commands/cutscene.md): the name as given is queued when it is not empty
        // (`GameModeMovie::QueueMovie` 0x006DC660), and mode 10 is asked unforced whatever the name (0x006DC6CE), so an
        // empty name gives a movie mode that finds its queue empty and finishes at its first update (0x006DC200). The
        // host plays the queue (paragon's video.rs) and ends the mode as it empties (`World::finish_movie`). Under the
        // mode's no-movies byte (+0x99, DragonAge.ini's [DebugOptions] DisableMovies) nothing is done
        // (`World::play_movie`). StackPopResource at 0x0065ECFB: a top cell that is no resource (an int, a string, the
        // empty stack) fails the command with -639 (`JNZ` at 0x0065ED02) before the movie is queued or the mode asked
        // for.
        let name = m.stack_pop_resource()?; // StackPopResource at 0x0065ECFB
        // Queued, filed (ForScript_PlayMovie's `SetGameMode(10, 0)`, the CALL at 0x006DC6D0), the OnMovie ducking event
        // played (0x006DC6FD) and the not-finished byte set (0x006DC713): the controller takes the mode at its update.
        self.game.world.play_movie(&name); // CALL 0x0065ED44, ForScript_PlayMovie 0x006DC680
        self.game.print(format!("gui: movie {name}"));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::gui::{ConversationRequest, GameMode, ModeData};
    use crate::scripting::commands::names::{BEGIN_SLIDESHOW, LOAD_CUTSCENE};
    use crate::scripting::value::{OBJECT_INVALID, OBJECTS, STRINGS, Value};
    use crate::test_support::call_with_data;
    use crate::world::World;
    use std::sync::Arc;

    struct Media;

    impl crate::world::game::Data for Media {
        fn conversation_opens(&self, name: &str) -> bool {
            matches!(name, "epi_slides" | "cir_slides")
        }

        fn cutscene_area_required(&self, name: &str) -> Option<bool> {
            (name == "cut").then_some(false)
        }
    }

    /// `LoadCutscene` (0x0066D230) validates all six stack pops (Resource, Object, Int, Array, Array, Int) and fails
    /// without queuing a cutscene request on any type mismatch.
    #[test]
    fn load_cutscene_validates_all_six_argument_types() {
        let valid = |hero: u32| -> [Value; 6] {
            [
                Value::Resource(Arc::from("cut")),
                Value::Object(hero),
                Value::Int(1),
                Value::array(STRINGS, Vec::new()),
                Value::array(OBJECTS, Vec::new()),
                Value::Int(0),
            ]
        };
        let wrong: [(usize, Value); 5] = [
            (1, Value::Int(0)),
            (2, Value::Float(1.0)),
            (3, Value::Int(0)),
            (4, Value::String(Arc::from("not_array"))),
            (5, Value::Float(0.0)),
        ];
        for (index, bad) in wrong {
            let mut world = World::default();
            let hero = world.hero();
            let mut args = valid(hero);
            args[index] = bad;
            let (ran, _) = call_with_data(&mut world, Some(&Media), hero, LOAD_CUTSCENE, &args, 6);
            assert!(ran.is_err(), "argument {index} mismatch must fail");
            assert!(
                world.game_mode_controller().requests().is_empty(),
                "argument {index} mismatch must not queue a cutscene"
            );
        }
    }

    /// `BeginSlideshow` (0x0065DC30) synchronously queues a forced `GM_DIALOG` request on `GameModeController` in
    /// script call order, preserving multiple calls and queuing nothing when `Conversation::Open` fails.
    #[test]
    fn begin_slideshow_queues_forced_dialog_synchronously_in_script_order() {
        let mut world = World::default();
        let hero = world.hero();
        let (ran, _) = call_with_data(
            &mut world,
            Some(&Media),
            hero,
            BEGIN_SLIDESHOW,
            &[Value::Resource(Arc::from("missing.dlg"))],
            1,
        );
        assert!(ran.is_ok());
        assert!(world.game_mode_controller().requests().is_empty());

        let (ran, _) = call_with_data(
            &mut world,
            Some(&Media),
            hero,
            BEGIN_SLIDESHOW,
            &[Value::Resource(Arc::from("epi_slides.dlg.bak"))],
            1,
        );
        assert!(ran.is_ok());
        let cut_args = [
            Value::Resource(Arc::from("cut")),
            Value::Object(hero),
            Value::Int(1),
            Value::array(STRINGS, Vec::new()),
            Value::array(OBJECTS, Vec::new()),
            Value::Int(0),
        ];
        let (ran, _) = call_with_data(&mut world, Some(&Media), hero, LOAD_CUTSCENE, &cut_args, 6);
        assert!(ran.is_ok());
        let (ran, _) = call_with_data(
            &mut world,
            Some(&Media),
            hero,
            BEGIN_SLIDESHOW,
            &[Value::Resource(Arc::from("cir_slides"))],
            1,
        );
        assert!(ran.is_ok());

        let queued: Vec<(GameMode, bool, Option<ModeData>)> = world
            .game_mode_controller()
            .requests()
            .iter()
            .map(|r| (r.mode, r.force, r.data.clone()))
            .collect();
        assert_eq!(
            queued,
            vec![
                (
                    GameMode::Dialog,
                    true,
                    Some(ModeData::Conversation(ConversationRequest {
                        owner: OBJECT_INVALID,
                        other: OBJECT_INVALID,
                        tag: String::new(),
                        file: "epi_slides".to_owned(),
                        forced: true,
                    }))
                ),
                (
                    GameMode::Cutscene,
                    true,
                    Some(ModeData::Cutscene {
                        name: "cut".to_owned(),
                        replacements: Vec::new(),
                    })
                ),
                (
                    GameMode::Dialog,
                    true,
                    Some(ModeData::Conversation(ConversationRequest {
                        owner: OBJECT_INVALID,
                        other: OBJECT_INVALID,
                        tag: String::new(),
                        file: "cir_slides".to_owned(),
                        forced: true,
                    }))
                ),
            ]
        );
    }
}
