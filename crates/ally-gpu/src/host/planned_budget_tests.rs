use super::planned_budget;
const MB: u64 = 1 << 20;

#[test]
fn small_cards_plan_under_their_budget_others_as_before() {
    // RTX 4050 Laptop 6 GB: 5,116 MB less 512.
    assert_eq!(planned_budget(5116 * MB, None, 512 * MB), 4604 * MB);
    // An explicit limit decides, as before.
    assert_eq!(
        planned_budget(5116 * MB, Some(4096 * MB), 512 * MB),
        4096 * MB
    );
    assert_eq!(
        planned_budget(5116 * MB, Some(8192 * MB), 512 * MB),
        5116 * MB
    );
    // A 12 GB card and an unknown budget: unchanged.
    assert_eq!(planned_budget(11_000 * MB, None, 512 * MB), 11_000 * MB);
    assert_eq!(planned_budget(0, None, 512 * MB), 0);
    // Off, and never under 2 GiB.
    assert_eq!(planned_budget(5116 * MB, None, 0), 5116 * MB);
    assert_eq!(planned_budget(2300 * MB, None, 512 * MB), 2048 * MB);
    assert_eq!(planned_budget(1500 * MB, None, 512 * MB), 1500 * MB);
}
