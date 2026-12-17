use paragon_assets::{Effect, NodeKind};
use paragon_core::rendering::emitter::instancing::Target;

/// `ObjectNodeEmitterBlueprint::ResolveTargetNode` (0x00560370) takes the first case-insensitive match
/// in depth-first order (0x0055E280), then checks its kind (0x00560399). Effect items already have that order.
pub(crate) fn resolve_target(effect: &Effect, name: &str) -> Target {
    if name.is_empty() {
        return Target::Untargeted;
    }
    match effect.find_index(name) {
        Some(i) if effect.items[i].kind == NodeKind::EmitterTarget => Target::Node(i),
        _ => Target::Origin,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_assets::EffectItem;

    #[test]
    fn the_first_named_node_must_be_a_target() {
        let mut effect = Effect::default();
        for (name, parent) in [("root", None), ("a", Some(0)), ("Aim", Some(1)), ("aim", Some(0))] {
            effect.items.push(EffectItem {
                name: name.into(),
                parent,
                ..Default::default()
            });
        }
        effect.items[3].kind = NodeKind::EmitterTarget;
        assert_eq!(resolve_target(&effect, "AIM"), Target::Origin);
        effect.items[2].kind = NodeKind::EmitterTarget;
        assert_eq!(resolve_target(&effect, "AIM"), Target::Node(2));
        assert_eq!(resolve_target(&effect, "missing"), Target::Origin);
        assert_eq!(resolve_target(&effect, ""), Target::Untargeted);
        assert_eq!(resolve_target(&Effect::default(), "aim"), Target::Origin);
    }
}
