//! A model made by its name, with or without its extension (`Eclipse::IGraphicsInternal::CreateModelNode`, 0x005275C0:
//! the graphics interface's slot 0x88, which makes a crust model over a target through the structures manager's
//! `CreateCrustObject` 0x005733C0, or `CreateCrustObjectDirect` 0x00579EB0 on the streaming thread), as a pure rule.

/// What the second attempt adds to the name (the wide string at 0x00AF6C70).
pub const MODEL_EXTENSION: &str = ".mmh";

/// `Eclipse::IGraphicsInternal::CreateModelNode` (0x005275C0): the model `create` makes of `name` as given (the calls at
/// 0x00527669 and 0x0052763B) and, where that makes nothing (the test at 0x0052766B), of `name` with
/// [`MODEL_EXTENSION`] added (0x005276FC, 0x005276A2), whose answer is the function's whatever it is (0x00527724).
///
/// Left: which of the manager's two slots is called and the pool id handed to the direct one (the streaming-thread test
/// at 0x005275E7 and 0x00527673) are the exe's threading and allocator; the other five arguments go to both attempts
/// unchanged and are `create`'s own.
pub fn create_model_node<T, E>(name: &str, mut create: impl FnMut(&str) -> Result<T, E>) -> Result<T, E> {
    create(name).or_else(|_| create(&format!("{name}{MODEL_EXTENSION}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Makes only the names in `models`, and keeps each name it was asked for.
    fn maker<'a>(models: &'a [&'a str], asked: &'a mut Vec<String>) -> impl FnMut(&str) -> Result<String, String> + 'a {
        move |name| {
            asked.push(name.to_owned());
            if models.contains(&name) {
                Ok(format!("model of {name}"))
            } else {
                Err(format!("no {name}"))
            }
        }
    }

    /// A name without its extension is asked for as given, then with `.mmh`, and that model is the answer (0x0052766B,
    /// 0x005276FC).
    #[test]
    fn create_model_node_0x005275c0_a_bare_name_is_found_with_its_extension() {
        let mut asked = Vec::new();
        let made = create_model_node("fxc_fire", maker(&["fxc_fire.mmh"], &mut asked));
        assert_eq!(made, Ok("model of fxc_fire.mmh".to_owned()));
        assert_eq!(asked, ["fxc_fire".to_owned(), format!("fxc_fire{MODEL_EXTENSION}")]);
    }

    /// A name the first attempt makes is the answer, and nothing is asked for again: the extension is never doubled
    /// (the jump at 0x0052766D).
    #[test]
    fn create_model_node_0x005275c0_a_name_made_as_given_is_not_asked_again() {
        let mut asked = Vec::new();
        let made = create_model_node("fxc_fire.mmh", maker(&["fxc_fire.mmh"], &mut asked));
        assert_eq!(made, Ok("model of fxc_fire.mmh".to_owned()));
        assert_eq!(asked, ["fxc_fire.mmh"]);
    }

    /// A name no model has makes nothing, and the answer is the second attempt's (0x00527724..0x00527733).
    #[test]
    fn create_model_node_0x005275c0_no_model_is_the_second_attempts_answer() {
        let mut asked = Vec::new();
        let made = create_model_node("nothing", maker(&["other.mmh"], &mut asked));
        assert_eq!(made, Err("no nothing.mmh".to_owned()));
        assert_eq!(asked, ["nothing", "nothing.mmh"]);
    }
}
