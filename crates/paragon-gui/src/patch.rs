//! In-memory SWF / Scaleform `.gfx` bytecode patching.
//!
//! Dragon Age's interface screens are Flash 8 (ActionScript 2) movies whose lists are built in script
//! (`AddKeyBinding("TogglePause")`) and whose tabs are `DefineSprite` clips placing control symbols via
//! `PlaceObject2`. Patching the uncompressed SWF/GFX stream before Ruffle loads it lets mods add native controls,
//! key-binding rows, or startup scripts while updating every enclosing tag length, function body size, and branch
//! offset.

use std::collections::HashSet;
use std::io::{Read, Write};

const HEADER_LEN: usize = 8;
const MAX_INFLATED: usize = 64 * 1024 * 1024;

const TAG_END: u16 = 0;
const TAG_SHOW_FRAME: u16 = 1;
const TAG_DO_ACTION: u16 = 12;
const TAG_PLACE_OBJECT2: u16 = 26;
const TAG_REMOVE_OBJECT2: u16 = 28;
const TAG_DEFINE_BITS_LOSSLESS2: u16 = 36;
const TAG_DEFINE_EDIT_TEXT: u16 = 37;
const TAG_DEFINE_SPRITE: u16 = 39;
const TAG_FRAME_LABEL: u16 = 43;
const TAG_EXPORT_ASSETS: u16 = 56;
const TAG_DO_INIT_ACTION: u16 = 59;
const TAG_PLACE_OBJECT3: u16 = 70;

const OP_POP: u8 = 0x17;
const OP_CALL_FUNCTION: u8 = 0x3D;
const OP_STORE_REGISTER: u8 = 0x87;
const OP_CONSTANT_POOL: u8 = 0x88;
const OP_DEFINE_FUNCTION2: u8 = 0x8E;
const OP_TRY: u8 = 0x8F;
const OP_WITH: u8 = 0x94;
const OP_PUSH: u8 = 0x96;
const OP_JUMP: u8 = 0x99;
const OP_DEFINE_FUNCTION: u8 = 0x9B;
const OP_IF: u8 = 0x9D;

/// Decompresses a `CFX`/`CWS` movie to uncompressed `GFX`/`FWS`, or copies an already uncompressed movie up to its
/// header length. Returns `None` for invalid input.
pub fn unpack(file: &[u8]) -> Option<Vec<u8>> {
    if file.len() < HEADER_LEN {
        return None;
    }
    let sig = &file[..3];
    let length = u32::from_le_bytes(file[4..8].try_into().ok()?) as usize;
    if length < HEADER_LEN {
        return None;
    }
    match sig {
        b"GFX" | b"FWS" => (file.len() >= length).then(|| file[..length].to_vec()),
        b"CFX" | b"CWS" => {
            let mut inflated = Vec::new();
            flate2::read::ZlibDecoder::new(&file[HEADER_LEN..])
                .take((MAX_INFLATED + 1) as u64)
                .read_to_end(&mut inflated)
                .ok()?;
            if inflated.len() > MAX_INFLATED || inflated.len() < length - HEADER_LEN {
                return None;
            }
            let mut movie = Vec::with_capacity(length);
            movie.push(if sig == b"CFX" { b'G' } else { b'F' });
            movie.extend_from_slice(&file[1..HEADER_LEN]);
            movie.extend_from_slice(&inflated[..length - HEADER_LEN]);
            Some(movie)
        }
        _ => None,
    }
}

/// A value pushed onto the ActionScript 2 stack.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Text(String),
    Integer(i32),
    Float(f32),
    Bool(bool),
    Register(u8),
    Null,
    Undefined,
}

impl Value {
    pub fn text(value: impl Into<String>) -> Self {
        Self::Text(value.into())
    }
}

/// Zero-operand ActionScript 2 opcodes emitted by movie patchers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Op {
    Subtract = 0x0B,
    Divide = 0x0D,
    Not = 0x12,
    Pop = 0x17,
    GetVariable = 0x1C,
    Delete = 0x3A,
    CallFunction = 0x3D,
    Return = 0x3E,
    NewObject = 0x40,
    InitArray = 0x42,
    InitObject = 0x43,
    Add2 = 0x47,
    Equals2 = 0x49,
    GetMember = 0x4E,
    SetMember = 0x4F,
    CallMethod = 0x52,
    Greater = 0x67,
}

/// One ActionScript statement of the form `function(argument);`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub function: String,
    pub argument: String,
}

impl Call {
    pub fn new(function: impl Into<String>, argument: impl Into<String>) -> Self {
        Self {
            function: function.into(),
            argument: argument.into(),
        }
    }
}

/// Matches the start of a member assignment `r<reg>.<member> = ...;`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberSet {
    pub reg: u8,
    pub member: String,
}

/// An instance placed inside a `DefineSprite`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instance {
    pub name: String,
    pub sprite: u16,
    pub character: u16,
    pub depth: u16,
    pub deepest: u16,
    pub x: i32,
    pub y: i32,
}

/// A new `PlaceObject2` entry to insert into a `DefineSprite`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placement {
    pub name: String,
    pub character: u16,
    pub depth: u16,
    pub x: i32,
    pub y: i32,
}

/// Emits a single `ActionPush` (`0x96`) with literal strings/integers/registers/nulls.
pub fn push(values: &[Value]) -> Vec<u8> {
    let mut body = Vec::new();
    for value in values {
        match value {
            Value::Text(s) => {
                body.push(0);
                append_cstr(&mut body, s);
            }
            Value::Integer(n) => {
                body.push(7);
                body.extend_from_slice(&n.to_le_bytes());
            }
            Value::Float(n) => {
                body.push(1);
                body.extend_from_slice(&n.to_le_bytes());
            }
            Value::Bool(b) => {
                body.push(5);
                body.push(u8::from(*b));
            }
            Value::Register(r) => {
                body.push(4);
                body.push(*r);
            }
            Value::Null => body.push(2),
            Value::Undefined => body.push(3),
        }
    }
    let mut out = Vec::with_capacity(3 + body.len());
    out.push(OP_PUSH);
    out.extend_from_slice(&(body.len() as u16).to_le_bytes());
    out.extend_from_slice(&body);
    out
}

/// Emits a single zero-operand opcode.
pub fn do_op(op: Op) -> Vec<u8> {
    vec![op as u8]
}

/// Emits an anonymous zero-arg `DefineFunction2` with `this` preloaded into register 1 (flags `0x0029`).
pub fn function(body: &[u8]) -> Vec<u8> {
    function_with_params(&[], body)
}

/// Emits an anonymous `DefineFunction2` with `this` preloaded into register 1 (flags `0x0029`) and each parameter
/// bound sequentially to registers `2..`.
pub fn function_with_params(params: &[&str], body: &[u8]) -> Vec<u8> {
    let mut record = Vec::new();
    append_cstr(&mut record, "");
    record.extend_from_slice(&(params.len() as u16).to_le_bytes());
    // Register 0 is reserved; register 1 holds `this`; parameters occupy 2..(2 + params.len()).
    record.push((2 + params.len()) as u8);
    record.extend_from_slice(&0x0029u16.to_le_bytes());
    for (idx, param) in params.iter().enumerate() {
        record.push((2 + idx) as u8);
        append_cstr(&mut record, param);
    }
    record.extend_from_slice(&(body.len() as u16).to_le_bytes());

    let mut out = Vec::with_capacity(3 + record.len() + body.len());
    out.push(OP_DEFINE_FUNCTION2);
    out.extend_from_slice(&(record.len() as u16).to_le_bytes());
    out.extend_from_slice(&record);
    out.extend_from_slice(body);
    out
}

/// Emits an `ActionIf` (`0x9D`) conditional forward/backward branch by `offset` bytes.
pub fn branch_if(offset: i16) -> Vec<u8> {
    let mut out = Vec::with_capacity(5);
    out.push(OP_IF);
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&offset.to_le_bytes());
    out
}

/// Emits an `ActionJump` (`0x99`) unconditional forward/backward branch by `offset` bytes.
pub fn jump(offset: i16) -> Vec<u8> {
    let mut out = Vec::with_capacity(5);
    out.push(OP_JUMP);
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&offset.to_le_bytes());
    out
}

/// Concatenates action bytecode chunks.
pub fn join(pieces: &[Vec<u8>]) -> Vec<u8> {
    let total = pieces.iter().map(Vec::len).sum();
    let mut out = Vec::with_capacity(total);
    for piece in pieces {
        out.extend_from_slice(piece);
    }
    out
}

/// Emits statements `function(argument);` in order.
pub fn statements(calls: &[Call]) -> Vec<u8> {
    let mut out = Vec::new();
    for call in calls {
        out.extend_from_slice(&push(&[
            Value::text(call.argument.clone()),
            Value::Integer(1),
            Value::text(call.function.clone()),
        ]));
        out.push(Op::CallFunction as u8);
        out.push(Op::Pop as u8);
    }
    out
}

/// Inserts `code` immediately after the first statement matching `after`.
pub fn insert_after(movie: &[u8], after: &Call, code: &[u8]) -> Option<Vec<u8>> {
    insert(movie, Anchor::After(after), code)
}

/// Inserts `code` immediately before the first member assignment matching `before`.
pub fn insert_before(movie: &[u8], before: &MemberSet, code: &[u8]) -> Option<Vec<u8>> {
    insert(movie, Anchor::Before(before), code)
}

/// The maps' `SharedLibrary.MapNoteIcon.Update` sets its tooltip and position, then tries
/// `this.m_mcMapNoteImage = this.AddChild(icon)` whenever the image is missing. A type-zero waypoint has a label
/// but no image (`CCWayPoint::Load` 0x007C4520 skips the Icon lookup). Skip just that assignment for the empty
/// symbol, otherwise the movie asks for an impossible attachment on every update. Named symbols still go through
/// the movie's AddChild, including any invalid ones. Leave other versions of the method alone.
pub fn skip_empty_map_note_image(movie: &[u8]) -> Option<Vec<u8>> {
    let place = find_anchor(movie, Anchor::MapNoteImage)?;
    let skip = i16::try_from(place.runs.first()?.1 - place.at).ok()?;
    // The last statement uses register 8 for the symbol. Branch to the end of Update if it is exactly "".
    let mut guard = push(&[Value::Register(8), Value::text("")]);
    guard.extend_from_slice(&[0x66, OP_IF, 2, 0]); // StrictEquals, If with a signed 16-bit offset
    guard.extend_from_slice(&skip.to_le_bytes());
    insert_at(movie, place, &guard)
}

/// Prevents `radialquickbar.gfx`'s leftover `_root.Background_mc_init` (`Behaviour.ScaleToScreen`) from leaking
/// down `MovieClip.prototype.GetInitFunction` into `SimpleFloatingTooltip_mc.Background_mc` and
/// `FloatingTooltip_mc.Background_mc`, which otherwise stretches tooltip backgrounds vertically at resolutions
/// taller than 720p while leaving `Text_mc` unscaled (pushing label text to the bottom of the box).
pub fn guard_floating_tooltip_background_init(movie: &[u8]) -> Option<Vec<u8>> {
    // SharedLibrary.FloatingTooltip.prototype.Background_mc_init = function() {};
    let code = join(&[
        push(&[Value::text("SharedLibrary")]),
        do_op(Op::GetVariable),
        push(&[Value::text("FloatingTooltip")]),
        do_op(Op::GetMember),
        push(&[Value::text("prototype")]),
        do_op(Op::GetMember),
        push(&[Value::text("Background_mc_init")]),
        function(&[]),
        do_op(Op::SetMember),
    ]);
    append_do_action(movie, &code)
}

/// Replaces `SharedLibrary.SimplePortrait`'s `"overlay"` blendMode constant with `"normal"` in `chargen.gfx`
/// and `gp_chargen.gfx` (#653).
///
/// BioWare's `SimplePortrait.UpdatePortraitPicture` sets `PortraitPicture_mc.blendMode = "overlay"`. In
/// `DAOrigins.exe`, `Eclipse::ScaleformRenderer::ApplyBlendMode` (0x00A1FC20, table at 0x00C1C840) maps
/// `Blend_Overlay` (13) to `(ADD, SRCALPHA, INVSRCALPHA)` — identical to `Blend_Normal` (1). Ruffle implements
/// Flash 8's Overlay shader blend mode instead, causing `PortraitBg_mc` to wash through and darken or tint the
/// hero's face on character creation's Appearance/Name and Review screens.
///
/// Rewrites the `ConstantPool` (`0x88`) entry in the `DoInitAction` defining `SimplePortrait` in place; all
/// pool indices and relative branch offsets stay unchanged. Returns `None` if the movie does not contain an
/// unpatched `SimplePortrait` `"overlay"` entry (idempotent).
pub fn fix_simple_portrait_blend_mode(movie: &[u8]) -> Option<Vec<u8>> {
    let mut reader = Reader::new(movie);
    let mut at = first_tag(&mut reader)?;
    while at < movie.len() {
        let tag_start = at;
        let tag = read_tag(&mut reader, at);
        if !reader.good || tag.length > movie.len().saturating_sub(tag.body) || tag.code == TAG_END {
            break;
        }
        let tag_end = tag.body + tag.length;
        at = tag_end;
        if tag.code != TAG_DO_INIT_ACTION || tag.length < 5 {
            continue;
        }
        let action_at = tag.body + 2;
        let action = read_action(&mut reader, action_at);
        if !reader.good || action.code != OP_CONSTANT_POOL || action.next > tag_end || action.body + 2 > action.next {
            continue;
        }
        let count = usize::from(reader.u16(action.body));
        let mut cursor = action.body + 2;
        let mut entries = Vec::with_capacity(count);
        for _ in 0..count {
            entries.push(reader.text(&mut cursor, action.next));
        }
        if !reader.good || cursor != action.next {
            continue;
        }
        let is_simple_portrait = entries.contains(&"SimplePortrait")
            && entries.contains(&"PortraitPicture_mc")
            && entries.contains(&"blendMode");
        if !is_simple_portrait {
            continue;
        }
        let overlay_idx = entries.iter().position(|&s| s == "overlay")?;

        let mut pool_body = Vec::with_capacity(action.next - action.body);
        pool_body.extend_from_slice(&(count as u16).to_le_bytes());
        for (idx, &entry) in entries.iter().enumerate() {
            let text = if idx == overlay_idx { "normal" } else { entry };
            pool_body.extend_from_slice(text.as_bytes());
            pool_body.push(0);
        }
        let pool_len = u16::try_from(pool_body.len()).ok()?;

        let mut new_tag_body = Vec::with_capacity(tag.length);
        new_tag_body.extend_from_slice(&movie[tag.body..tag.body + 2]);
        new_tag_body.push(OP_CONSTANT_POOL);
        new_tag_body.extend_from_slice(&pool_len.to_le_bytes());
        new_tag_body.extend_from_slice(&pool_body);
        new_tag_body.extend_from_slice(&movie[action.next..tag_end]);

        let mut new_tag = Vec::with_capacity(6 + new_tag_body.len());
        new_tag.extend_from_slice(&((TAG_DO_INIT_ACTION << 6) | 0x3F).to_le_bytes());
        new_tag.extend_from_slice(&(new_tag_body.len() as u32).to_le_bytes());
        new_tag.extend_from_slice(&new_tag_body);

        let old_tag_len = tag_end - tag_start;
        let header_len = reader.u32(4);
        let new_len = header_len
            .checked_add(new_tag.len() as u32)?
            .checked_sub(old_tag_len as u32)?;
        let mut out = movie.to_vec();
        out.splice(tag_start..tag_end, new_tag);
        out[4..8].copy_from_slice(&new_len.to_le_bytes());
        return Some(out);
    }
    None
}

