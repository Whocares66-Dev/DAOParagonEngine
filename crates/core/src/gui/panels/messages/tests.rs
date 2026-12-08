use super::*;

fn s(text: &str) -> Value {
    Value::String(text.into())
}

fn n(v: f64) -> Value {
    Value::Number(v)
}

fn b(v: bool) -> Value {
    Value::Bool(v)
}

/// `from_values` of a message's name and the values a movie sends after it.
fn sent(name: &str, values: &[Value]) -> Option<String> {
    let mut all = vec![s(name)];
    all.extend_from_slice(values);
    from_values(&all)
}

/// Each row, the message's name, the values after it, and the text the handlers take.
fn check(rows: &[(&str, Vec<Value>, &str)]) {
    for (name, values, expected) in rows {
        assert_eq!(sent(name, values).as_deref(), Some(*expected), "{name} {values:?}");
    }
}

/// The two floats of a `StartDragging` message's text.
fn floats(message: &str) -> (f32, f32) {
    let mut words = message.split_whitespace().skip(1);
    let mut next = || words.next().unwrap().parse::<f32>().unwrap();
    (next(), next())
}

/// The class a name finds, with every form of the name the movies send: the object's path, with or without
/// `Message`.
fn assert_forms_find(class: &str, short: &str) {
    for form in [
        format!("GUI.{class}"),
        class.to_owned(),
        format!("GUI.{short}"),
        short.to_owned(),
        format!("A.B.{short}"),
    ] {
        assert_eq!(find(&form).map(|m| m.name), Some(class), "{form}");
    }
}

mod registry;
mod values;
