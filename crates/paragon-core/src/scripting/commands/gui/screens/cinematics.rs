use crate::gui::script_commands::GUIS;
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;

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
        m.pop()?;
        m.pop()?;
        let tags = m.pop()?;
        let objects = m.pop()?;
        m.pop()?;
        let replacements = match (tags, objects) {
            (Value::Array(_, tags), Value::Array(_, objects)) => tags
                .to_vec()
                .iter()
                .zip(&objects.to_vec())
                .filter_map(|(t, o)| match (t, o) {
                    (Value::String(t), Value::Object(o)) => Some((t.to_string(), *o)),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        };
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
            self.game.world.interface_mut().slideshow = Some(stem.to_owned());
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
