//! In-memory SWF / Scaleform `.gfx` bytecode patching.
//!
//! Dragon Age's interface screens are Flash 8 (ActionScript 2) movies whose lists are built in script
//! (`AddKeyBinding("TogglePause")`) and whose tabs are `DefineSprite` clips placing control symbols via
//! `PlaceObject2`. Patching the uncompressed SWF/GFX stream before Ruffle loads it lets mods add native controls,
//! key-binding rows, or startup scripts while updating every enclosing tag length, function body size, and branch
//! offset.

use std::io::Read;

const HEADER_LEN: usize = 8;
const MAX_INFLATED: usize = 64 * 1024 * 1024;

const TAG_END: u16 = 0;
const TAG_SHOW_FRAME: u16 = 1;
const TAG_DO_ACTION: u16 = 12;
const TAG_PLACE_OBJECT2: u16 = 26;
const TAG_DEFINE_SPRITE: u16 = 39;
const TAG_EXPORT_ASSETS: u16 = 56;
const TAG_DO_INIT_ACTION: u16 = 59;

const OP_POP: u8 = 0x17;
const OP_CALL_FUNCTION: u8 = 0x3D;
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
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Text(String),
    Integer(i32),
    Register(u8),
    Null,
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
    Pop = 0x17,
    GetVariable = 0x1C,
    CallFunction = 0x3D,
    InitArray = 0x42,
    GetMember = 0x4E,
    SetMember = 0x4F,
    CallMethod = 0x52,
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
            Value::Register(r) => {
                body.push(4);
                body.push(*r);
            }
            Value::Null => body.push(2),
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
    let mut record = Vec::new();
    append_cstr(&mut record, "");
    record.extend_from_slice(&0u16.to_le_bytes());
    record.push(2);
    record.extend_from_slice(&0x0029u16.to_le_bytes());
    record.extend_from_slice(&(body.len() as u16).to_le_bytes());

    let mut out = Vec::with_capacity(3 + record.len() + body.len());
    out.push(OP_DEFINE_FUNCTION2);
    out.extend_from_slice(&(record.len() as u16).to_le_bytes());
    out.extend_from_slice(&record);
    out.extend_from_slice(body);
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

/// Lists all placed character instances in `sprite`.
pub fn instances_of(movie: &[u8], sprite: u16) -> Vec<Instance> {
    let mut reader = Reader::new(movie);
    let Some(mut at) = first_tag(&mut reader) else {
        return Vec::new();
    };
    while at < movie.len() {
        let tag = read_tag(&mut reader, at);
        if !reader.good || tag.length > movie.len().saturating_sub(tag.body) || tag.code == TAG_END {
            break;
        }
        if tag.code == TAG_DEFINE_SPRITE && tag.length >= 4 && reader.u16(tag.body) == sprite {
            return sprite_instances(&mut reader, tag, sprite);
        }
        at = tag.body + tag.length;
    }
    Vec::new()
}

/// Finds the first named instance in any sprite of `movie`.
pub fn find_instance(movie: &[u8], name: &str) -> Option<Instance> {
    if name.is_empty() {
        return None;
    }
    let mut reader = Reader::new(movie);
    let mut at = first_tag(&mut reader)?;
    while at < movie.len() {
        let tag = read_tag(&mut reader, at);
        if !reader.good || tag.length > movie.len().saturating_sub(tag.body) || tag.code == TAG_END {
            break;
        }
        if tag.code == TAG_DEFINE_SPRITE && tag.length >= 4 {
            let sprite = reader.u16(tag.body);
            if let Some(found) = instances_of(movie, sprite).into_iter().find(|i| i.name == name) {
                return Some(found);
            }
        }
        at = tag.body + tag.length;
    }
    None
}

/// Finds the first sprite that places `character`.
pub fn sprite_placing(movie: &[u8], character: u16) -> Option<u16> {
    let mut reader = Reader::new(movie);
    let mut at = first_tag(&mut reader)?;
    while at < movie.len() {
        let tag = read_tag(&mut reader, at);
        if !reader.good || tag.length > movie.len().saturating_sub(tag.body) || tag.code == TAG_END {
            break;
        }
        if tag.code == TAG_DEFINE_SPRITE && tag.length >= 4 {
            let sprite = reader.u16(tag.body);
            if instances_of(movie, sprite).iter().any(|i| i.character == character) {
                return Some(sprite);
            }
        }
        at = tag.body + tag.length;
    }
    None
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

/// Places `placements` on the first frame of `sprite` (before its first `ShowFrame`).
pub fn place_in_sprite(movie: &[u8], sprite: u16, placements: &[Placement]) -> Option<Vec<u8>> {
    let mut reader = Reader::new(movie);
    let first = first_tag(&mut reader)?;
    let tag = sprite_tag(&mut reader, first, sprite)?;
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
    let first = first_tag(&mut reader)?;
    let clip = sprite_tag(&mut reader, first, sprite)?;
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
    let mut bytes = Reader::new(movie);
    let first = first_tag(&mut bytes)?;
    let mut place = Place::default();
    if in_tags(&mut bytes, first, movie.len(), &anchor, &mut place) != Search::Found {
        return None;
    }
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

fn read_placed<'a>(bytes: &mut Reader<'a>, tag: Tag) -> Placed<'a> {
    let flags = bytes.u8(tag.body);
    let depth = bytes.u16(tag.body + 1);
    let mut at = tag.body + 3;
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
        bytes.text(&mut at, tag.body + tag.length)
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

fn sprite_instances(bytes: &mut Reader<'_>, tag: Tag, sprite: u16) -> Vec<Instance> {
    let mut instances = Vec::new();
    let mut deepest = 0u16;
    let mut inner = tag.body + 4;
    let end = tag.body + tag.length;
    while inner < end {
        let placed = read_tag(bytes, inner);
        if !bytes.good || placed.length > end.saturating_sub(placed.body) || placed.code == TAG_END {
            break;
        }
        if placed.code == TAG_PLACE_OBJECT2 && placed.length >= 3 {
            let what = read_placed(bytes, placed);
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

fn sprite_tag(bytes: &mut Reader<'_>, mut at: usize, sprite: u16) -> Option<Tag> {
    while at < bytes.data.len() {
        let tag = read_tag(bytes, at);
        if !bytes.good || tag.length > bytes.data.len().saturating_sub(tag.body) || tag.code == TAG_END {
            break;
        }
        if tag.code == TAG_DEFINE_SPRITE && tag.length >= 4 && bytes.u16(tag.body) == sprite {
            return (tag.long_length != 0).then_some(tag);
        }
        at = tag.body + tag.length;
    }
    None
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
