//! The game's `script.ldf` read: the engine functions a script calls (each by its command number with its return type
//! and parameters), the constants scripts share, and the file's `#define`s (the engine structures' names among them).
//!
//! Sources: DAOLib's reading (`dao::core::ldf`, `src/dao/core/Ldf.h` and `Ldf.cpp`).
//!
//! The file is C-like text: a declaration `"type Name(type name = default, ...) = number;"`, a constant
//! `"type NAME = value;"`, `#define` lines, and comments of both `//` and `/* ... */` kinds.

/// A constant named by another is followed no further than this.
const MOST_HOPS: usize = 8;

/// One parameter of a declared engine function.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parameter {
    /// E.g. `"int"`, `"object"`, `"effect[]"`.
    pub param_type: String,
    pub name: String,
    /// As written (`"OBJECT_INVALID"`, `"0.0f"`), empty for none.
    pub default_value: String,
}

/// One engine function declaration.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Function {
    /// The command number as `ACTION` numbers it.
    pub number: i32,
    pub returns: String,
    pub name: String,
    pub parameters: Vec<Parameter>,
}

/// One script constant declaration.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Constant {
    pub const_type: String,
    pub name: String,
    /// As written (`"-1"`, `"3.141592f"`, `"\"nwscript\""`, `"TRUE"`).
    pub value: String,
}

/// What a `script.ldf`'s text declares.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ldf {
    /// `#define` directives, e.g. `("ENGINE_STRUCTURE_1", "location")`.
    pub defines: Vec<(String, String)>,
    pub constants: Vec<Constant>,
    pub functions: Vec<Function>,
}

impl Ldf {
    /// Returns the function of a command number, or `None`.
    pub fn function(&self, number: i32) -> Option<&Function> {
        self.functions.iter().find(|f| f.number == number)
    }

    /// Returns the constant of a name, or `None`.
    pub fn constant(&self, name: &str) -> Option<&Constant> {
        self.constants.iter().find(|c| c.name == name)
    }

    /// Returns an `int` constant's value, following a constant named by another up to 8 hops; `None` for a name that is
    /// no `int` constant or does not resolve.
    pub fn int(&self, name: &str) -> Option<i32> {
        let mut current = name;
        for _ in 0..MOST_HOPS {
            let constant = self.constant(current)?;
            if constant.const_type != "int" {
                return None;
            }
            let text = constant.value.as_str();
            let parsed = if let Some(hex) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
                if hex.is_empty() {
                    None
                } else {
                    i32::from_str_radix(hex, 16).ok()
                }
            } else {
                text.parse::<i32>().ok()
            };
            if let Some(value) = parsed {
                return Some(value);
            }
            current = text;
        }
        None
    }
}

fn trim(text: &str) -> &str {
    text.trim_matches([' ', '\t', '\r', '\n'])
}

/// The text with its comments blanked, strings kept whole.
fn without_comments(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' {
            let end = bytes[i + 1..].iter().position(|&c| c == b'"').map(|p| i + 1 + p);
            let stop = end.map_or(bytes.len(), |e| e + 1);
            out.push_str(&text[i..stop]);
            i = stop;
        } else if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            let end = bytes[i..].iter().position(|&c| c == b'\n').map(|p| i + p);
            i = end.unwrap_or(bytes.len());
        } else if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            let end = text[i + 2..].find("*/").map(|p| i + 2 + p + 2);
            i = end.unwrap_or(bytes.len());
            out.push(' ');
        } else {
            let ch = text[i..].chars().next().expect("valid utf-8");
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

/// The text split at an ASCII separator that is in no string and no brackets: a vector's default is written
/// `[0.0,0.0,0.0]`.
fn split_outside_strings(text: &str, separator: u8) -> Vec<&str> {
    let bytes = text.as_bytes();
    let mut parts = Vec::new();
    let mut quoted = false;
    let mut depth: i32 = 0;
    let mut start = 0;
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'"' {
            quoted = !quoted;
        } else if !quoted && b == b'[' {
            depth += 1;
        } else if !quoted && b == b']' {
            depth -= 1;
        } else if b == separator && !quoted && depth == 0 {
            parts.push(&text[start..i]);
            start = i + 1;
        }
    }
    parts.push(&text[start..]);
    parts
}

/// `"type name"` with any space between, the type perhaps an array's (e.g. `"object []"`).
fn type_and_name(text: &str) -> Option<(String, String)> {
    let text = trim(text);
    let space = text.rfind([' ', '\t', '\r', '\n'])?;
    Some((trim(&text[..space]).to_owned(), trim(&text[space + 1..]).to_owned()))
}