/// Disables `SharedLibrary.OptimizedList`'s Xbox 360 staggered-list throttle (`StaggerInitialLoad = true` in
/// `gp_inventory.gfx`), which otherwise spawns one visible row every two Flash frames (~0.6 s of empty list pop-in
/// and 20 frames of continuous stage re-renders). Installing a read-only `false` accessor on
/// `SharedLibrary.OptimizedList.prototype` routes straight into BioWare's own `DoFullSync` path without depending on
/// bytecode offsets.
pub fn disable_stagger_initial_load(movie: &[u8]) -> Option<Vec<u8>> {
    // SharedLibrary.OptimizedList.prototype.addProperty("StaggerInitialLoad", function() { return false; }, function() {});
    let getter = function(&join(&[push(&[Value::Bool(false)]), do_op(Op::Return)]));
    let setter = function(&[]);
    let code = join(&[
        setter,
        getter,
        push(&[Value::text("StaggerInitialLoad"), Value::Integer(3)]),
        push(&[Value::text("SharedLibrary")]),
        do_op(Op::GetVariable),
        push(&[Value::text("OptimizedList")]),
        do_op(Op::GetMember),
        push(&[Value::text("prototype")]),
        do_op(Op::GetMember),
        push(&[Value::text("addProperty")]),
        do_op(Op::CallMethod),
        do_op(Op::Pop),
    ]);
    append_do_action(movie, &code)
}

/// Shifts `icon7` (Plot) and `icon8` (Junk) directly into their final slots inside `gp_inventory.gfx`'s
/// `ItemCategories_mc` timeline when Ferelden on the Couch hides `icon6` and uses a delayed `m_nGPFrames == 30`
/// `onEnterFrame` timer to snap them left after the menu finishes opening.
///
/// Rewrites every `PlaceObject2` translation for `icon7` and `icon8` inside `ItemCategories_mc` in place so they pop
/// in directly at their final slots from Frame 1, and deletes the redundant `onEnterFrame` timer right after
/// `ItemCategories_mc_init` runs. A no-op on untouched vanilla movies (no `m_nGPJunkX`).
pub fn fix_gp_inventory_category_icons(movie: &[u8]) -> Option<Vec<u8>> {
    if !movie.windows(b"m_nGPJunkX".len()).any(|w| w == b"m_nGPJunkX") {
        return None;
    }
    let mut reader = Reader::new(movie);
    let mut at = first_tag(&mut reader)?;
    let mut sprite_id = None;
    let mut sprites: Vec<(u16, usize, usize)> = Vec::new();
    while at < movie.len() {
        let tag = read_tag(&mut reader, at);
        if !reader.good || tag.length > movie.len().saturating_sub(tag.body) || tag.code == TAG_END {
            break;
        }
        at = tag.body + tag.length;
        match tag.code {
            TAG_DEFINE_SPRITE if tag.length >= 4 => {
                sprites.push((reader.u16(tag.body), tag.body + 4, tag.body + tag.length));
            }
            TAG_PLACE_OBJECT2 if sprite_id.is_none() && tag.length >= 3 => {
                let placed = read_placed(&mut reader, tag);
                if reader.good && placed.name == "ItemCategories_mc" {
                    sprite_id = placed.character;
                }
                reader.good = true;
            }
            TAG_PLACE_OBJECT3 if sprite_id.is_none() && tag.length >= 4 => {
                let placed = read_placed3(&mut reader, tag);
                if reader.good && placed.name == "ItemCategories_mc" {
                    sprite_id = placed.character;
                }
                reader.good = true;
            }
            _ => {}
        }
    }
    let sprite_id = sprite_id.or_else(|| find_instance(movie, "ItemCategories_mc").map(|i| i.character))?;
    let (_, start, end) = sprites.into_iter().find(|&(id, _, _)| id == sprite_id)?;

    let mut icon6: Option<(i32, i32)> = None;
    let mut icon7: Option<(u16, i32, i32)> = None;
    let mut icon8: Option<(u16, i32, i32)> = None;
    let mut updates: Vec<(u16, Field, Field, i32, i32)> = Vec::new();
    let mut pos = start;
    while pos < end {
        let tag = read_tag(&mut reader, pos);
        if !reader.good || tag.length > end.saturating_sub(tag.body) || tag.code == TAG_END {
            break;
        }
        pos = tag.body + tag.length;
        if tag.code != TAG_PLACE_OBJECT2 || tag.length < 3 {
            continue;
        }
        let placed = read_placed(&mut reader, tag);
        if !reader.good {
            reader.good = true;
            continue;
        }
        match placed.name {
            "icon6" if icon6.is_none() => icon6 = Some((placed.x, placed.y)),
            "icon7" if icon7.is_none() => icon7 = Some((placed.depth, placed.x, placed.y)),
            "icon8" if icon8.is_none() => icon8 = Some((placed.depth, placed.x, placed.y)),
            _ => {}
        }
        if let Some((fx, fy)) = placed.place {
            updates.push((placed.depth, fx, fy, placed.x, placed.y));
        }
    }

    let (x6, y6) = icon6?;
    let (d7, x7, y7) = icon7?;
    let (d8, x8, y8) = icon8?;
    let (dx7, dy7) = (x6 - x7, y6 - y7);
    let (dx8, dy8) = (x7 - x8, y7 - y8);

    let mut out = movie.to_vec();
    for (depth, fx, fy, x, y) in updates {
        let (dx, dy) = if depth == d7 {
            (dx7, dy7)
        } else if depth == d8 {
            (dx8, dy8)
        } else {
            continue;
        };
        let (nx, ny) = (x + dx, y + dy);
        if bits_for(nx).max(bits_for(ny)) > fx.count {
            return None;
        }
        write_field(&mut out, fx, nx);
        write_field(&mut out, fy, ny);
    }

    // Wrap `Inventory.SetupInitFunctions` -> `_root.ItemCategories_mc_init` to delete FotC's delayed
    // `onEnterFrame` handler so it does not re-shift `icon8` on top of `icon7` at frame 30.
    let init_wrapper = function(&join(&[
        // _root.__daoOrigCatInit.call(this);
        push(&[Value::Register(1), Value::Integer(1), Value::text("_root")]),
        do_op(Op::GetVariable),
        push(&[Value::text("__daoOrigCatInit")]),
        do_op(Op::GetMember),
        push(&[Value::text("call")]),
        do_op(Op::CallMethod),
        do_op(Op::Pop),
        // delete this.onEnterFrame;
        push(&[Value::Register(1), Value::text("onEnterFrame")]),
        do_op(Op::Delete),
        do_op(Op::Pop),
    ]));
    let setup_wrapper = function(&join(&[
        // Inventory.__daoOrigSetup();
        push(&[Value::Integer(0), Value::text("Inventory")]),
        do_op(Op::GetVariable),
        push(&[Value::text("__daoOrigSetup")]),
        do_op(Op::CallMethod),
        do_op(Op::Pop),
        // _root.__daoOrigCatInit = _root.ItemCategories_mc_init;
        push(&[Value::text("_root")]),
        do_op(Op::GetVariable),
        push(&[Value::text("__daoOrigCatInit"), Value::text("_root")]),
        do_op(Op::GetVariable),
        push(&[Value::text("ItemCategories_mc_init")]),
        do_op(Op::GetMember),
        do_op(Op::SetMember),
        // _root.ItemCategories_mc_init = init_wrapper;
        push(&[Value::text("_root")]),
        do_op(Op::GetVariable),
        push(&[Value::text("ItemCategories_mc_init")]),
        init_wrapper,
        do_op(Op::SetMember),
    ]));
    let code = join(&[
        // Inventory.__daoOrigSetup = Inventory.SetupInitFunctions;
        push(&[Value::text("Inventory")]),
        do_op(Op::GetVariable),
        push(&[Value::text("__daoOrigSetup"), Value::text("Inventory")]),
        do_op(Op::GetVariable),
        push(&[Value::text("SetupInitFunctions")]),
        do_op(Op::GetMember),
        do_op(Op::SetMember),
        // Inventory.SetupInitFunctions = setup_wrapper;
        push(&[Value::text("Inventory")]),
        do_op(Op::GetVariable),
        push(&[Value::text("SetupInitFunctions")]),
        setup_wrapper,
        do_op(Op::SetMember),
    ]);
    append_do_action(&out, &code)
}

/// Replaces `BookAbilityIcon`'s 75%-alpha black `Unavailable_mc` overlay with an equivalent 25% RGB `ColorTransform`
/// (`ra/ga/ba = 25`) on `AbilityIconImage_mc`.
///
/// Because `gp_abilities.gfx` fades `ScrollingAbilities_mc` (23 frames) and `AbilityChain` (10 frames) from alpha 0
/// to 100%, a child black overlay at alpha 0.75 composites as `t * (1 - 0.75 * t)` — starting almost as bright as
/// learned icons during early fade-in, peaking around frame 15, and visibly darkening as the screen finishes appearing.
/// Multiplying `AbilityIconImage_mc`'s RGB channels by 25% produces `0.25 * t` monotonically on every frame with the
/// exact same final appearance at 100% alpha.
pub fn dim_book_ability_icons_via_color_transform(movie: &[u8]) -> Option<Vec<u8>> {
    if !movie.windows(b"BookAbilityIcon".len()).any(|w| w == b"BookAbilityIcon")
        || !movie.windows(b"Unavailable_mc".len()).any(|w| w == b"Unavailable_mc")
    {
        return None;
    }
    let set_rgb_scale = |scale: i32| -> Vec<u8> {
        join(&[
            // {ra: scale, ga: scale, ba: scale, aa: 100}
            push(&[
                Value::text("ra"),
                Value::Integer(scale),
                Value::text("ga"),
                Value::Integer(scale),
                Value::text("ba"),
                Value::Integer(scale),
                Value::text("aa"),
                Value::Integer(100),
                Value::Integer(4),
            ]),
            do_op(Op::InitObject),
            // new Color(this.AbilityIconImage_mc).setTransform(...)
            push(&[
                Value::Integer(1),
                Value::Register(1),
                Value::text("AbilityIconImage_mc"),
            ]),
            do_op(Op::GetMember),
            push(&[Value::Integer(1), Value::text("Color")]),
            do_op(Op::NewObject),
            push(&[Value::text("setTransform")]),
            do_op(Op::CallMethod),
            do_op(Op::Pop),
        ])
    };
    let dim_branch = set_rgb_scale(25);
    let full_branch = set_rgb_scale(100);
    let jump_over_full = jump(i16::try_from(full_branch.len()).expect("AS2 jump fits"));
    let branch_to_full = branch_if(i16::try_from(dim_branch.len() + jump_over_full.len()).expect("AS2 branch fits"));

    let update_inner = join(&[
        // Push `this.Unavailable_mc._visible == true`
        push(&[Value::Register(1), Value::text("Unavailable_mc")]),
        do_op(Op::GetMember),
        push(&[Value::text("_visible")]),
        do_op(Op::GetMember),
        push(&[Value::Bool(true)]),
        do_op(Op::Equals2),
        // Hide `this.Unavailable_mc` unconditionally (keeping the dim bool on the stack underneath).
        push(&[Value::Register(1), Value::text("Unavailable_mc")]),
        do_op(Op::GetMember),
        push(&[Value::text("_visible"), Value::Bool(false)]),
        do_op(Op::SetMember),
        // if (!dim) goto full_branch;
        do_op(Op::Not),
        branch_to_full,
        dim_branch,
        jump_over_full,
        full_branch,
    ]);
    let skip_if_missing_unavail = branch_if(i16::try_from(update_inner.len()).expect("AS2 branch fits"));
    let check_unavail = join(&[
        push(&[Value::Register(1), Value::text("Unavailable_mc")]),
        do_op(Op::GetMember),
        do_op(Op::Not),
        skip_if_missing_unavail,
        update_inner,
    ]);
    let skip_if_missing_img = branch_if(i16::try_from(check_unavail.len()).expect("AS2 branch fits"));

    let wrapper = function_with_params(
        &["bInit"],
        &join(&[
            // this.__daoOrigUpdateState(bInit);
            push(&[
                Value::Register(2),
                Value::Integer(1),
                Value::Register(1),
                Value::text("__daoOrigUpdateState"),
            ]),
            do_op(Op::CallMethod),
            do_op(Op::Pop),
            // if (this.AbilityIconImage_mc && this.Unavailable_mc) { ... }
            push(&[Value::Register(1), Value::text("AbilityIconImage_mc")]),
            do_op(Op::GetMember),
            do_op(Op::Not),
            skip_if_missing_img,
            check_unavail,
        ]),
    );
    let proto = join(&[
        push(&[Value::text("SharedLibrary")]),
        do_op(Op::GetVariable),
        push(&[Value::text("BookAbilityIcon")]),
        do_op(Op::GetMember),
        push(&[Value::text("prototype")]),
        do_op(Op::GetMember),
    ]);
    let code = join(&[
        // proto.__daoOrigUpdateState = proto.UpdateState;
        proto.clone(),
        push(&[Value::text("__daoOrigUpdateState")]),
        proto.clone(),
        push(&[Value::text("UpdateState")]),
        do_op(Op::GetMember),
        do_op(Op::SetMember),
        // proto.UpdateState = wrapper;
        proto,
        push(&[Value::text("UpdateState")]),
        wrapper,
        do_op(Op::SetMember),
    ]);
    append_do_action(movie, &code)
}

