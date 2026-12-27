//! Expressions and statements of ActionScript 2 bytecode, for the scripts Paragon adds to the game's movies
//! (`options_movie`, `content_movie`, `inventory_movie`). Each function gives the bytes of one, and takes its operands as bytes.

use crate::patch::{self, Op, Value};

/// `"text"`.
pub(crate) fn text(value: impl Into<String>) -> Vec<u8> {
    patch::push(&[Value::text(value)])
}

/// An integer.
pub(crate) fn int(value: i32) -> Vec<u8> {
    patch::push(&[Value::Integer(value)])
}

/// A number with a fraction.
pub(crate) fn float(value: f32) -> Vec<u8> {
    patch::push(&[Value::Float(value)])
}

/// `true` or `false`.
pub(crate) fn boolean(value: bool) -> Vec<u8> {
    patch::push(&[Value::Bool(value)])
}

/// `null`.
pub(crate) fn null() -> Vec<u8> {
    patch::push(&[Value::Null])
}

/// The `n`th parameter, counted from 0, of the function being built.
pub(crate) fn param(n: u8) -> Vec<u8> {
    patch::push(&[Value::Register(2 + n)])
}

/// `this` in the function being built.
pub(crate) fn this() -> Vec<u8> {
    patch::push(&[Value::Register(1)])
}

/// `root.member.member...`.
pub(crate) fn path(root: &str, members: &[&str]) -> Vec<u8> {
    let root = patch::join(&[text(root), patch::do_op(Op::GetVariable)]);
    members.iter().fold(root, |object, name| member(object, name))
}

/// `object.name`.
pub(crate) fn member(object: Vec<u8>, name: &str) -> Vec<u8> {
    dyn_member(object, text(name))
}

/// `object[key]`.
pub(crate) fn dyn_member(object: Vec<u8>, key: Vec<u8>) -> Vec<u8> {
    patch::join(&[object, key, patch::do_op(Op::GetMember)])
}

/// `object.name = value;`.
pub(crate) fn set_member(object: Vec<u8>, name: &str, value: Vec<u8>) -> Vec<u8> {
    set_dyn_member(object, text(name), value)
}

/// `object[key] = value;`.
pub(crate) fn set_dyn_member(object: Vec<u8>, key: Vec<u8>, value: Vec<u8>) -> Vec<u8> {
    patch::join(&[object, key, value, patch::do_op(Op::SetMember)])
}

/// `lhs + rhs`.
pub(crate) fn add(lhs: Vec<u8>, rhs: Vec<u8>) -> Vec<u8> {
    patch::join(&[lhs, rhs, patch::do_op(Op::Add2)])
}

/// `lhs == rhs`.
pub(crate) fn equals(lhs: Vec<u8>, rhs: Vec<u8>) -> Vec<u8> {
    patch::join(&[lhs, rhs, patch::do_op(Op::Equals2)])
}

/// `!value`.
pub(crate) fn not(value: Vec<u8>) -> Vec<u8> {
    patch::join(&[value, patch::do_op(Op::Not)])
}

/// `object.method(args...)`, its value left on the stack.
pub(crate) fn call(object: Vec<u8>, method: &str, args: Vec<Vec<u8>>) -> Vec<u8> {
    let count = int(args.len() as i32);
    // The last argument is pushed first.
    let args: Vec<Vec<u8>> = args.into_iter().rev().collect();
    patch::join(&[
        patch::join(&args),
        count,
        object,
        text(method),
        patch::do_op(Op::CallMethod),
    ])
}

/// `object.method(args...);`.
pub(crate) fn run(object: Vec<u8>, method: &str, args: Vec<Vec<u8>>) -> Vec<u8> {
    patch::join(&[call(object, method, args), patch::do_op(Op::Pop)])
}

/// `name(args...)`, a function of the player's own, its value left on the stack.
pub(crate) fn call_global(name: &str, args: Vec<Vec<u8>>) -> Vec<u8> {
    let count = int(args.len() as i32);
    let args: Vec<Vec<u8>> = args.into_iter().rev().collect();
    patch::join(&[patch::join(&args), count, text(name), patch::do_op(Op::CallFunction)])
}

/// `return value;`.
pub(crate) fn give(value: Vec<u8>) -> Vec<u8> {
    patch::join(&[value, patch::do_op(Op::Return)])
}

/// `[items...]`.
pub(crate) fn array(items: Vec<Vec<u8>>) -> Vec<u8> {
    let count = int(items.len() as i32);
    let items: Vec<Vec<u8>> = items.into_iter().rev().collect();
    patch::join(&[patch::join(&items), count, patch::do_op(Op::InitArray)])
}

/// `if (condition) { body }`.
pub(crate) fn if_then(condition: Vec<u8>, body: Vec<u8>) -> Vec<u8> {
    let skip = i16::try_from(body.len()).expect("AS2 branch fits in i16");
    patch::join(&[not(condition), patch::branch_if(skip), body])
}

/// `if (condition) { body } else { other }`, or `condition ? body : other` where both leave a value.
pub(crate) fn if_then_else(condition: Vec<u8>, body: Vec<u8>, other: Vec<u8>) -> Vec<u8> {
    let over_other = patch::jump(i16::try_from(other.len()).expect("AS2 jump fits in i16"));
    patch::join(&[if_then(condition, patch::join(&[body, over_other])), other])
}

/// `ExternalCommands.SendMessage(message);`.
pub(crate) fn send(message: Vec<u8>) -> Vec<u8> {
    run(path("ExternalCommands", &[]), "SendMessage", vec![message])
}

/// `ExternalCommands.GetValue(name)`.
pub(crate) fn get_value(name: Vec<u8>) -> Vec<u8> {
    call(path("ExternalCommands", &[]), "GetValue", vec![name])
}

/// `Localization.GetString(id)`: a string of the talk table, as the console movies read them.
pub(crate) fn talk(id: i32) -> Vec<u8> {
    call(path("Localization", &[]), "GetString", vec![int(id)])
}

/// Whether `movie` already holds the name `marker`, which a patch adds.
pub(crate) fn holds_name(movie: &[u8], marker: &str) -> bool {
    let name: Vec<u8> = marker.bytes().chain([0]).collect();
    movie.windows(name.len()).any(|window| window == name)
}
