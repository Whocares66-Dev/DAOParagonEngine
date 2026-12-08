use super::super::fill_of;

/// A bar is the current over the total; a total of nothing is an empty bar; a current over the total is a full one.
#[test]
fn a_bar_is_the_current_over_the_total() {
    assert_eq!(fill_of(50.0, 200.0), 0.25);
    assert_eq!(fill_of(10.0, 0.0), 0.0);
    assert_eq!(fill_of(300.0, 200.0), 1.0);
}