/// Guards `GUI.Element.prototype.Initialize` so each clip instance runs it at most once.
///
/// BioWare's `SceneManager.EndCurrentScene()` does not clear `SceneManager.sm_ElementsWaitingForInit`. When a movie
/// jumps off Frame 1 during `StartSceneFromGame()` into a scene that reuses a clip instance name (such as
/// `gp_saveload.gfx` jumping from Frame 1 `Save` to Frame 40 `Load`, both placing `ScrollingSaveList_mc/Scrollable_mc`
/// at the same target path), Frame 1's removed clip reference in `sm_ElementsWaitingForInit` re-resolves by path to
/// Frame 40's new clip, running `Initialize()` twice on the same `OptimizedList` instance. That orphans the first pool
/// of `SaveFile` children with a selected entry still live, causing `Unselect()` to infinitely ping-pong in
/// `SelectableItemContainer.SelectionChanged` and abort `DoFullSync` mid-loop whenever the list exceeds one viewport
/// (`>= 18` saves).
pub fn guard_element_double_init(movie: &[u8]) -> Option<Vec<u8>> {
    let if_skip = |bytes: usize| -> Vec<u8> {
        let delta = i16::try_from(bytes).expect("branch offset fits i16");
        let [lo, hi] = delta.to_le_bytes();
        vec![OP_IF, 2, 0, lo, hi]
    };
    let proto = join(&[
        push(&[Value::text("GUI")]),
        do_op(Op::GetVariable),
        push(&[Value::text("Element")]),
        do_op(Op::GetMember),
        push(&[Value::text("prototype")]),
        do_op(Op::GetMember),
    ]);
    let return_early = join(&[push(&[Value::Undefined]), do_op(Op::Return)]);
    let wrapper_body = join(&[
        push(&[Value::Register(1), Value::text("__daoInitDone")]),
        do_op(Op::GetMember),
        do_op(Op::Not),
        if_skip(return_early.len()),
        return_early,
        push(&[Value::Register(1), Value::text("__daoInitDone"), Value::Bool(true)]),
        do_op(Op::SetMember),
        push(&[Value::Integer(0), Value::Register(1), Value::text("__daoOrigInit")]),
        do_op(Op::CallMethod),
        do_op(Op::Return),
    ]);
    let install = join(&[
        proto.clone(),
        push(&[Value::text("__daoOrigInit")]),
        proto.clone(),
        push(&[Value::text("Initialize")]),
        do_op(Op::GetMember),
        do_op(Op::SetMember),
        proto.clone(),
        push(&[Value::text("Initialize")]),
        function(&wrapper_body),
        do_op(Op::SetMember),
    ]);
    let check_has_init = join(&[
        proto.clone(),
        push(&[Value::text("Initialize")]),
        do_op(Op::GetMember),
        do_op(Op::Not),
        if_skip(install.len()),
        install,
    ]);
    let code = join(&[
        proto,
        push(&[Value::text("__daoOrigInit")]),
        do_op(Op::GetMember),
        if_skip(check_has_init.len()),
        check_has_init,
    ]);
    append_do_action(movie, &code)
}

/// Attaches the library's exported `PauseIndicator` banner as `_root.PauseIndicator_mc` when `gp_floatylayer.gfx`
/// starts its scene, wired to `Client.Paused` / `Client.UserPaused` with TLK `371225` (`"Paused"`).
///
/// Vanilla Xbox 360 / PS3 had no tactical pause toggle button (only the radial wheel paused gameplay), so
/// `gp_floatylayer.gfx` keeps the `PauseIndicator` sprite in its library (`intro`/`outro` labels and `Text_mc`)
/// without placing it on stage. Attaching it inside `FloatyLayer.StartScene` (after `ExternalCommands.GPOwns`
/// has been neutralized) gives controller tactical pause (D-Pad Up) the native Dragon Age pause banner while
/// keeping it hidden during non-user pauses such as the radial wheel (`Client.UserPaused == 0`).
pub fn attach_console_pause_indicator(movie: &[u8]) -> Option<Vec<u8>> {
    const LOC_PAUSED_TLK: i32 = 371_225;
    let if_skip = |bytes: usize| -> Vec<u8> {
        let delta = i16::try_from(bytes).expect("branch offset fits i16");
        let [lo, hi] = delta.to_le_bytes();
        vec![OP_IF, 2, 0, lo, hi]
    };
    let jump_skip = |bytes: usize| -> Vec<u8> {
        let delta = i16::try_from(bytes).expect("branch offset fits i16");
        let [lo, hi] = delta.to_le_bytes();
        vec![OP_JUMP, 2, 0, lo, hi]
    };
    let function_one_param = |param_name: &str, body: &[u8]| -> Vec<u8> {
        let mut record = Vec::new();
        append_cstr(&mut record, "");
        record.extend_from_slice(&1u16.to_le_bytes());
        record.push(3); // r1 = this, r2 = param
        record.extend_from_slice(&0x0029u16.to_le_bytes());
        record.push(2); // param in r2
        append_cstr(&mut record, param_name);
        record.extend_from_slice(&(body.len() as u16).to_le_bytes());
        let mut out = Vec::with_capacity(3 + record.len() + body.len());
        out.push(OP_DEFINE_FUNCTION2);
        out.extend_from_slice(&(record.len() as u16).to_le_bytes());
        out.extend_from_slice(&record);
        out.extend_from_slice(body);
        out
    };
    let pause_mc = join(&[
        push(&[Value::text("_root")]),
        do_op(Op::GetVariable),
        push(&[Value::text("PauseIndicator_mc")]),
        do_op(Op::GetMember),
    ]);

    // Callback: function(paused) {
    //   if (!_root.PauseIndicator_mc) return;
    //   if (ExternalCommands.GetValue("Client.UserPaused") == 1) {
    //     if (paused == true) _root.PauseIndicator_mc.gotoAndPlay("intro");
    //     else _root.PauseIndicator_mc.gotoAndPlay("outro");
    //   } else {
    //     _root.PauseIndicator_mc.gotoAndStop(1);
    //   }
    // }
    let play_intro = join(&[
        push(&[Value::text("intro"), Value::Integer(1)]),
        pause_mc.clone(),
        push(&[Value::text("gotoAndPlay")]),
        do_op(Op::CallMethod),
        do_op(Op::Pop),
    ]);
    let play_outro = join(&[
        push(&[Value::text("outro"), Value::Integer(1)]),
        pause_mc.clone(),
        push(&[Value::text("gotoAndPlay")]),
        do_op(Op::CallMethod),
        do_op(Op::Pop),
    ]);
    let stop_hidden = join(&[
        push(&[Value::Integer(1), Value::Integer(1)]),
        pause_mc.clone(),
        push(&[Value::text("gotoAndStop")]),
        do_op(Op::CallMethod),
        do_op(Op::Pop),
    ]);
    let intro_then_jump = join(&[play_intro, jump_skip(play_outro.len())]);
    let user_paused_branch = join(&[
        push(&[Value::Register(2), Value::Bool(true)]),
        do_op(Op::Equals2),
        do_op(Op::Not),
        if_skip(intro_then_jump.len()),
        intro_then_jump,
        play_outro,
    ]);
    let user_paused_then_jump = join(&[user_paused_branch, jump_skip(stop_hidden.len())]);
    let return_undef = join(&[push(&[Value::Undefined]), do_op(Op::Return)]);
    let observer_body = join(&[
        pause_mc.clone(),
        if_skip(return_undef.len()),
        return_undef,
        push(&[
            Value::text("Client.UserPaused"),
            Value::Integer(1),
            Value::text("ExternalCommands"),
        ]),
        do_op(Op::GetVariable),
        push(&[Value::text("GetValue")]),
        do_op(Op::CallMethod),
        push(&[Value::Integer(1)]),
        do_op(Op::Equals2),
        do_op(Op::Not),
        if_skip(user_paused_then_jump.len()),
        user_paused_then_jump,
        stop_hidden,
    ]);

    let text_init = function(&join(&[
        // ExternalCommands.GetTlkString(strRef, defaultText): push right-to-left (defaultText, strRef, 2).
        push(&[
            Value::text(""),
            Value::Integer(LOC_PAUSED_TLK),
            Value::Integer(2),
            Value::text("ExternalCommands"),
        ]),
        do_op(Op::GetVariable),
        push(&[Value::text("GetTlkString")]),
        do_op(Op::CallMethod),
        push(&[Value::Integer(1), Value::Register(1), Value::text("SetText")]),
        do_op(Op::CallMethod),
        do_op(Op::Pop),
    ]));

    let aligned_layout = join(&[
        push(&[Value::text("Behaviour")]),
        do_op(Op::GetVariable),
        push(&[Value::text("AlignedLayout")]),
        do_op(Op::GetMember),
    ]);
    let pause_init = function(&join(&[
        aligned_layout.clone(),
        push(&[Value::Integer(1), Value::Register(1), Value::text("AddBehaviour")]),
        do_op(Op::CallMethod),
        do_op(Op::Pop),
        push(&[Value::Register(1), Value::text("VAlign")]),
        aligned_layout.clone(),
        push(&[Value::text("ALIGN_TOP")]),
        do_op(Op::GetMember),
        do_op(Op::SetMember),
        push(&[Value::Register(1), Value::text("HAlign")]),
        aligned_layout,
        push(&[Value::text("ALIGN_CENTRE")]),
        do_op(Op::GetMember),
        do_op(Op::SetMember),
        push(&[Value::Register(1), Value::Integer(1), Value::text("MovieUtils")]),
        do_op(Op::GetVariable),
        push(&[Value::text("DisableHitTest")]),
        do_op(Op::CallMethod),
        do_op(Op::Pop),
        push(&[Value::Register(1), Value::text("Text_mc_init")]),
        text_init,
        do_op(Op::SetMember),
        // TokenManager.AddTokenObserverFunc(objectName, tokenPath, callback):
        // push right-to-left (callback, tokenPath, objectName, 3).
        function_one_param("a_bPaused", &observer_body),
        push(&[
            Value::text("Client.Paused"),
            Value::text("PauseIndicator_mc"),
            Value::Integer(3),
            Value::text("TokenManager"),
        ]),
        do_op(Op::GetVariable),
        push(&[Value::text("AddTokenObserverFunc")]),
        do_op(Op::CallMethod),
        do_op(Op::Pop),
    ]));

    let position_pause = join(&[
        pause_mc.clone(),
        push(&[Value::text("_x"), Value::text("_root")]),
        do_op(Op::GetVariable),
        push(&[Value::text("OriginalStageWidth")]),
        do_op(Op::GetMember),
        push(&[Value::Integer(2)]),
        do_op(Op::Divide),
        do_op(Op::SetMember),
        pause_mc.clone(),
        push(&[Value::text("_y"), Value::Integer(75)]),
        do_op(Op::SetMember),
        push(&[Value::Integer(1), Value::Integer(1)]),
        pause_mc.clone(),
        push(&[Value::text("gotoAndStop")]),
        do_op(Op::CallMethod),
        do_op(Op::Pop),
    ]);
    let attach_block = join(&[
        push(&[Value::text("_root")]),
        do_op(Op::GetVariable),
        push(&[Value::text("PauseIndicator_mc_init")]),
        pause_init,
        do_op(Op::SetMember),
        // MovieUtils.CreateMovie(_root, "PauseIndicator", "PauseIndicator_mc"): right-to-left (name, symbol, parent, 3).
        push(&[
            Value::text("PauseIndicator_mc"),
            Value::text("PauseIndicator"),
            Value::text("_root"),
        ]),
        do_op(Op::GetVariable),
        push(&[Value::Integer(3), Value::text("MovieUtils")]),
        do_op(Op::GetVariable),
        push(&[Value::text("CreateMovie")]),
        do_op(Op::CallMethod),
        do_op(Op::Pop),
        pause_mc.clone(),
        do_op(Op::Not),
        if_skip(position_pause.len()),
        position_pause,
    ]);

    let start_wrapper = function(&join(&[
        push(&[Value::Integer(0), Value::text("FloatyLayer")]),
        do_op(Op::GetVariable),
        push(&[Value::text("__daoOrigStartScene")]),
        do_op(Op::CallMethod),
        do_op(Op::Pop),
        pause_mc,
        if_skip(attach_block.len()),
        attach_block,
    ]));

    let floaty_layer = join(&[push(&[Value::text("FloatyLayer")]), do_op(Op::GetVariable)]);
    let install = join(&[
        floaty_layer.clone(),
        push(&[Value::text("__daoOrigStartScene")]),
        floaty_layer.clone(),
        push(&[Value::text("StartScene")]),
        do_op(Op::GetMember),
        do_op(Op::SetMember),
        floaty_layer.clone(),
        push(&[Value::text("StartScene")]),
        start_wrapper,
        do_op(Op::SetMember),
    ]);
    let check_has_start = join(&[
        floaty_layer.clone(),
        push(&[Value::text("StartScene")]),
        do_op(Op::GetMember),
        do_op(Op::Not),
        if_skip(install.len()),
        install,
    ]);
    let code = join(&[
        floaty_layer,
        push(&[Value::text("__daoOrigStartScene")]),
        do_op(Op::GetMember),
        if_skip(check_has_start.len()),
        check_has_start,
    ]);
    append_do_action(movie, &code)
}

