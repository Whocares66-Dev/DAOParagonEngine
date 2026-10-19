//! The engine's calls into a movie, without a Ruffle of our own (issue #19).
//!
//! Scaleform's `GFxMovieView` has `SetVariable`, `GetVariable` and `Invoke`, which the engine calls (`_root.PlayScene`,
//! `TokenManager.PerformBatchTokenReplacements`, ...). Ruffle's ActionScript 1/2 machine is private to `ruffle_core`;
//! what it offers an embedder is `ExternalInterface`. So a small script is put at the head of the movie's first frame
//! that registers three callbacks, and the embedder calls those (`Player::call_internal_interface`). In ActionScript:
//!
//! ```text
//! ExternalInterface.addCallback("daoSet", null, function (p, v) { set(p, v); });
//! ExternalInterface.addCallback("daoGet", null, function (p) { return eval(p); });
//! ExternalInterface.addCallback("daoInvoke", null, function (o, m, a, b, c, d, e, f) { return eval(o)[m](a, b, c, d, e, f); });
//! _root.addProperty("fsc_retval", function () { var r = ExternalInterface.call("daoRetval"); if (r == null) return _root.__fsc; return r; },
//!                                 function (v) { _root.__fsc = v; });
//! ```
//!
//! The last is the answer to an `fscommand`: the game's script reads `_root.fsc_retval` right after the call, and
//! Ruffle's `fscommand` hook has no way to set a variable, so the variable is a property whose getter asks the embedder.
//! (A two-line change to Ruffle, handing the hook its `UpdateContext`, would make this unnecessary.)

pub const SET: &str = "daoSet";
pub const GET: &str = "daoGet";
pub const INVOKE: &str = "daoInvoke";
pub const RETVAL: &str = "daoRetval";
pub const RETVAL2: &str = "daoRetval2";

/// Actions, assembled.
struct Asm(Vec<u8>);

enum Item<'a> {
    Bool(bool),
    Str(&'a str),
    Null,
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
                Item::Null => data.push(2),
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

    fn op(&mut self, code: u8) -> &mut Self {
        self.0.push(code);
        self
    }

    /// An anonymous function: pushed on the stack.
    fn function(&mut self, params: &[&str], body: &Asm) -> &mut Self {
        let mut head = vec![0u8]; // no name
        head.extend_from_slice(&(params.len() as u16).to_le_bytes());
        for p in params {
            head.extend_from_slice(p.as_bytes());
            head.push(0);
        }
        head.extend_from_slice(&(body.0.len() as u16).to_le_bytes());
        self.0.push(0x9B);
        self.0.extend_from_slice(&(head.len() as u16).to_le_bytes());
        self.0.extend_from_slice(&head);
        self.0.extend_from_slice(&body.0);
        self
    }

    /// The variable `name`, on the stack.
    fn var(&mut self, name: &str) -> &mut Self {
        self.push(&[Item::Str(name)]).op(0x1C)
    }

    /// `flash.external.ExternalInterface`, on the stack (ActionScript 2 has no global of the short name).
    fn external_interface(&mut self) -> &mut Self {
        self.var("flash")
            .push(&[Item::Str("external")])
            .op(0x4E)
            .push(&[Item::Str("ExternalInterface")])
            .op(0x4E)
    }

    /// `ExternalInterface.addCallback(name, null, <function on the stack>)`: the function is pushed first.
    fn add_callback(&mut self, name: &str, params: &[&str], body: &Asm) -> &mut Self {
        self.function(params, body);
        self.push(&[Item::Null, Item::Str(name), Item::Int(3)]);
        self.external_interface().push(&[Item::Str("addCallback")]);
        self.op(0x52).op(0x17) // CallMethod, Pop
    }
}

const ARGS: [&str; 6] = ["a", "b", "c", "d", "e", "f"];

/// What the engine sets in a movie as it is made, before its first frame (`SetVariable` on the new view).
#[derive(Clone, Debug)]
pub enum Init {
    Bool(bool),
    Int(i32),
    Str(String),
}

