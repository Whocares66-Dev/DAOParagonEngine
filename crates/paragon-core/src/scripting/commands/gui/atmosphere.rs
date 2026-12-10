//! The atmosphere and frame-effect script commands' handlers (SetAtmosphere, SetAtmosphereRGB, ResetAtmosphere,
//! FB_SetEffectResource), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::game::party::selection;
use crate::gui::script_commands::set_atmosphere;
use crate::gui::script_commands::{CLOUD_COLOUR, CLOUD_COLOUR_FLOATS, FOG_COLOUR, SUN_COLOUR, SUN_COLOUR_FLOATS};
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;

#[expect(
    clippy::unnecessary_wraps,
    reason = "a script command's handler answers a Result, the handler table's slot type, whether or not it can fail"
)]
impl Functions<'_> {
    pub(crate) fn set_atmosphere_rgb(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetAtmosphereRGB (0x00664D60, DAOLib dev/script_commands/Party.md): the sun's (20),
        // the clouds' (21) and the fog's (23) colour on the controlled creature's area; any other
        // parameter fails the script (the handler returns -640). A cell that is no int, then three
        // that are no floats, fail it with -639 (0x00664D76).
        let param = m.pop_int()?;
        let mut rgb = [0.0; 3];
        for c in &mut rgb {
            *c = m.pop_float()?;
        }
        // The area test comes first (GetControlledArea's call at 0x00664DCA, JZ at 0x00664DD1): with none, any
        // parameter returns 0.
        let area = selection::get_controlled_area(self.game.world); // GetControlledArea's call, 0x00664DCA
        if area.is_none() {
            return Ok(());
        }
        // The sun's and the clouds' colours are the three floats of the block that SetAtmosphere's ids write (the same
        // offsets): each channel is set as that id, so either command's later write is the one the sky keeps. The fog's
        // (+0x00..+0x08, 0x00664E03..0x00664E10) is written by no SetAtmosphere id and stays one entry.
        let channels = match param {
            SUN_COLOUR => SUN_COLOUR_FLOATS,
            CLOUD_COLOUR => CLOUD_COLOUR_FLOATS,
            FOG_COLOUR => {
                set_atmosphere(self.game.world, param, rgb);
                return Ok(());
            }
            _ => return Err(format!("SetAtmosphereRGB: parameter {param} is not a colour (-640)")), // 0x00664DF4
        };
        for (id, value) in channels.into_iter().zip(rgb) {
            set_atmosphere(self.game.world, id, [value, 0.0, 0.0]);
        }
        Ok(())
    }

    pub(crate) fn fb_set_effect_resource(&mut self, m: &mut Machine) -> Result<(), String> {
        // FB_SetEffectResource (0x00651880): the effect, its float resource and the value, set on the current area's
        // list before the command returns; an unknown effect or a resource that is not a float is ignored.
        let effect = m.pop_string()?.to_string();
        let resource = m.pop_string()?.to_string();
        let value = m.pop_float()?;
        self.game
            .world
            .frame_effects_mut()
            .set_effect_resource(&effect, &resource, value);
        Ok(())
    }

    pub(crate) fn fb_set_effect_enabled(&mut self, m: &mut Machine) -> Result<(), String> {
        // FB_SetEffectEnabled (0x006519B0): the effect switched on (any non-zero) or off.
        let effect = m.pop_string()?.to_string();
        let on = m.pop_int()? != 0;
        self.game.world.frame_effects_mut().set_effect_enabled(&effect, on);
        Ok(())
    }

    pub(crate) fn set_atmosphere_command(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetAtmosphere (0x00664A10): one float into the live sky block by parameter id (30 cases; the colour ids 8,
        // 19, 20, 21 and 23, and any above 29, return -640 and fail the script). Id 29 writes block +0x7C. Nothing
        // without a controlled area.
        let param = m.pop_int()?;
        let value = m.pop_float()?;
        // The area test comes first (GetControlledArea's call at 0x00664A52, JZ at 0x00664A59): with none, any
        // parameter returns 0.
        let area = selection::get_controlled_area(self.game.world); // GetControlledArea's call, 0x00664A52
        if area.is_none() {
            return Ok(());
        }
        if !(0..=29).contains(&param) || matches!(param, 8 | 19 | 20 | 21 | 23) {
            return Err(format!(
                "SetAtmosphere: parameter {param} has no float in the sky block (-640)"
            ));
        }
        set_atmosphere(self.game.world, param, [value, 0.0, 0.0]);
        Ok(())
    }

    pub(crate) fn reset_atmosphere(&mut self) -> Result<(), String> {
        // ResetAtmosphere (0x00664E80): the live sky restored from the area's own block, undoing every set.
        // Nothing without a controlled area (GetControlledArea's call at 0x00664E8D, JZ at 0x00664E94).
        let area = selection::get_controlled_area(self.game.world); // GetControlledArea's call, 0x00664E8D
        if area.is_some() {
            self.game.world.interface_mut().atmosphere.clear();
        }
        Ok(())
    }
}