/// Appends a standalone `DoAction` tag on the main timeline's first frame, right before `ShowFrame`.
pub fn append_do_action(movie: &[u8], actions: &[u8]) -> Option<Vec<u8>> {
    let mut reader = Reader::new(movie);
    let mut at = first_tag(&mut reader)?;
    while at < movie.len() {
        let tag = read_tag(&mut reader, at);
        if !reader.good || tag.length > movie.len().saturating_sub(tag.body) || tag.code == TAG_END {
            return None;
        }
        if tag.code == TAG_SHOW_FRAME {
            break;
        }
        at = tag.body + tag.length;
    }
    if at >= movie.len() {
        return None;
    }
    let mut body = actions.to_vec();
    if body.last() != Some(&0) {
        body.push(0);
    }
    let mut tag = Vec::with_capacity(6 + body.len());
    tag.extend_from_slice(&((TAG_DO_ACTION << 6) | 0x3F).to_le_bytes());
    tag.extend_from_slice(&(body.len() as u32).to_le_bytes());
    tag.extend_from_slice(&body);

    let header_len = reader.u32(4);
    let new_len = header_len.checked_add(tag.len() as u32)?;
    let mut out = movie.to_vec();
    out.splice(at..at, tag);
    out[4..8].copy_from_slice(&new_len.to_le_bytes());
    Some(out)
}

fn sprite_definitions(movie: &[u8]) -> impl Iterator<Item = (u16, Tag)> + '_ {
    let mut reader = Reader::new(movie);
    let mut at = first_tag(&mut reader).unwrap_or(movie.len());
    std::iter::from_fn(move || {
        while at < movie.len() {
            let tag = read_tag(&mut reader, at);
            if !reader.good || tag.length > movie.len().saturating_sub(tag.body) || tag.code == TAG_END {
                return None;
            }
            at = tag.body + tag.length;
            if tag.code == TAG_DEFINE_SPRITE && tag.length >= 4 {
                return Some((reader.u16(tag.body), tag));
            }
        }
        None
    })
}

/// Lists all placed character instances in `sprite`.
pub fn instances_of(movie: &[u8], sprite: u16) -> Vec<Instance> {
    sprite_definitions(movie)
        .find(|&(id, _)| id == sprite)
        .map_or_else(Vec::new, |(_, tag)| sprite_instances(movie, tag, sprite))
}

fn find_placement(movie: &[u8], matches: impl Fn(&Instance) -> bool) -> Option<Instance> {
    // As in instances_of, only the first definition of each ID supplies placements.
    let mut seen = HashSet::new();
    sprite_definitions(movie)
        .filter(|&(sprite, _)| seen.insert(sprite))
        .flat_map(|(sprite, tag)| sprite_instances(movie, tag, sprite))
        .find(matches)
}

/// Finds the first named instance in any sprite of `movie`.
pub fn find_instance(movie: &[u8], name: &str) -> Option<Instance> {
    if name.is_empty() {
        return None;
    }
    find_placement(movie, |instance| instance.name == name)
}

/// Lists all character placements on the main timeline frame labeled `frame_label`.
pub fn frame_placements(movie: &[u8], frame_label: &str) -> Vec<Instance> {
    if frame_label.is_empty() {
        return Vec::new();
    }
    let mut reader = Reader::new(movie);
    let Some(mut at) = first_tag(&mut reader) else {
        return Vec::new();
    };
    let mut in_frame = false;
    let mut out = Vec::new();
    while at < movie.len() {
        let tag = read_tag(&mut reader, at);
        if !reader.good || tag.length > movie.len().saturating_sub(tag.body) || tag.code == TAG_END {
            break;
        }
        match tag.code {
            TAG_FRAME_LABEL => {
                let mut pos = tag.body;
                let label = reader.text(&mut pos, tag.body + tag.length);
                if reader.good && label == frame_label {
                    in_frame = true;
                }
                reader.good = true;
            }
            TAG_SHOW_FRAME if in_frame => break,
            TAG_PLACE_OBJECT2 if in_frame && tag.length >= 3 => {
                let what = read_placed(&mut reader, tag);
                if reader.good
                    && let Some(character) = what.character
                {
                    out.push(Instance {
                        name: what.name.to_owned(),
                        sprite: 0,
                        character,
                        depth: what.depth,
                        deepest: 0,
                        x: what.x / 20,
                        y: what.y / 20,
                    });
                }
                reader.good = true;
            }
            _ => {}
        }
        at = tag.body + tag.length;
    }
    out
}

/// Finds the first sprite that places `character`.
pub fn sprite_placing(movie: &[u8], character: u16) -> Option<u16> {
    find_placement(movie, |instance| instance.character == character).map(|instance| instance.sprite)
}

/// Finds the character ID exported as `name` in an `ExportAssets` tag.
pub fn exported_character(movie: &[u8], name: &str) -> Option<u16> {
    let mut reader = Reader::new(movie);
    let mut at = first_tag(&mut reader)?;
    while at < movie.len() {
        let tag = read_tag(&mut reader, at);
        if !reader.good || tag.length > movie.len().saturating_sub(tag.body) || tag.code == TAG_END {
            break;
        }
        if tag.code == TAG_EXPORT_ASSETS {
            let end = tag.body + tag.length;
            let count = reader.u16(tag.body) as usize;
            let mut entry = tag.body + 2;
            for _ in 0..count {
                if !reader.good || entry + 2 > end {
                    break;
                }
                let character = reader.u16(entry);
                entry += 2;
                let text = reader.text(&mut entry, end);
                if reader.good && text == name {
                    return Some(character);
                }
            }
            reader.good = true;
        }
        at = tag.body + tag.length;
    }
    None
}

/// Appends an `ExportAssets` tag on the main timeline's first frame exporting existing `character` under `export_name`
/// so ActionScript `attachMovie(export_name, ...)` can instantiate it dynamically.
pub fn export_character(movie: &[u8], character: u16, export_name: &str) -> Option<Vec<u8>> {
    if export_name.is_empty() {
        return None;
    }
    if exported_character(movie, export_name).is_some() {
        return Some(movie.to_vec());
    }
    let mut reader = Reader::new(movie);
    let mut at = first_tag(&mut reader)?;
    while at < movie.len() {
        let tag = read_tag(&mut reader, at);
        if !reader.good || tag.length > movie.len().saturating_sub(tag.body) || tag.code == TAG_END {
            return None;
        }
        if tag.code == TAG_SHOW_FRAME {
            break;
        }
        at = tag.body + tag.length;
    }
    if at >= movie.len() {
        return None;
    }
    let mut body = Vec::with_capacity(5 + export_name.len());
    body.extend_from_slice(&1u16.to_le_bytes());
    body.extend_from_slice(&character.to_le_bytes());
    body.extend_from_slice(export_name.as_bytes());
    body.push(0);

    let mut tag = Vec::with_capacity(6 + body.len());
    if body.len() < 63 {
        let hdr = (TAG_EXPORT_ASSETS << 6) | (body.len() as u16);
        tag.extend_from_slice(&hdr.to_le_bytes());
    } else {
        let hdr = (TAG_EXPORT_ASSETS << 6) | 0x3F;
        tag.extend_from_slice(&hdr.to_le_bytes());
        tag.extend_from_slice(&(body.len() as u32).to_le_bytes());
    }
    tag.extend_from_slice(&body);

    let header_len = reader.u32(4);
    let new_len = header_len.checked_add(tag.len() as u32)?;
    let mut out = movie.to_vec();
    out.splice(at..at, tag);
    out[4..8].copy_from_slice(&new_len.to_le_bytes());
    Some(out)
}

/// Injects a crisp 1px-tall tapered horizontal rule bitmap (`DefineBitsLossless2`) and exports it under `export_name`
/// so Flash HTML `<img src='...'/>` dividers work on movies (like `abilities.gfx`, `levelup.gfx`, `chargen.gfx`) that
/// do not ship `tooltip_linebreak`. Returns `None` if `export_name` is already exported or the SWF is invalid.
pub fn inject_horizontal_rule_export(movie: &[u8], export_name: &str, width: u16, rgb: [u8; 3]) -> Option<Vec<u8>> {
    if width == 0 || export_name.is_empty() || exported_character(movie, export_name).is_some() {
        return None;
    }
    let mut reader = Reader::new(movie);
    let mut at = first_tag(&mut reader)?;
    let mut max_id = 0u16;
    let mut insert_at = None;
    while at < movie.len() {
        let tag = read_tag(&mut reader, at);
        if !reader.good || tag.length > movie.len().saturating_sub(tag.body) || tag.code == TAG_END {
            break;
        }
        if tag.code == TAG_SHOW_FRAME && insert_at.is_none() {
            insert_at = Some(at);
        }
        // Track every character ID defined by standard SWF Define* tags so our synthetic ID never collides.
        if matches!(
            tag.code,
            2 | 6 | 7 | 10 | 11 | 14 | 20 | 21 | 22 | 32 | 33 | 34 | 35 | 36 | 37 | 39 | 46 | 48 | 60 | 75 | 83 | 84
        ) && tag.length >= 2
        {
            max_id = max_id.max(reader.u16(tag.body));
        }
        at = tag.body + tag.length;
    }
    let insert_at = insert_at?;
    let char_id = max_id.checked_add(1)?;

    // Build a 32-bit premultiplied ARGB row (`width` × 1) that holds steady for 75% and tapers smoothly to transparent.
    let w = usize::from(width);
    let mut pixels = Vec::with_capacity(w * 4);
    let fade_start = (w * 3) / 4;
    let fade_len = (w - fade_start).max(1);
    for x in 0..w {
        let alpha = if x < fade_start {
            0xB8u16
        } else {
            let rem = w.saturating_sub(1 + x);
            (0xB8u16 * rem as u16) / fade_len as u16
        };
        let a = alpha as u8;
        let r = ((u16::from(rgb[0]) * alpha) / 255) as u8;
        let g = ((u16::from(rgb[1]) * alpha) / 255) as u8;
        let b = ((u16::from(rgb[2]) * alpha) / 255) as u8;
        pixels.extend_from_slice(&[a, r, g, b]);
    }
    let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    enc.write_all(&pixels).ok()?;
    let compressed = enc.finish().ok()?;

    let mut bmp_body = Vec::with_capacity(7 + compressed.len());
    bmp_body.extend_from_slice(&char_id.to_le_bytes());
    bmp_body.push(5); // 32-bit ARGB
    bmp_body.extend_from_slice(&width.to_le_bytes());
    bmp_body.extend_from_slice(&1u16.to_le_bytes());
    bmp_body.extend_from_slice(&compressed);

    let mut exp_body = Vec::with_capacity(5 + export_name.len());
    exp_body.extend_from_slice(&1u16.to_le_bytes());
    exp_body.extend_from_slice(&char_id.to_le_bytes());
    exp_body.extend_from_slice(export_name.as_bytes());
    exp_body.push(0);

    let mut injected = Vec::with_capacity(bmp_body.len() + exp_body.len() + 16);
    for (code, body) in [
        (TAG_DEFINE_BITS_LOSSLESS2, bmp_body.as_slice()),
        (TAG_EXPORT_ASSETS, exp_body.as_slice()),
    ] {
        if body.len() < 63 {
            let hdr = (code << 6) | (body.len() as u16);
            injected.extend_from_slice(&hdr.to_le_bytes());
        } else {
            let hdr = (code << 6) | 0x3F;
            injected.extend_from_slice(&hdr.to_le_bytes());
            injected.extend_from_slice(&(body.len() as u32).to_le_bytes());
        }
        injected.extend_from_slice(body);
    }

    let header_len = reader.u32(4);
    let new_header_len = header_len.checked_add(injected.len() as u32)?;
    let mut out = movie.to_vec();
    out.splice(insert_at..insert_at, injected);
    out[4..8].copy_from_slice(&new_header_len.to_le_bytes());
    Some(out)
}

