//! anim_base (m2da_base 0, Animations): one row an animation, as the animation player and the commands read it.

use super::table;

table! { anim_base = 0 {
    /// The animation the row's hands on to when it is done (a one-shot's next, a loop's exit); 0, none, where absent:
    /// `GdaTables::GetAnimTransitionTo` 0x005CA6B0 returns 0 where its read answers false.
    transition_to: Int "TransitionTo" 0xFFC372E7, absent 0;
    /// GetAnimName reports whether it found a name. GetAnimNameOrEmpty (0x005CB810) uses an empty string on failure.
    anim_name: Text "AnimName" 0x7A398AF9, absent by reader;
    /// GetAnimDisableLookAt (0x005CA660) leaves the answer at 0 where absent.
    disable_look_at: Bool "DisableLookAt" 0x07EF3CC0, absent false;
} }
