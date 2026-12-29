//! `Debug` of Qt types in a log or a failed assert: type's name, never what somebody wrote.

use piirit_shim::DeltaChatCore;

#[test]
fn debug_says_the_type_and_nothing_a_person_wrote() {
    let mut core = DeltaChatCore::default();
    assert_eq!(format!("{core:?}"), "DeltaChatCore { .. }");
    core.status = "Ada".into();
    assert_eq!(format!("{core:?}"), "DeltaChatCore { .. }");
}