/// Wraps `_global.ItemExamine.GetExamineText` (when `__Packages.ItemExamine` is exported) and/or
/// `_global.ItemUtils.SetupEquipableTooltip` (when `__Packages.ItemUtils` is exported) via a Frame-1 `DoAction` so
/// Detailed Stats `Set Bonus` sections appear at the very end of the stats/properties block (after requirements,
/// stats, properties, and runes) instead of inside the item flavor description.
///
/// Reads `<token>.ExamineSetBonus` in `ItemExamine` (14pt, `itemexamine_linebreak`) and `<item.TokenName>.SetBonus`
/// in `ItemUtils.SetupEquipableTooltip` (11pt, `tooltip_linebreak`), trimming trailing `\n` from the base text before
/// appending so section spacing matches ability tooltips.
pub fn append_item_set_bonus_hook(movie: &[u8]) -> Option<Vec<u8>> {
    let has_examine = exported_character(movie, "__Packages.ItemExamine").is_some();
    let has_utils = exported_character(movie, "__Packages.ItemUtils").is_some();
    if !has_examine && !has_utils {
        return None;
    }

    let store_reg = |r: u8| -> Vec<u8> { vec![OP_STORE_REGISTER, 1, 0, r] };
    let global_class = |class_name: &str| -> Vec<u8> {
        join(&[
            push(&[Value::text("_global")]),
            do_op(Op::GetVariable),
            push(&[Value::text(class_name)]),
            do_op(Op::GetMember),
        ])
    };
    let wrap_method = |class_name: &str,
                       method_name: &str,
                       orig_prop: &str,
                       token_member: Option<&str>,
                       field_suffix: &str|
     -> Vec<u8> {
        // Registers: r1 = this (class), r2 = arg (token or item), r3 = text, r4 = bonus.
        let token_expr = match token_member {
            Some(member) => join(&[push(&[Value::Register(2), Value::text(member)]), do_op(Op::GetMember)]),
            None => push(&[Value::Register(2)]),
        };

        // Trim loop body: r3 = r3.substr(0, r3.length - 1);
        let trim_step = join(&[
            push(&[Value::Register(3), Value::text("length")]),
            do_op(Op::GetMember),
            push(&[Value::Integer(1)]),
            do_op(Op::Subtract),
            push(&[
                Value::Integer(0),
                Value::Integer(2),
                Value::Register(3),
                Value::text("substr"),
            ]),
            do_op(Op::CallMethod),
            store_reg(3),
            do_op(Op::Pop),
        ]);
        // Check r3.charAt(r3.length - 1) == "\n"
        let char_check = join(&[
            push(&[Value::Register(3), Value::text("length")]),
            do_op(Op::GetMember),
            push(&[Value::Integer(1)]),
            do_op(Op::Subtract),
            push(&[Value::Integer(1), Value::Register(3), Value::text("charAt")]),
            do_op(Op::CallMethod),
            push(&[Value::text("\n")]),
            do_op(Op::Equals2),
            do_op(Op::Not),
        ]);
        // Check r3.length > 0
        let len_check = join(&[
            push(&[Value::Register(3), Value::text("length")]),
            do_op(Op::GetMember),
            push(&[Value::Integer(0)]),
            do_op(Op::Greater),
            do_op(Op::Not),
        ]);
        // Back-jump covers: len_check + branch_if(5) + char_check + branch_if(5) + trim_step + jump(5)
        let loop_body_after_char = trim_step.len() + 5;
        let loop_body_after_len = char_check.len() + 5 + loop_body_after_char;
        let back_offset = -i16::try_from(len_check.len() + 5 + loop_body_after_len).expect("loop fits i16");
        let trim_loop = join(&[
            len_check,
            branch_if(i16::try_from(loop_body_after_len).expect("branch fits i16")),
            char_check,
            branch_if(i16::try_from(loop_body_after_char).expect("branch fits i16")),
            trim_step,
            jump(back_offset),
        ]);

        let append_block = join(&[
            trim_loop,
            push(&[Value::Register(3), Value::Register(4)]),
            do_op(Op::Add2),
            store_reg(3),
            do_op(Op::Pop),
        ]);

        let fn_body = join(&[
            // r3 = this.<orig_prop>(arg)
            push(&[
                Value::Register(2),
                Value::Integer(1),
                Value::Register(1),
                Value::text(orig_prop),
            ]),
            do_op(Op::CallMethod),
            store_reg(3),
            do_op(Op::Pop),
            // r4 = ExternalCommands.GetValue(<token> + <field_suffix>)
            token_expr,
            push(&[Value::text(field_suffix)]),
            do_op(Op::Add2),
            push(&[Value::Integer(1), Value::text("ExternalCommands")]),
            do_op(Op::GetVariable),
            push(&[Value::text("GetValue")]),
            do_op(Op::CallMethod),
            store_reg(4),
            do_op(Op::Pop),
            // if (r4.length > 0) { trim trailing '\n'; r3 += r4; }
            push(&[Value::Register(4), Value::text("length")]),
            do_op(Op::GetMember),
            push(&[Value::Integer(0)]),
            do_op(Op::Greater),
            do_op(Op::Not),
            branch_if(i16::try_from(append_block.len()).expect("append block fits i16")),
            append_block,
            // return r3
            push(&[Value::Register(3)]),
            do_op(Op::Return),
        ]);

        // Anonymous DefineFunction2 with 1 param (r2), `this` in r1, and 5 total registers (r0..r4).
        let mut record = Vec::new();
        append_cstr(&mut record, "");
        record.extend_from_slice(&1u16.to_le_bytes());
        record.push(5); // register count: r0 reserved, r1=this, r2=arg, r3=text, r4=bonus
        record.extend_from_slice(&0x0029u16.to_le_bytes()); // preload this, suppress arguments/super
        record.push(2);
        append_cstr(&mut record, "arg");
        record.extend_from_slice(&(fn_body.len() as u16).to_le_bytes());
        let mut wrapper_fn = Vec::with_capacity(3 + record.len() + fn_body.len());
        wrapper_fn.push(OP_DEFINE_FUNCTION2);
        wrapper_fn.extend_from_slice(&(record.len() as u16).to_le_bytes());
        wrapper_fn.extend_from_slice(&record);
        wrapper_fn.extend_from_slice(&fn_body);

        let install = join(&[
            // _global.<class>.<orig_prop> = _global.<class>.<method>
            global_class(class_name),
            push(&[Value::text(orig_prop)]),
            global_class(class_name),
            push(&[Value::text(method_name)]),
            do_op(Op::GetMember),
            do_op(Op::SetMember),
            // _global.<class>.<method> = wrapper_fn
            global_class(class_name),
            push(&[Value::text(method_name)]),
            wrapper_fn,
            do_op(Op::SetMember),
        ]);
        let guard_orig = join(&[
            global_class(class_name),
            push(&[Value::text(orig_prop)]),
            do_op(Op::GetMember),
            push(&[Value::Undefined]),
            do_op(Op::Equals2),
            do_op(Op::Not),
            branch_if(i16::try_from(install.len()).expect("install block fits i16")),
            install,
        ]);
        join(&[
            global_class(class_name),
            push(&[Value::Undefined]),
            do_op(Op::Equals2),
            branch_if(i16::try_from(guard_orig.len()).expect("guard block fits i16")),
            guard_orig,
        ])
    };

    let mut pieces = Vec::new();
    if has_examine {
        pieces.push(wrap_method(
            "ItemExamine",
            "GetExamineText",
            "__origGetExamineText",
            None,
            ".ExamineSetBonus",
        ));
    }
    if has_utils {
        pieces.push(wrap_method(
            "ItemUtils",
            "SetupEquipableTooltip",
            "__origSetupEquipableTooltip",
            Some("TokenName"),
            ".SetBonus",
        ));
    }
    append_do_action(movie, &join(&pieces))
}

/// Enables `EditTextFlag::HTML` (`0x0200`) on any `DefineEditText` character placed directly inside the sprite
/// instantiated as `instance_name` (e.g. `Description_mc` in `gp_crafting.gfx` / `crafting.gfx`), so Flash's
/// `Text_mc.SetText` writes `TextField.htmlText` instead of dumping raw HTML tags into plain `TextField.text`.
///
/// Idempotent: returns `Some(copy)` if the instance exists (even when HTML is already enabled), or `None` if
/// `instance_name` is not found or the SWF is invalid.
pub fn enable_edit_text_html(movie: &[u8], instance_name: &str) -> Option<Vec<u8>> {
    let inst = find_instance(movie, instance_name)?;
    let target_ids: HashSet<u16> = instances_of(movie, inst.character)
        .into_iter()
        .map(|child| child.character)
        .collect();
    if target_ids.is_empty() {
        return None;
    }

    let mut out = movie.to_vec();
    let mut reader = Reader::new(movie);
    let mut at = first_tag(&mut reader)?;
    while at < movie.len() {
        let tag = read_tag(&mut reader, at);
        if !reader.good || tag.length > movie.len().saturating_sub(tag.body) || tag.code == TAG_END {
            break;
        }
        if tag.code == TAG_DEFINE_EDIT_TEXT && tag.length >= 5 {
            let cid = reader.u16(tag.body);
            if target_ids.contains(&cid) {
                let rect_start = tag.body + 2;
                let nbits = usize::from(movie[rect_start] >> 3);
                let rect_len = (5 + 4 * nbits).div_ceil(8);
                let flags_off = rect_start + rect_len;
                if flags_off + 2 <= tag.body + tag.length {
                    // SWF DefineEditText flags byte 1, bit 1 (`0x02`, u16 LE `0x0200`) is `HTML`.
                    out[flags_off + 1] |= 0x02;
                }
            }
        }
        at = tag.body + tag.length;
    }
    Some(out)
}

/// Places `placements` on the first frame of `sprite` (before its first `ShowFrame`).
pub fn place_in_sprite(movie: &[u8], sprite: u16, placements: &[Placement]) -> Option<Vec<u8>> {
    let mut reader = Reader::new(movie);
    let tag = sprite_tag(movie, sprite)?;
    let show_frame = first_show_frame(&mut reader, tag)?;

    let mut tags = Vec::new();
    for placement in placements {
        tags.extend_from_slice(&place_tag(placement));
    }
    let header_len = reader.u32(4);
    let new_header_len = header_len.checked_add(tags.len() as u32)?;
    let new_sprite_len = (tag.length as u32).checked_add(tags.len() as u32)?;

    let mut out = movie.to_vec();
    out.splice(show_frame..show_frame, tags);
    out[4..8].copy_from_slice(&new_header_len.to_le_bytes());
    out[tag.long_length..tag.long_length + 4].copy_from_slice(&new_sprite_len.to_le_bytes());
    Some(out)
}

/// Removes the `PlaceObject2` at `depth` from the first frame of `sprite`.
pub fn remove_placed(movie: &[u8], sprite: u16, depth: u16) -> Option<Vec<u8>> {
    let mut reader = Reader::new(movie);
    let clip = sprite_tag(movie, sprite)?;
    let end = clip.body + clip.length;
    let mut at = clip.body + 4;
    while at < end {
        let tag = read_tag(&mut reader, at);
        if !reader.good
            || tag.length > end.saturating_sub(tag.body)
            || tag.code == TAG_END
            || tag.code == TAG_SHOW_FRAME
        {
            break;
        }
        let next = tag.body + tag.length;
        if tag.code == TAG_PLACE_OBJECT2 && tag.length >= 3 && reader.u16(tag.body + 1) == depth {
            let removed = (next - at) as u32;
            let new_header_len = reader.u32(4).checked_sub(removed)?;
            let new_sprite_len = (clip.length as u32).checked_sub(removed)?;
            let mut out = movie.to_vec();
            out.drain(at..next);
            out[4..8].copy_from_slice(&new_header_len.to_le_bytes());
            out[clip.long_length..clip.long_length + 4].copy_from_slice(&new_sprite_len.to_le_bytes());
            return Some(out);
        }
        at = next;
    }
    None
}

/// Removes every main-timeline placement of `instance_name` along with any subsequent property updates (`PlaceObject2`
/// / `PlaceObject3` without a new character) and matching `RemoveObject2` at that depth.
///
/// Returns `None` if `movie` is invalid or `instance_name` is not placed on the main timeline.
pub fn remove_timeline_instance(movie: &[u8], instance_name: &str) -> Option<Vec<u8>> {
    if instance_name.is_empty() {
        return None;
    }
    let mut reader = Reader::new(movie);
    let first = first_tag(&mut reader)?;
    let header_len = reader.u32(4);
    if !reader.good || (header_len as usize) > movie.len() {
        return None;
    }
    let mut out = Vec::with_capacity(movie.len());
    out.extend_from_slice(&movie[..first]);

    let mut tracked_depths: Vec<u16> = Vec::new();
    let mut removed_any = false;
    let mut at = first;
    while at < movie.len() {
        let tag = read_tag(&mut reader, at);
        if !reader.good || tag.length > movie.len().saturating_sub(tag.body) {
            return None;
        }
        let next = tag.body + tag.length;
        if tag.code == TAG_END {
            out.extend_from_slice(&movie[at..]);
            break;
        }
        let mut drop_tag = false;
        match tag.code {
            TAG_PLACE_OBJECT2 if tag.length >= 3 => {
                let placed = read_placed(&mut reader, tag);
                if reader.good {
                    drop_tag = handle_timeline_place(
                        placed.depth,
                        placed.character.is_some(),
                        placed.name,
                        instance_name,
                        &mut tracked_depths,
                    );
                } else {
                    reader.good = true;
                }
            }
            TAG_PLACE_OBJECT3 if tag.length >= 4 => {
                let placed = read_placed3(&mut reader, tag);
                if reader.good {
                    drop_tag = handle_timeline_place(
                        placed.depth,
                        placed.character.is_some(),
                        placed.name,
                        instance_name,
                        &mut tracked_depths,
                    );
                } else {
                    reader.good = true;
                }
            }
            TAG_REMOVE_OBJECT2 if tag.length >= 2 => {
                let depth = reader.u16(tag.body);
                if let Some(pos) = tracked_depths.iter().position(|&d| d == depth) {
                    tracked_depths.swap_remove(pos);
                    drop_tag = true;
                }
            }
            _ => {}
        }
        if drop_tag {
            removed_any = true;
        } else {
            out.extend_from_slice(&movie[at..next]);
        }
        at = next;
    }
    if !removed_any {
        return None;
    }
    let removed = u32::try_from(movie.len() - out.len()).ok()?;
    let new_len = header_len.checked_sub(removed)?;
    out[4..8].copy_from_slice(&new_len.to_le_bytes());
    Some(out)
}

fn handle_timeline_place(
    depth: u16,
    has_character: bool,
    name: &str,
    target: &str,
    tracked_depths: &mut Vec<u16>,
) -> bool {
    if has_character && name == target {
        if !tracked_depths.contains(&depth) {
            tracked_depths.push(depth);
        }
        true
    } else if let Some(pos) = tracked_depths.iter().position(|&d| d == depth) {
        if has_character {
            tracked_depths.swap_remove(pos);
            false
        } else {
            true
        }
    } else {
        false
    }
}

/// Moves the first main-timeline `PlaceObject2` of `character` in place to `(x, y)` pixels.
pub fn move_on_timeline(movie: &[u8], character: u16, x: i32, y: i32) -> Option<Vec<u8>> {
    let mut reader = Reader::new(movie);
    let mut at = first_tag(&mut reader)?;
    while at < movie.len() {
        let tag = read_tag(&mut reader, at);
        if !reader.good || tag.length > movie.len().saturating_sub(tag.body) || tag.code == TAG_END {
            break;
        }
        at = tag.body + tag.length;
        if tag.code != TAG_PLACE_OBJECT2 || tag.length < 3 {
            continue;
        }
        let placed = read_placed(&mut reader, tag);
        if !reader.good || placed.character != Some(character) {
            reader.good = true;
            continue;
        }
        let (fx, fy) = placed.place?;
        let twips_x = x * 20;
        let twips_y = y * 20;
        if bits_for(twips_x).max(bits_for(twips_y)) > fx.count {
            return None;
        }
        let mut out = movie.to_vec();
        write_field(&mut out, fx, twips_x);
        write_field(&mut out, fy, twips_y);
        return Some(out);
    }
    None
}

// ---------------------------------------------------------------------------
// Internal binary readers/writers
// ---------------------------------------------------------------------------

