//! The engine's side of a movie that Ruffle gives an embedder no way to reach (issue #19).
//!
//! Scaleform's `GFxMovieView` has `SetVariable`, `GetVariable` and `Invoke`, which the engine calls (`_root.PlayScene`,
//! `TokenManager.PerformBatchTokenReplacements`, ...), and GFx's own extensions to ActionScript 2 (`Mouse.LEFT`,
//! `Mouse.getTopMostEntity`, the engine's mouse events). Ruffle's ActionScript machine is private to `ruffle_core`;
//! what it offers an embedder is `ExternalInterface`. So a script is put at the head of every movie's first frame
//! (`as/bridge.as`, compiled by `tools/bridge_as.py` to `bridge.bin`: read that file for what it does) that registers
//! callbacks the embedder calls (`Player::call_internal_interface`):
//!
//! - `daoSet`, `daoGet`, `daoInvoke`: the engine's calls in;
//! - `daoMouse(kind, button)`: the engine's mouse events to the movies' `Mouse` listeners, with the engine's button
//!   numbers (0 left, 1 right, 2 middle, +4 a double click);
//! - `daoOver`: whether the mouse is over something that takes it;
//!
//! and defines the properties `_root.fsc_retval` and `fsc_retval2` (the answer to an `fscommand`, which the game's
//! script reads right after the call and Ruffle's `fscommand` hook cannot set: the getter asks the embedder),
//! `Mouse.LEFT`, `RIGHT` and `MIDDLE`; and replaces `Key.isDown` and `Key.isToggled`
//! by questions to the embedder (`daoKeyDown`, `daoKeyToggled`): the movie root's keyboard state.
//!
//! The script is ActionScript 2 compiled to bytecode once, not by the build, so the build needs no JDK.

pub const SET: &str = "daoSet";
pub const GET: &str = "daoGet";
pub const INVOKE: &str = "daoInvoke";
pub const UPDATE_LAYOUTS: &str = "daoUpdateLayouts";
pub const FIND_CLIP: &str = "daoFindClip";
pub const CHILD_CLIPS: &str = "daoChildClips";
pub const DELIVER_TOKENS: &str = "daoDeliverTokens";
pub const MOUSE: &str = "daoMouse";
pub const OVER: &str = "daoOver";
pub const RETVAL: &str = "daoRetval";
pub const RETVAL2: &str = "daoRetval2";
pub const KEY_DOWN: &str = "daoKeyDown";
pub const KEY_TOGGLED: &str = "daoKeyToggled";

/// The compiled `as/bridge.as`: a DoAction's actions, ending with the end action.
const SCRIPT: &[u8] = include_bytes!("bridge.bin");

/// Actions, assembled: what the engine sets in a movie as it is made.
struct Asm(Vec<u8>);

enum Item<'a> {
    Bool(bool),
    Str(&'a str),
    Int(i32),
}

impl Asm {
    fn push(&mut self, items: &[Item]) -> &mut Self {
        let mut data = Vec::new();
        for item in items {
            match item {
                Item::Str(s) => {
                    data.push(0);
                    data.extend_from_slice(s.as_bytes());
                    data.push(0);
                }
                Item::Bool(b) => data.extend_from_slice(&[5, u8::from(*b)]),
                Item::Int(n) => {
                    data.push(7);
                    data.extend_from_slice(&n.to_le_bytes());
                }
            }
        }
        self.0.push(0x96);
        self.0.extend_from_slice(&(data.len() as u16).to_le_bytes());
        self.0.extend_from_slice(&data);
        self
    }
}

/// What the engine sets in a movie as it is made, before its first frame (`SetVariable` on the new view).
#[derive(Clone, Debug)]
pub enum Init {
    Bool(bool),
    Int(i32),
    Str(String),
}

