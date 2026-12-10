//! anim_base (m2da_base 0, Animations): one row an animation, as the animation player and the commands read it.

use super::table;

table! { anim_base = 0 {
    /// The animation the row's hands on to when it is done (a one-shot's next, a loop's exit); 0, none, where absent:
    /// `GdaTables::GetAnimTransitionTo` 0x005CA6B0 returns 0 where its read answers false.
    transition_to: Int "TransitionTo" 0xFFC372E7, absent 0;
    /// GetAnimName reports whether it found a name. GetAnimNameOrEmpty (0x005CB810) uses an empty string on failure.
    /// `GdaTables::LoadAnimNames` 0x005CB4F0 skips rows without a name.
    anim_name: Text "AnimName" 0x7A398AF9, absent by reader;
    /// GetAnimDisableLookAt (0x005CA660) leaves the answer at 0 where absent.
    disable_look_at: Bool "DisableLookAt" 0x07EF3CC0, absent false;
    /// The state of the animation. `GdaTables::GetAnimState` 0x005CA710 returns -1 for a missing cell.
    state: Int "State" 0xE991BD51, absent -1;
    /// The fallback animation. `GdaTables::GetAnimReplacement` 0x005CA6E0 returns 0 for a missing cell.
    replacement: Int "Replacement" 0xC47761F2, absent 0;
    /// Bitflags of the animation row (bit 0 looping, bit 2 look request); 0 where absent (`GdaTables::AnimTypeHasFlag`
    /// 0x005CA610 returns false where absent or no bit matches).
    type_: Int "Type" 0x12A02374, absent 0;
} }