struct Reader<'a> {
    data: &'a [u8],
    good: bool,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, good: true }
    }

    fn read_le(&mut self, at: usize, width: usize) -> u32 {
        let Some(slice) = self.data.get(at..at.saturating_add(width)) else {
            self.good = false;
            return 0;
        };
        let mut value = 0u32;
        for (i, &byte) in slice.iter().enumerate() {
            value |= u32::from(byte) << (8 * i);
        }
        value
    }

    fn u8(&mut self, at: usize) -> u8 {
        self.read_le(at, 1) as u8
    }

    fn u16(&mut self, at: usize) -> u16 {
        self.read_le(at, 2) as u16
    }

    fn u32(&mut self, at: usize) -> u32 {
        self.read_le(at, 4)
    }

    fn text(&mut self, at: &mut usize, end: usize) -> &'a str {
        let limit = end.min(self.data.len());
        if *at <= limit
            && let Some(pos) = self.data[*at..limit].iter().position(|&b| b == 0)
        {
            let slice = &self.data[*at..*at + pos];
            *at += pos + 1;
            return std::str::from_utf8(slice).unwrap_or("");
        }
        self.good = false;
        ""
    }
}

struct BitReader<'a, 'b> {
    bytes: &'b mut Reader<'a>,
    at: usize,
    bit: u8,
}

impl<'a, 'b> BitReader<'a, 'b> {
    fn new(bytes: &'b mut Reader<'a>, at: usize) -> Self {
        Self { bytes, at, bit: 0 }
    }

    fn unsigned(&mut self, count: usize) -> u32 {
        let mut value = 0u32;
        for _ in 0..count {
            let byte = u32::from(self.bytes.u8(self.at));
            value = (value << 1) | ((byte >> (7 - self.bit)) & 1);
            self.bit += 1;
            if self.bit == 8 {
                self.bit = 0;
                self.at += 1;
            }
        }
        value
    }

    fn signed(&mut self, count: usize) -> i32 {
        let value = self.unsigned(count);
        if count > 0 && count < 32 && (value & (1u32 << (count - 1))) != 0 {
            value as i32 - (1i32 << count)
        } else {
            value as i32
        }
    }

    fn end(&self) -> usize {
        if self.bit == 0 { self.at } else { self.at + 1 }
    }
}

fn first_tag(bytes: &mut Reader<'_>) -> Option<usize> {
    let sig = bytes.data.get(..3)?;
    if sig != b"GFX" && sig != b"FWS" {
        return None;
    }
    let nbits = usize::from(bytes.u8(HEADER_LEN) >> 3);
    let first = HEADER_LEN + (5 + 4 * nbits).div_ceil(8) + 4;
    (bytes.good && first <= bytes.data.len()).then_some(first)
}

#[derive(Clone, Copy)]
struct Tag {
    code: u16,
    body: usize,
    length: usize,
    long_length: usize,
}

fn read_tag(bytes: &mut Reader<'_>, at: usize) -> Tag {
    let word = bytes.u16(at);
    let code = word >> 6;
    let short = usize::from(word & 0x3F);
    if short == 0x3F {
        Tag {
            code,
            body: at + 6,
            length: bytes.u32(at + 2) as usize,
            long_length: at + 2,
        }
    } else {
        Tag {
            code,
            body: at + 2,
            length: short,
            long_length: 0,
        }
    }
}

#[derive(Clone, Copy)]
struct Action {
    code: u8,
    body: usize,
    next: usize,
}

fn read_action(bytes: &mut Reader<'_>, at: usize) -> Action {
    let code = bytes.u8(at);
    if code >= 0x80 {
        let body = at + 3;
        let len = usize::from(bytes.u16(at + 1));
        Action {
            code,
            body,
            next: body + len,
        }
    } else {
        Action {
            code,
            body: at + 1,
            next: at + 1,
        }
    }
}

struct FunctionRecord {
    size_at: usize,
    size: usize,
}

fn read_function(bytes: &mut Reader<'_>, action: Action) -> FunctionRecord {
    let mut at = action.body;
    let _ = bytes.text(&mut at, action.next);
    let params = usize::from(bytes.u16(at));
    at += 2;
    if action.code == OP_DEFINE_FUNCTION2 {
        at += 3;
    }
    for _ in 0..params {
        if !bytes.good {
            break;
        }
        if action.code == OP_DEFINE_FUNCTION2 {
            at += 1;
        }
        let _ = bytes.text(&mut at, action.next);
    }
    let size_at = at;
    let size = usize::from(bytes.u16(at));
    if at + 2 != action.next {
        bytes.good = false;
    }
    FunctionRecord { size_at, size }
}

enum Pushed<'a> {
    Text(&'a str),
    Integer(i32),
    Register(u8),
    Other,
}

fn read_push<'a>(bytes: &mut Reader<'a>, action: Action, pool: &[&'a str]) -> Option<Vec<Pushed<'a>>> {
    let mut values = Vec::new();
    let mut at = action.body;
    while at < action.next && bytes.good {
        let kind = bytes.u8(at);
        at += 1;
        let value = match kind {
            0 => Pushed::Text(bytes.text(&mut at, action.next)),
            1 => {
                at += 4;
                Pushed::Other
            }
            2 | 3 => Pushed::Other,
            4 => {
                let reg = bytes.u8(at);
                at += 1;
                Pushed::Register(reg)
            }
            5 => {
                at += 1;
                Pushed::Other
            }
            6 => {
                at += 8;
                Pushed::Other
            }
            7 => {
                let n = bytes.u32(at) as i32;
                at += 4;
                Pushed::Integer(n)
            }
            8 => {
                let idx = usize::from(bytes.u8(at));
                at += 1;
                Pushed::Text(pool.get(idx).copied().unwrap_or(""))
            }
            9 => {
                let idx = usize::from(bytes.u16(at));
                at += 2;
                Pushed::Text(pool.get(idx).copied().unwrap_or(""))
            }
            _ => return None,
        };
        values.push(value);
    }
    (bytes.good && at == action.next).then_some(values)
}

enum Anchor<'a> {
    After(&'a Call),
    Before(&'a MemberSet),
    MapNoteImage,
}

fn place_at(
    bytes: &mut Reader<'_>,
    anchor: &Anchor<'_>,
    at: usize,
    action: Action,
    end: usize,
    values: &[Pushed<'_>],
) -> Option<usize> {
    match anchor {
        Anchor::After(call) => {
            if let [Pushed::Text(arg), Pushed::Integer(1), Pushed::Text(func)] = values
                && *arg == call.argument
                && *func == call.function
                && action.next + 2 <= end
                && bytes.u8(action.next) == OP_CALL_FUNCTION
                && bytes.u8(action.next + 1) == OP_POP
            {
                return Some(action.next + 2);
            }
            None
        }
        Anchor::MapNoteImage => {
            use Pushed::{Integer, Register, Text};
            let assignment = matches!(
                values,
                [
                    Register(1),
                    Text("m_mcMapNoteImage"),
                    Register(8),
                    Integer(1),
                    Register(1),
                    Text("AddChild")
                ]
            );
            (assignment
                && action.next + 2 == end
                && bytes.u8(action.next) == Op::CallMethod as u8
                && bytes.u8(action.next + 1) == Op::SetMember as u8)
                .then_some(at)
        }
        Anchor::Before(member) => {
            if let [Pushed::Register(reg), Pushed::Text(name), ..] = values
                && *reg == member.reg
                && *name == member.member
            {
                return Some(at);
            }
            None
        }
    }
}

#[derive(Default)]
struct Place {
    at: usize,
    tag_lengths: Vec<usize>,
    function_sizes: Vec<usize>,
    runs: Vec<(usize, usize)>,
}

#[derive(PartialEq, Eq)]
enum Search {
    Absent,
    Found,
    Bad,
}

fn read_pool<'a>(bytes: &mut Reader<'a>, action: Action, pool: &mut Vec<&'a str>) {
    pool.clear();
    let count = usize::from(bytes.u16(action.body));
    let mut at = action.body + 2;
    for _ in 0..count {
        if !bytes.good {
            break;
        }
        pool.push(bytes.text(&mut at, action.next));
    }
}

/// The AS2 compiler emits class statics as assignments on the class register.
/// Only reads in the initializer itself depend on placement. A method can
/// mention the same clips without touching them until the method is called.
pub(crate) fn class_reads_timeline(actions: &[u8]) -> bool {
    const GET_VARIABLE: u8 = 0x1c;
    let mut bytes = Reader::new(actions);
    let mut pool = Vec::new();
    let mut guarded = false;
    let mut at = 0;
    while at < actions.len() && bytes.good {
        let action = read_action(&mut bytes, at);
        if !bytes.good || action.next > actions.len() {
            return false;
        }
        at = action.next;
        match action.code {
            0 => break,
            OP_CONSTANT_POOL => {
                read_pool(&mut bytes, action, &mut pool);
                if !pool.starts_with(&["_global"]) || pool.get(2) != Some(&"prototype") || !pool.contains(&"_root") {
                    return false;
                }
            }
            // DoAction can run again on a return to frame one. Only move class
            // definitions with the compiler's "already defined" branch over
            // the entire definition to the trailing Pop and End.
            OP_IF if action.next == action.body + 2 => {
                let skip = bytes.u16(action.body) as i16;
                if skip > 0 && actions.get(at + skip as usize..) == Some(&[OP_POP, 0][..]) {
                    guarded = true;
                }
            }
            OP_DEFINE_FUNCTION | OP_DEFINE_FUNCTION2 => {
                at += read_function(&mut bytes, action).size;
            }
            OP_PUSH if guarded && actions.get(at) == Some(&GET_VARIABLE) => {
                if let Some(values) = read_push(&mut bytes, action, &pool)
                    && matches!(
                        values.as_slice(),
                        [Pushed::Register(_), Pushed::Text(_), Pushed::Text("_root")]
                    )
                {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

fn in_actions<'a>(
    bytes: &mut Reader<'a>,
    begin: usize,
    end: usize,
    outer: &[&'a str],
    anchor: &Anchor<'_>,
    place: &mut Place,
) -> Search {
    let mut own: Vec<&'a str> = Vec::new();
    let mut has_own = false;
    let mut at = begin;
    while at < end {
        let action = read_action(bytes, at);
        if !bytes.good || action.next > end {
            return Search::Bad;
        }
        let mut next = action.next;
        match action.code {
            OP_CONSTANT_POOL => {
                read_pool(bytes, action, &mut own);
                has_own = true;
            }
            OP_PUSH => {
                let pool = if has_own { own.as_slice() } else { outer };
                if let Some(values) = read_push(bytes, action, pool)
                    && let Some(where_at) = place_at(bytes, anchor, at, action, end, &values)
                {
                    place.at = where_at;
                    place.runs.push((begin, end));
                    return Search::Found;
                }
            }
            OP_DEFINE_FUNCTION | OP_DEFINE_FUNCTION2 => {
                let func = read_function(bytes, action);
                if !bytes.good || func.size > end.saturating_sub(action.next) {
                    return Search::Bad;
                }
                next = action.next + func.size;
                let pool = if has_own { own.as_slice() } else { outer };
                let inside = in_actions(bytes, action.next, next, pool, anchor, place);
                if inside == Search::Found {
                    place.function_sizes.push(func.size_at);
                    place.runs.push((begin, end));
                }
                if inside != Search::Absent {
                    return inside;
                }
            }
            _ => {}
        }
        if !bytes.good {
            return Search::Bad;
        }
        at = next;
    }
    Search::Absent
}

fn in_tags(bytes: &mut Reader<'_>, begin: usize, end: usize, anchor: &Anchor<'_>, place: &mut Place) -> Search {
    let mut at = begin;
    while at < end {
        let tag = read_tag(bytes, at);
        if !bytes.good || tag.body > end || tag.length > end.saturating_sub(tag.body) {
            return Search::Bad;
        }
        if tag.code == TAG_END {
            break;
        }
        let tag_end = tag.body + tag.length;
        let inside = match tag.code {
            TAG_DO_ACTION => in_actions(bytes, tag.body, tag_end, &[], anchor, place),
            TAG_DO_INIT_ACTION if tag.length >= 2 => in_actions(bytes, tag.body + 2, tag_end, &[], anchor, place),
            TAG_DEFINE_SPRITE if tag.length >= 4 => in_tags(bytes, tag.body + 4, tag_end, anchor, place),
            _ => Search::Absent,
        };
        if inside == Search::Found {
            if tag.long_length == 0 {
                return Search::Bad;
            }
            place.tag_lengths.push(tag.long_length);
        }
        if inside != Search::Absent {
            return inside;
        }
        at = tag_end;
    }
    Search::Absent
}

struct Branch {
    offset_at: usize,
    forward: bool,
}

fn branch_across(bytes: &mut Reader<'_>, action: Action, place: usize) -> Option<Branch> {
    let offset = bytes.u16(action.body) as i16;
    let target = action.next as i64 + i64::from(offset);
    let here = place as i64;
    if (action.next as i64) <= here && here < target {
        Some(Branch {
            offset_at: action.body,
            forward: true,
        })
    } else if target <= here && here < action.next as i64 {
        Some(Branch {
            offset_at: action.body,
            forward: false,
        })
    } else {
        None
    }
}

fn block_size(bytes: &mut Reader<'_>, action: Action) -> Option<usize> {
    match action.code {
        OP_WITH => Some(usize::from(bytes.u16(action.body))),
        OP_TRY => Some(
            usize::from(bytes.u16(action.body + 1))
                + usize::from(bytes.u16(action.body + 3))
                + usize::from(bytes.u16(action.body + 5)),
        ),
        _ => None,
    }
}

fn branches_across(bytes: &mut Reader<'_>, begin: usize, end: usize, place: usize, out: &mut Vec<Branch>) -> bool {
    let mut at = begin;
    while at < end {
        let action = read_action(bytes, at);
        if !bytes.good || action.next > end {
            return false;
        }
        let mut next = action.next;
        if action.code == OP_DEFINE_FUNCTION || action.code == OP_DEFINE_FUNCTION2 {
            next = action.next + read_function(bytes, action).size;
        } else if action.code == OP_JUMP || action.code == OP_IF {
            if let Some(branch) = branch_across(bytes, action, place) {
                out.push(branch);
            }
        } else if let Some(size) = block_size(bytes, action)
            && action.next <= place
            && place < action.next + size
        {
            return false;
        }
        if !bytes.good || next > end {
            return false;
        }
        at = next;
    }
    true
}

fn insert(movie: &[u8], anchor: Anchor<'_>, code: &[u8]) -> Option<Vec<u8>> {
    insert_at(movie, find_anchor(movie, anchor)?, code)
}

fn find_anchor(movie: &[u8], anchor: Anchor<'_>) -> Option<Place> {
    let mut bytes = Reader::new(movie);
    let first = first_tag(&mut bytes)?;
    let mut place = Place::default();
    if in_tags(&mut bytes, first, movie.len(), &anchor, &mut place) != Search::Found {
        return None;
    }
    Some(place)
}

fn insert_at(movie: &[u8], place: Place, code: &[u8]) -> Option<Vec<u8>> {
    let mut bytes = Reader::new(movie);
    let mut branches = Vec::new();
    for &(begin, end) in &place.runs {
        if !branches_across(&mut bytes, begin, end, place.at, &mut branches) {
            return None;
        }
    }
    let added = code.len();
    for &at in &place.function_sizes {
        if usize::from(bytes.u16(at)) + added > usize::from(u16::MAX) {
            return None;
        }
    }
    for branch in &branches {
        let offset = bytes.u16(branch.offset_at) as i16;
        let moved = if branch.forward {
            i64::from(offset) + added as i64
        } else {
            i64::from(offset) - added as i64
        };
        if moved > i64::from(i16::MAX) || moved < i64::from(i16::MIN) {
            return None;
        }
    }
    let header_len = bytes.u32(4);
    let new_header_len = header_len.checked_add(added as u32)?;
    if !bytes.good {
        return None;
    }

    let mut out = movie.to_vec();
    out.splice(place.at..place.at, code.iter().copied());
    let moved = |at: usize| if at >= place.at { at + added } else { at };
    out[4..8].copy_from_slice(&new_header_len.to_le_bytes());
    for &at in &place.tag_lengths {
        let updated = bytes.u32(at) + added as u32;
        let dst = moved(at);
        out[dst..dst + 4].copy_from_slice(&updated.to_le_bytes());
    }
    for &at in &place.function_sizes {
        let updated = (usize::from(bytes.u16(at)) + added) as u16;
        let dst = moved(at);
        out[dst..dst + 2].copy_from_slice(&updated.to_le_bytes());
    }
    for branch in &branches {
        let offset = bytes.u16(branch.offset_at) as i16;
        let changed = if branch.forward {
            offset.wrapping_add(added as i16)
        } else {
            offset.wrapping_sub(added as i16)
        };
        let dst = moved(branch.offset_at);
        out[dst..dst + 2].copy_from_slice(&(changed as u16).to_le_bytes());
    }
    Some(out)
}

#[derive(Clone, Copy)]
struct Field {
    at: usize,
    bit: u8,
    count: usize,
}

struct Placed<'a> {
    depth: u16,
    character: Option<u16>,
    x: i32,
    y: i32,
    place: Option<(Field, Field)>,
    name: &'a str,
}

fn read_placed_fields<'a>(bytes: &mut Reader<'a>, flags: u8, depth: u16, mut at: usize, end: usize) -> Placed<'a> {
    let character = if (flags & 0x02) != 0 {
        let id = bytes.u16(at);
        at += 2;
        Some(id)
    } else {
        None
    };
    let mut x = 0;
    let mut y = 0;
    let mut place = None;
    if (flags & 0x04) != 0 {
        let mut bits = BitReader::new(bytes, at);
        if bits.unsigned(1) != 0 {
            let count = bits.unsigned(5) as usize;
            let _ = bits.signed(count);
            let _ = bits.signed(count);
        }
        if bits.unsigned(1) != 0 {
            let count = bits.unsigned(5) as usize;
            let _ = bits.signed(count);
            let _ = bits.signed(count);
        }
        let count = bits.unsigned(5) as usize;
        let fx = Field {
            at: bits.at,
            bit: bits.bit,
            count,
        };
        x = bits.signed(count);
        let fy = Field {
            at: bits.at,
            bit: bits.bit,
            count,
        };
        y = bits.signed(count);
        place = Some((fx, fy));
        at = bits.end();
    }
    if (flags & 0x08) != 0 {
        let mut bits = BitReader::new(bytes, at);
        let adds = bits.unsigned(1) != 0;
        let multiplies = bits.unsigned(1) != 0;
        let count = bits.unsigned(4) as usize;
        let terms = if adds { 4 } else { 0 } + if multiplies { 4 } else { 0 };
        for _ in 0..terms {
            let _ = bits.signed(count);
        }
        at = bits.end();
    }
    if (flags & 0x10) != 0 {
        at += 2;
    }
    let name = if (flags & 0x20) != 0 {
        bytes.text(&mut at, end)
    } else {
        ""
    };
    Placed {
        depth,
        character,
        x,
        y,
        place,
        name,
    }
}

fn read_placed<'a>(bytes: &mut Reader<'a>, tag: Tag) -> Placed<'a> {
    let flags = bytes.u8(tag.body);
    let depth = bytes.u16(tag.body + 1);
    read_placed_fields(bytes, flags, depth, tag.body + 3, tag.body + tag.length)
}

fn read_placed3<'a>(bytes: &mut Reader<'a>, tag: Tag) -> Placed<'a> {
    let flags = bytes.u8(tag.body);
    let flags2 = bytes.u8(tag.body + 1);
    let depth = bytes.u16(tag.body + 2);
    let mut at = tag.body + 4;
    let end = tag.body + tag.length;
    if (flags2 & 0x08) != 0 || ((flags2 & 0x10) != 0 && (flags & 0x02) != 0) {
        let _ = bytes.text(&mut at, end);
    }
    read_placed_fields(bytes, flags, depth, at, end)
}