fn script(init: &[(String, Init)]) -> Vec<u8> {
    let mut main = Asm(Vec::new());
    // Scaleform GFx cursor type constants expected by `Element.as`'s `Mouse.setCursorType` switch.
    for (name, value) in [("ARROW", 0), ("HAND", 1), ("IBEAM", 2)] {
        main.push(&[Item::Str("Mouse")]);
        main.0.push(0x1C); // GetVariable
        main.push(&[Item::Str(name), Item::Int(value)]);
        main.0.push(0x4F); // SetMember
    }
    for (path, value) in init {
        main.push(&[Item::Str(path)]);
        match value {
            Init::Bool(b) => main.push(&[Item::Bool(*b)]),
            Init::Int(n) => main.push(&[Item::Int(*n)]),
            Init::Str(s) => main.push(&[Item::Str(s)]),
        };
        main.0.push(0x1D); // SetVariable
    }
    main.0.extend_from_slice(SCRIPT);
    main.0
}

/// `swf` (uncompressed, from `gfx::to_swf`) with the script as its first tag.
pub fn inject(swf: &[u8], init: &[(String, Init)]) -> Result<Vec<u8>, String> {
    if swf.get(..3) != Some(b"FWS") {
        return Err("not an uncompressed SWF".into());
    }
    let nbits = (swf[8] >> 3) as usize;
    let at = 8 + (5 + 4 * nbits).div_ceil(8) + 4;
    let code = script(init);
    let mut tag = Vec::new();
    tag.extend_from_slice(&((12u16 << 6) | 63).to_le_bytes());
    tag.extend_from_slice(&(code.len() as u32).to_le_bytes());
    tag.extend_from_slice(&code);
    let mut out = swf[..at].to_vec();
    out.extend_from_slice(&tag);
    out.extend_from_slice(&swf[at..]);
    let len = out.len() as u32;
    out[4..8].copy_from_slice(&len.to_le_bytes());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_script_is_the_first_tag_and_the_length_follows() {
        // FWS 8, a frame rectangle of nbits 0 (one byte), rate, count, ShowFrame, End.
        let mut swf = b"FWS\x08\0\0\0\0".to_vec();
        swf.extend_from_slice(&[0, 0, 0x0C, 1, 0, 0x40, 0, 0, 0]);
        let len = swf.len() as u32;
        swf[4..8].copy_from_slice(&len.to_le_bytes());
        let out = inject(&swf, &[("GUISystem.RunningInGame".into(), Init::Bool(true))]).unwrap();
        assert_eq!(u32::from_le_bytes(out[4..8].try_into().unwrap()) as usize, out.len());
        let at = 8 + 1 + 4;
        // DoAction (12), the long form.
        assert_eq!(u16::from_le_bytes([out[at], out[at + 1]]), (12 << 6) | 63);
        let size = u32::from_le_bytes(out[at + 2..at + 6].try_into().unwrap()) as usize;
        let actions = &out[at + 6..at + 6 + size];
        assert_eq!(actions.last(), Some(&0), "the action list ends");
        // AVM1 Push(Boolean true), SetVariable must run before the callbacks are installed.
        let assignment = b"GUISystem.RunningInGame\0\x96\x02\0\x05\x01\x1d";
        let setup = actions.strip_suffix(SCRIPT).expect("bridge follows the initial values");
        assert!(setup.ends_with(assignment));
        assert_eq!(&out[at + 6 + size..], &swf[at..]);
    }

    #[test]
    fn the_compiled_script_names_what_the_host_calls() {
        for name in [
            SET,
            GET,
            INVOKE,
            UPDATE_LAYOUTS,
            FIND_CLIP,
            CHILD_CLIPS,
            DELIVER_TOKENS,
            MOUSE,
            OVER,
            RETVAL,
            RETVAL2,
        ] {
            assert!(
                SCRIPT.split(|&byte| byte == 0).any(|entry| entry == name.as_bytes()),
                "{name} is not in bridge.bin: rerun tools/bridge_as.py"
            );
        }
    }
}