/// `_root.addProperty(name, getter, setter)`: the getter is `var r = ExternalInterface.call(question); if (r == null)
/// return _root.<name>_; return r;`, the setter keeps what the script itself sets for the getter to give when the host
/// has no answer (the game's script clears it before an fscommand and reads it right after).
fn answer_property(main: &mut Asm, name: &str, question: &str) {
    let kept = format!("__{name}");
    let mut fallback = Asm(Vec::new());
    fallback.var("_root").push(&[Item::Str(&kept)]).op(0x4E).op(0x3E);
    let mut getter = Asm(Vec::new());
    getter.push(&[Item::Str("r"), Item::Str(question), Item::Int(1)]);
    getter.external_interface().push(&[Item::Str("call")]).op(0x52).op(0x3C); // DefineLocal
    getter.var("r").push(&[Item::Null]).op(0x49).op(0x12); // Equals2, Not
    getter.0.extend_from_slice(&[0x9D, 2, 0]); // If, over the fallback
    getter.0.extend_from_slice(&(fallback.0.len() as i16).to_le_bytes());
    getter.0.extend_from_slice(&fallback.0);
    getter.var("r").op(0x3E);
    let mut keep = Asm(Vec::new());
    keep.var("_root").push(&[Item::Str(&kept)]).var("v").op(0x4F); // SetMember
    // The arguments last to first.
    main.function(&["v"], &keep);
    main.function(&[], &getter);
    main.push(&[Item::Str(name), Item::Int(3)]);
    main.var("_root").push(&[Item::Str("addProperty")]);
    main.op(0x52).op(0x17);
}

fn script(init: &[(String, Init)]) -> Vec<u8> {
    let mut set = Asm(Vec::new());
    set.var("p").var("v").op(0x1D); // SetVariable
    let mut get = Asm(Vec::new());
    get.var("p").op(0x1C).op(0x3E); // GetVariable, Return
    let mut invoke = Asm(Vec::new());
    // The arguments last to first, their count, the object, the method, then CallMethod.
    for a in ARGS.iter().rev() {
        invoke.var(a);
    }
    invoke
        .push(&[Item::Int(6)])
        .var("o")
        .op(0x1C)
        .var("m")
        .op(0x52)
        .op(0x3E);
    let mut main = Asm(Vec::new());
    for (path, value) in init {
        main.push(&[Item::Str(path)]);
        match value {
            Init::Bool(b) => main.push(&[Item::Bool(*b)]),
            Init::Int(n) => main.push(&[Item::Int(*n)]),
            Init::Str(s) => main.push(&[Item::Str(s)]),
        };
        main.op(0x1D);
    }
    main.add_callback(SET, &["p", "v"], &set);
    main.add_callback(GET, &["p"], &get);
    let mut params = vec!["o", "m"];
    params.extend(ARGS);
    main.add_callback(INVOKE, &params, &invoke);
    answer_property(&mut main, "fsc_retval", RETVAL);
    answer_property(&mut main, "fsc_retval2", RETVAL2);
    main.op(0);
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
        // FWS 8, a frame rectangle of nbits 0 (one byte), rate, count, then End.
        let mut swf = b"FWS\x08\0\0\0\0".to_vec();
        swf.extend_from_slice(&[0, 0, 0, 0x0C, 1, 0, 0, 0]);
        let len = swf.len() as u32;
        swf[4..8].copy_from_slice(&len.to_le_bytes());
        let out = inject(&swf, &[("GUISystem.RunningInGame".into(), Init::Bool(true))]).unwrap();
        assert_eq!(u32::from_le_bytes(out[4..8].try_into().unwrap()) as usize, out.len());
        let at = 8 + 1 + 4;
        // DoAction (12), the long form.
        assert_eq!(u16::from_le_bytes([out[at], out[at + 1]]), (12 << 6) | 63);
        let size = u32::from_le_bytes(out[at + 2..at + 6].try_into().unwrap()) as usize;
        assert_eq!(out[at + 6 + size - 1], 0, "the action list ends");
        assert_eq!(&out[at + 6 + size..], &swf[at..]);
    }
}