struct BitWriter<'a> {
    out: &'a mut Vec<u8>,
    bit: u8,
}

impl<'a> BitWriter<'a> {
    fn new(out: &'a mut Vec<u8>) -> Self {
        Self { out, bit: 0 }
    }

    fn put(&mut self, value: u32, count: usize) {
        for i in (0..count).rev() {
            if self.bit == 0 {
                self.out.push(0);
            }
            if ((value >> i) & 1) != 0 {
                let last = self.out.last_mut().expect("pushed above");
                *last |= 0x80 >> self.bit;
            }
            self.bit = (self.bit + 1) % 8;
        }
    }
}

fn bits_for(value: i32) -> usize {
    let mut count = 1usize;
    while count < 31 && (value < -(1i32 << (count - 1)) || value >= (1i32 << (count - 1))) {
        count += 1;
    }
    count
}

fn write_field(out: &mut [u8], field: Field, value: i32) {
    let mut at = field.at;
    let mut bit = field.bit;
    for i in (0..field.count).rev() {
        let mask = 0x80u8 >> bit;
        if ((value as u32 >> i) & 1) != 0 {
            out[at] |= mask;
        } else {
            out[at] &= !mask;
        }
        bit += 1;
        if bit == 8 {
            bit = 0;
            at += 1;
        }
    }
}

fn place_tag(placement: &Placement) -> Vec<u8> {
    let mut body = Vec::new();
    body.push(if placement.name.is_empty() { 0x06 } else { 0x26 });
    body.extend_from_slice(&placement.depth.to_le_bytes());
    body.extend_from_slice(&placement.character.to_le_bytes());
    let x = placement.x * 20;
    let y = placement.y * 20;
    let count = bits_for(x).max(bits_for(y));
    {
        let mut bits = BitWriter::new(&mut body);
        bits.put(0, 1);
        bits.put(0, 1);
        bits.put(count as u32, 5);
        bits.put(x as u32, count);
        bits.put(y as u32, count);
    }
    if !placement.name.is_empty() {
        append_cstr(&mut body, &placement.name);
    }
    let mut tag = Vec::with_capacity(6 + body.len());
    if body.len() < 0x3F {
        tag.extend_from_slice(&((TAG_PLACE_OBJECT2 << 6) | body.len() as u16).to_le_bytes());
    } else {
        tag.extend_from_slice(&((TAG_PLACE_OBJECT2 << 6) | 0x3F).to_le_bytes());
        tag.extend_from_slice(&(body.len() as u32).to_le_bytes());
    }
    tag.extend_from_slice(&body);
    tag
}

fn sprite_instances(movie: &[u8], tag: Tag, sprite: u16) -> Vec<Instance> {
    let mut bytes = Reader::new(movie);
    let mut instances = Vec::new();
    let mut deepest = 0u16;
    let mut inner = tag.body + 4;
    let end = tag.body + tag.length;
    while inner < end {
        let placed = read_tag(&mut bytes, inner);
        if !bytes.good || placed.length > end.saturating_sub(placed.body) || placed.code == TAG_END {
            break;
        }
        if placed.code == TAG_PLACE_OBJECT2 && placed.length >= 3 {
            let what = read_placed(&mut bytes, placed);
            deepest = deepest.max(what.depth);
            if bytes.good
                && let Some(character) = what.character
            {
                instances.push(Instance {
                    name: what.name.to_owned(),
                    sprite,
                    character,
                    depth: what.depth,
                    deepest: 0,
                    x: what.x / 20,
                    y: what.y / 20,
                });
            }
            bytes.good = true;
        }
        inner = placed.body + placed.length;
    }
    for instance in &mut instances {
        instance.deepest = deepest;
    }
    instances
}

fn first_show_frame(bytes: &mut Reader<'_>, tag: Tag) -> Option<usize> {
    let end = tag.body + tag.length;
    let mut inner = tag.body + 4;
    while inner < end {
        let placed = read_tag(bytes, inner);
        if !bytes.good || placed.length > end.saturating_sub(placed.body) || placed.code == TAG_END {
            return None;
        }
        if placed.code == TAG_SHOW_FRAME {
            return Some(inner);
        }
        inner = placed.body + placed.length;
    }
    None
}

fn sprite_tag(movie: &[u8], sprite: u16) -> Option<Tag> {
    let (_, tag) = sprite_definitions(movie).find(|&(id, _)| id == sprite)?;
    (tag.long_length != 0).then_some(tag)
}

fn append_cstr(out: &mut Vec<u8>, text: &str) {
    for byte in text.bytes() {
        if byte == 0 {
            break;
        }
        out.push(byte);
    }
    out.push(0);
}

