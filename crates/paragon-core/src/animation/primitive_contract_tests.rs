//! Contracts between the extracted animation primitives and core animation logic.

use super::clip_set::{Sampling, marks_raised, normal_weight};

/// While a playing clip's entry has no weight, the animation shall raise none of the marks its playhead crosses;
/// with any weight above 0, the 1e-6 a BlendStart leaves a clip at included, it shall raise them, whichever of the
/// three lists the clip is played in. [ModelAnimationTree::Entry::FireEvents 0x00811D10;
/// ModelAnimation::SweepEvents 0x00815990]
#[test]
fn a_clips_marks_are_raised_only_while_its_entry_has_weight() {
    let trace = crate::animation::clip_end::BLEND_START_WEIGHT;
    assert!(!marks_raised(normal_weight(0.0)));
    assert!(!marks_raised(normal_weight(f32::NAN)));
    assert!(marks_raised(normal_weight(trace)));
    assert!(marks_raised(normal_weight(1.0)));
    for list in [Sampling::Override, Sampling::Additive] {
        assert!(!marks_raised(list.layer_weight(0.0)), "{list:?}");
        assert!(marks_raised(list.layer_weight(trace)), "{list:?}");
    }
}