fn function_of(statement: &str) -> Option<Function> {
    let open = statement.find('(')?;
    let close = statement.rfind(')')?;
    let equals = statement.rfind('=')?;
    if open >= close || close >= equals {
        return None;
    }
    let (returns, name) = type_and_name(&statement[..open])?;
    let number = trim(&statement[equals + 1..]).parse::<i32>().ok()?;
    let mut function = Function {
        number,
        returns,
        name,
        parameters: Vec::new(),
    };
    let list = trim(&statement[open + 1..close]);
    if list.is_empty() {
        return Some(function);
    }
    for part in split_outside_strings(list, b',') {
        let (decl, default_value) = match part.find('=') {
            Some(at) => (&part[..at], trim(&part[at + 1..]).to_owned()),
            None => (part, String::new()),
        };
        let (param_type, param_name) = type_and_name(decl)?;
        function.parameters.push(Parameter {
            param_type,
            name: param_name,
            default_value,
        });
    }
    Some(function)
}

fn constant_of(statement: &str) -> Option<Constant> {
    let equals = statement.find('=')?;
    if statement.contains('(') {
        return None;
    }
    let (const_type, name) = type_and_name(&statement[..equals])?;
    Some(Constant {
        const_type,
        name,
        value: trim(&statement[equals + 1..]).to_owned(),
    })
}

/// Returns what a `script.ldf`'s text declares.
///
/// `#define` directives are lines of their own; the rest is statements ending in `;`, a function declaration being one
/// with a parameter list and a command number.
pub fn read(text: &str) -> Ldf {
    let mut ldf = Ldf::default();
    let code = without_comments(text);
    let mut statements = String::with_capacity(code.len());
    for line in split_outside_strings(&code, b'\n') {
        let trimmed = trim(line);
        if let Some(after) = trimmed.strip_prefix("#define") {
            let rest = trim(after);
            match rest.find([' ', '\t']) {
                Some(space) => ldf
                    .defines
                    .push((rest[..space].to_owned(), trim(&rest[space..]).to_owned())),
                None => ldf.defines.push((rest.to_owned(), String::new())),
            }
            continue;
        }
        statements.push_str(line);
        statements.push('\n');
    }
    for part in split_outside_strings(&statements, b';') {
        let statement = trim(part);
        if statement.is_empty() {
            continue;
        }
        if let Some(function) = function_of(statement) {
            ldf.functions.push(function);
        } else if let Some(constant) = constant_of(statement) {
            ldf.constants.push(constant);
        }
    }
    ldf
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_defines_constants_functions_comments_and_defaults() {
        let text = r#"
// Leading comment
#define ENGINE_STRUCTURE_1 location
#define FLAG_ONLY
int TRUE = 1;
int ALIAS = TRUE;
int MASK = 0x1F;
int LOOP_A = LOOP_B;
int LOOP_B = LOOP_A;
float PI = 3.141592f;
string TAG = "a;b//c"; /* block comment */
void ToggleGamePause(int bPause = TRUE) = 188;
object [] GetItems(vector vTarget = [0.0, 0.0, 0.0], string sTag = "x,y") = 42;
"#;
        let ldf = read(text);
        assert_eq!(
            ldf.defines,
            vec![
                ("ENGINE_STRUCTURE_1".to_owned(), "location".to_owned()),
                ("FLAG_ONLY".to_owned(), String::new()),
            ]
        );
        assert_eq!(ldf.int("TRUE"), Some(1));
        assert_eq!(ldf.int("ALIAS"), Some(1));
        assert_eq!(ldf.int("MASK"), Some(0x1F));
        assert_eq!(ldf.int("LOOP_A"), None);
        assert_eq!(ldf.int("PI"), None);
        assert_eq!(ldf.constant("TAG").map(|c| c.value.as_str()), Some("\"a;b//c\""));

        let pause = ldf.function(188).expect("ToggleGamePause");
        assert_eq!(pause.returns, "void");
        assert_eq!(pause.name, "ToggleGamePause");
        assert_eq!(pause.parameters.len(), 1);
        assert_eq!(pause.parameters[0].param_type, "int");
        assert_eq!(pause.parameters[0].name, "bPause");
        assert_eq!(pause.parameters[0].default_value, "TRUE");

        let items = ldf.function(42).expect("GetItems");
        assert_eq!(items.returns, "object []");
        assert_eq!(items.parameters.len(), 2);
        assert_eq!(items.parameters[0].default_value, "[0.0, 0.0, 0.0]");
        assert_eq!(items.parameters[1].default_value, "\"x,y\"");
    }
}