/// Whether `movie` is a console screen as Ferelden on the Couch edits it, by the name of the function its screens read
/// the game's values through. The console patches are written for those files; the Xbox 360's own have no such name.
#[cfg(all(test, feature = "ruffle"))]
pub(crate) fn is_ferelden_on_the_couch(movie: &[u8]) -> bool {
    movie.windows(10).any(|w| w == b"DAOGP_Get\0")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn swf_tag(code: u16, body: &[u8]) -> Vec<u8> {
        let mut tag = Vec::with_capacity(6 + body.len());
        if body.len() < 0x3F {
            tag.extend_from_slice(&((code << 6) | body.len() as u16).to_le_bytes());
        } else {
            tag.extend_from_slice(&((code << 6) | 0x3F).to_le_bytes());
            tag.extend_from_slice(&(body.len() as u32).to_le_bytes());
        }
        tag.extend_from_slice(body);
        tag
    }

    fn build_swf(tags: &[Vec<u8>]) -> Vec<u8> {
        let mut out = b"FWS\x08\0\0\0\0".to_vec();
        // Minimal RECT (nbits = 0 -> 1 byte), frame rate (2 bytes), frame count (2 bytes).
        out.extend_from_slice(&[0x00, 0x00, 0x3C, 0x01, 0x00]);
        for tag in tags {
            out.extend_from_slice(tag);
        }
        out.extend_from_slice(&swf_tag(TAG_END, &[]));
        let len = out.len() as u32;
        out[4..8].copy_from_slice(&len.to_le_bytes());
        out
    }

    #[test]
    fn only_first_frame_class_initializers_that_read_the_stage_move_before_startup() {
        fn class(body: &[u8], guarded: bool) -> Vec<u8> {
            let pool = b"\x04\0_global\0Example\0prototype\0_root\0";
            let mut actions = vec![OP_CONSTANT_POOL, pool.len() as u8, 0];
            actions.extend_from_slice(pool);
            if guarded {
                actions.extend_from_slice(&[OP_IF, 2, 0]);
                actions.extend_from_slice(&(body.len() as u16).to_le_bytes());
            }
            actions.extend_from_slice(body);
            actions.extend_from_slice(&[OP_POP, 0]);
            actions
        }
        let mut read = push(&[Value::Register(1), Value::text("panel"), Value::text("_root")]);
        read.push(0x1c); // GetVariable
        read.extend(push(&[Value::text("Panel_mc")]));
        read.extend([0x4e, 0x4f]); // GetMember, SetMember
        let init = class(&read, true);
        assert!(class_reads_timeline(&init));
        assert!(!class_reads_timeline(&class(&function(&read), true)));
        assert!(!class_reads_timeline(&class(&read, false)));
        assert!(!class_reads_timeline(&init[..init.len() - 1]));

        let startup = swf_tag(TAG_DO_ACTION, &[0]);
        let place = swf_tag(TAG_PLACE_OBJECT2, &[2, 1, 0, 1, 0]);
        let original = swf_tag(TAG_DO_INIT_ACTION, &[&[2, 0][..], &init].concat());
        let frame = swf_tag(TAG_SHOW_FRAME, &[]);
        let mut gfx = build_swf(&[
            startup.clone(),
            place.clone(),
            original.clone(),
            frame.clone(),
            original.clone(),
        ]);
        gfx[..3].copy_from_slice(b"GFX");
        let (converted, _) = crate::gfx::to_swf(&gfx, &mut |_| None).unwrap();
        let expected = build_swf(&[swf_tag(TAG_DO_ACTION, &init), startup, place, frame, original]);
        assert_eq!(converted, expected);
    }

    fn sprite(id: u16, tags: &[Vec<u8>]) -> Vec<u8> {
        let mut body = id.to_le_bytes().to_vec();
        body.extend_from_slice(&1u16.to_le_bytes());
        for tag in tags {
            body.extend_from_slice(tag);
        }
        swf_tag(TAG_DEFINE_SPRITE, &body)
    }

    #[test]
    fn first_sprite_definition_wins_even_when_only_the_duplicate_is_long() {
        let mut placement = Placement {
            name: "first".into(),
            character: 42,
            depth: 3,
            x: -2,
            y: 4,
        };
        let short = sprite(
            7,
            &[place_tag(&placement), place_update_alpha_tag(19, 128), show_frame_tag()],
        );
        placement.name = "duplicate".repeat(8);
        placement.character = 99;
        let long = sprite(7, &[place_tag(&placement), show_frame_tag()]);
        assert!(remove_placed(&build_swf(std::slice::from_ref(&long)), 7, 3).is_some());
        let movie = build_swf(&[short, long]);
        let first = find_instance(&movie, "first").unwrap();
        assert_eq!(
            (first.character, first.depth, first.deepest, first.x, first.y),
            (42, 3, 19, -2, 4)
        );
        assert_eq!(instances_of(&movie, 7), [first]);
        assert!(find_instance(&movie, &placement.name).is_none());
        assert_eq!(sprite_placing(&movie, 99), None);
        assert!(place_in_sprite(&movie, 7, &[placement]).is_none());
        assert!(remove_placed(&movie, 7, 3).is_none());
    }

    #[test]
    fn malformed_inner_tags_do_not_stop_the_outer_sprite_scan() {
        let bad = vec![0xff; 6];
        let good = sprite(
            2,
            &[place_tag(&Placement {
                name: "found".into(),
                character: 9,
                depth: 1,
                x: 0,
                y: 0,
            })],
        );
        let movie = build_swf(&[sprite(1, std::slice::from_ref(&bad)), good.clone()]);
        assert_eq!(find_instance(&movie, "found").unwrap().sprite, 2);
        assert_eq!(sprite_placing(&movie, 9), Some(2));
        for stop in [bad, swf_tag(TAG_END, &[])] {
            assert_eq!(sprite_placing(&build_swf(&[stop, good.clone()]), 9), None);
        }
    }

    fn show_frame_tag() -> Vec<u8> {
        swf_tag(TAG_SHOW_FRAME, &[])
    }

    fn remove_object2_tag(depth: u16) -> Vec<u8> {
        swf_tag(TAG_REMOVE_OBJECT2, &depth.to_le_bytes())
    }

    fn place_update_alpha_tag(depth: u16, alpha_mult: i32) -> Vec<u8> {
        let mut body = Vec::new();
        // flags: Move (0x01) | HasColorTransform (0x08), no HasCharacter (0x02).
        body.push(0x09);
        body.extend_from_slice(&depth.to_le_bytes());
        let mut bits = BitWriter::new(&mut body);
        bits.put(0, 1); // has_add = false
        bits.put(1, 1); // has_mult = true
        bits.put(10, 4); // The identity multiplier 256 needs ten signed bits.
        bits.put(256, 10);
        bits.put(256, 10);
        bits.put(256, 10);
        bits.put(alpha_mult as u32, 10);
        swf_tag(TAG_PLACE_OBJECT2, &body)
    }

    fn place_object3_tag(depth: u16, character: u16, name: &str, class_name: Option<&str>) -> Vec<u8> {
        let mut body = Vec::new();
        let flags1 = 0x02 | if name.is_empty() { 0x00 } else { 0x20 };
        let flags2 = if class_name.is_some() { 0x08 } else { 0x00 };
        body.push(flags1);
        body.push(flags2);
        body.extend_from_slice(&depth.to_le_bytes());
        if let Some(cls) = class_name {
            append_cstr(&mut body, cls);
        }
        body.extend_from_slice(&character.to_le_bytes());
        if !name.is_empty() {
            append_cstr(&mut body, name);
        }
        swf_tag(TAG_PLACE_OBJECT3, &body)
    }

    fn placement(name: &str, character: u16, depth: u16, x: i32, y: i32) -> Vec<u8> {
        place_tag(&Placement {
            name: name.to_owned(),
            character,
            depth,
            x,
            y,
        })
    }

    /// chargen.gfx fades Black_mc out over several frames. The patch must leave
    /// the other clips, their tweens and every frame boundary byte-for-byte intact.
    #[test]
    fn remove_timeline_instance_strips_multi_frame_tween_and_remove_tag() {
        let background = placement("blackbackground_mc", 700, 1, 0, 0);
        let panel = placement("panel_mc", 500, 2, 100, 50);
        let after = placement("after_mc", 701, 6, 10, 20);
        let mut tags = vec![
            background.clone(),
            show_frame_tag(),
            placement("Black_mc", 699, 6, 0, 0),
            panel.clone(),
            show_frame_tag(),
        ];
        let mut kept = vec![background, show_frame_tag(), panel, show_frame_tag()];
        for step in 1..=9 {
            tags.push(place_update_alpha_tag(6, 256 - step * 25));
            let other = place_update_alpha_tag(2, 256);
            tags.extend([other.clone(), show_frame_tag()]);
            kept.extend([other, show_frame_tag()]);
        }
        tags.push(remove_object2_tag(6));
        let tail = [remove_object2_tag(2), show_frame_tag(), after, show_frame_tag()];
        tags.extend(tail.clone());
        kept.extend(tail);

        let patched = remove_timeline_instance(&build_swf(&tags), "Black_mc").expect("Black_mc removed");
        assert_eq!(patched, build_swf(&kept));
        assert!(remove_timeline_instance(&patched, "Black_mc").is_none());
    }

    #[test]
    fn remove_timeline_instance_stops_tracking_when_depth_replaced_by_new_character() {
        let replacement = placement("Other_mc", 702, 6, 0, 0);
        let tail = [
            replacement,
            show_frame_tag(),
            place_update_alpha_tag(6, 200),
            show_frame_tag(),
            remove_object2_tag(6),
            show_frame_tag(),
        ];
        let mut tags = vec![
            placement("Black_mc", 699, 6, 0, 0),
            show_frame_tag(),
            place_update_alpha_tag(6, 128),
            show_frame_tag(),
        ];
        tags.extend(tail.clone());
        let mut kept = vec![show_frame_tag(), show_frame_tag()];
        kept.extend(tail);
        let patched = remove_timeline_instance(&build_swf(&tags), "Black_mc").expect("Black_mc removed");
        assert_eq!(patched, build_swf(&kept));
    }

    #[test]
    fn remove_timeline_instance_handles_place_object3_and_invalid_inputs() {
        let swf = build_swf(&[
            place_object3_tag(6, 699, "Black_mc", Some("BlackClass")),
            show_frame_tag(),
            place_update_alpha_tag(6, 64),
            show_frame_tag(),
            remove_object2_tag(6),
            show_frame_tag(),
        ]);
        let patched = remove_timeline_instance(&swf, "Black_mc").expect("PlaceObject3 removed");
        assert_eq!(
            patched,
            build_swf(&[show_frame_tag(), show_frame_tag(), show_frame_tag()])
        );

        assert!(remove_timeline_instance(&swf, "Missing_mc").is_none());
        assert!(remove_timeline_instance(&swf, "").is_none());
        assert!(remove_timeline_instance(b"NOT_SWF", "Black_mc").is_none());
        assert!(remove_timeline_instance(&swf[..swf.len() - 4], "Black_mc").is_none());
    }

    #[test]
    fn guard_floating_tooltip_background_init_appends_noop_on_frame_one() {
        let swf = build_swf(&[show_frame_tag()]);
        let patched = guard_floating_tooltip_background_init(&swf).expect("appends frame-1 DoAction");
        assert!(patched.len() > swf.len());
        assert!(
            patched
                .windows(b"Background_mc_init".len())
                .any(|w| w == b"Background_mc_init")
        );
        assert!(guard_floating_tooltip_background_init(b"NOT_SWF").is_none());
    }

    #[test]
    fn guard_element_double_init_appends_wrapper_on_frame_one() {
        let swf = build_swf(&[show_frame_tag()]);
        let patched = guard_element_double_init(&swf).expect("appends frame-1 DoAction");
        assert!(patched.len() > swf.len());
        assert!(patched.windows(b"__daoInitDone".len()).any(|w| w == b"__daoInitDone"));
        assert!(patched.windows(b"__daoOrigInit".len()).any(|w| w == b"__daoOrigInit"));
        assert!(guard_element_double_init(b"NOT_SWF").is_none());
    }

    #[test]
    fn attach_console_pause_indicator_appends_wrapper_on_frame_one() {
        let swf = build_swf(&[show_frame_tag()]);
        let patched = attach_console_pause_indicator(&swf).expect("appends frame-1 DoAction");
        assert!(patched.len() > swf.len());
        assert!(
            patched
                .windows(b"PauseIndicator_mc".len())
                .any(|w| w == b"PauseIndicator_mc")
        );
        assert!(
            patched
                .windows(b"Client.UserPaused".len())
                .any(|w| w == b"Client.UserPaused")
        );
        assert!(patched.windows(b"GetTlkString".len()).any(|w| w == b"GetTlkString"));
        assert!(attach_console_pause_indicator(b"NOT_SWF").is_none());
    }

    #[cfg(feature = "ruffle")]
    #[test]
    fn enable_edit_text_html_sets_html_flag_on_crafting_descriptions() {
        use ruffle_core::swf::{self, EditTextFlag, Tag};

        let Some(game_dir) = std::env::var_os("PARAGON_GAME")
            .map(std::path::PathBuf::from)
            .or_else(paragon_assets::detect_install)
        else {
            return;
        };
        let profile = paragon_assets::profile_folder();
        let Ok(index) = paragon_assets::Index::build(&game_dir, profile.as_deref(), None) else {
            return;
        };
        for file in ["gp_crafting.gfx", "crafting.gfx"] {
            let Ok(raw) = index.read(file) else {
                continue;
            };
            let (swf, _) = crate::gfx::to_swf(&raw, &mut |_| None).expect("convert crafting movie");
            let patched = enable_edit_text_html(&swf, "Description_mc").expect("patch Description_mc");
            assert_eq!(
                enable_edit_text_html(&patched, "Description_mc").as_deref(),
                Some(patched.as_slice()),
                "{file}: enable_edit_text_html must be idempotent"
            );
            let desc = find_instance(&patched, "Description_mc").expect("Description_mc");
            let child_ids: HashSet<u16> = instances_of(&patched, desc.character)
                .into_iter()
                .map(|c| c.character)
                .collect();
            let buf = swf::decompress_swf(patched.as_slice()).unwrap();
            let parsed = swf::parse_swf(&buf).unwrap();
            let mut checked = 0usize;
            for tag in &parsed.tags {
                if let Tag::DefineEditText(edit) = tag
                    && child_ids.contains(&edit.id())
                {
                    assert!(
                        edit.flags().contains(EditTextFlag::HTML),
                        "{file}: Description_mc EditText id={} must have HTML enabled",
                        edit.id()
                    );
                    checked += 1;
                }
            }
            assert!(checked > 0, "{file}: expected at least one Description_mc EditText");
        }
    }

    #[test]
    fn fix_simple_portrait_blend_mode_rewrites_overlay_to_normal_and_is_idempotent() {
        let mut pool_body = Vec::new();
        let strings = [
            "SimplePortrait",
            "PortraitPicture_mc",
            "blendMode",
            "overlay",
            "ShowMovie",
        ];
        pool_body.extend_from_slice(&(strings.len() as u16).to_le_bytes());
        for s in strings {
            pool_body.extend_from_slice(s.as_bytes());
            pool_body.push(0);
        }
        let mut init_actions = vec![OP_CONSTANT_POOL];
        init_actions.extend_from_slice(&(pool_body.len() as u16).to_le_bytes());
        init_actions.extend_from_slice(&pool_body);
        // Push c[2] ("blendMode"), c[3] ("overlay"), SetMember, End
        init_actions.extend_from_slice(&[0x96, 4, 0, 8, 2, 8, 3, 0x4F, 0x00]);
        let mut do_init_body = 827u16.to_le_bytes().to_vec();
        do_init_body.extend_from_slice(&init_actions);
        let swf = build_swf(&[swf_tag(TAG_DO_INIT_ACTION, &do_init_body), show_frame_tag()]);

        let patched = fix_simple_portrait_blend_mode(&swf).expect("patch SimplePortrait overlay blendMode");
        assert!(
            patched.windows(b"normal\0".len()).any(|w| w == b"normal\0"),
            "patched SWF must contain normal constant"
        );
        assert!(
            !patched.windows(b"overlay\0".len()).any(|w| w == b"overlay\0"),
            "patched SWF must no longer contain overlay constant"
        );
        assert_eq!(
            u32::from_le_bytes(patched[4..8].try_into().unwrap()) as usize,
            patched.len(),
            "SWF header FileLength must match patched byte length"
        );
        assert!(
            fix_simple_portrait_blend_mode(&patched).is_none(),
            "already-patched movie must return None (idempotent)"
        );
    }

    #[cfg(feature = "ruffle")]
    #[test]
    fn fix_simple_portrait_blend_mode_patches_real_chargen_movies_cleanly() {
        use ruffle_core::swf;

        let Some(game_dir) = std::env::var_os("PARAGON_GAME")
            .map(std::path::PathBuf::from)
            .or_else(paragon_assets::detect_install)
        else {
            return;
        };
        let profile = paragon_assets::profile_folder();
        let Ok(index) = paragon_assets::Index::build(&game_dir, profile.as_deref(), None) else {
            return;
        };
        for file in ["chargen.gfx", "gp_chargen.gfx"] {
            let Ok(raw) = index.read(file) else {
                continue;
            };
            let (swf, _) = crate::gfx::to_swf(&raw, &mut |_| None).expect("convert chargen movie");
            let patched = fix_simple_portrait_blend_mode(&swf).expect("patch SimplePortrait in chargen");
            assert!(
                fix_simple_portrait_blend_mode(&patched).is_none(),
                "{file}: second patch must be a no-op"
            );
            let buf = swf::decompress_swf(patched.as_slice()).expect("valid patched SWF header");
            let parsed = swf::parse_swf(&buf).expect("valid patched SWF tags");
            assert!(!parsed.tags.is_empty(), "{file}: parsed tags must not be empty");
        }
    }
}
