use xtask::permitted_license;

#[test]
fn license_policy_rejects_copyleft_unknown_and_missing_declarations() {
    assert!(permitted_license("MIT OR Apache-2.0"));
    assert!(permitted_license("MIT/Apache-2.0"));
    assert!(permitted_license("MIT OR GPL-3.0-only"));
    assert!(permitted_license("Apache-2.0 WITH LLVM-exception"));
    assert!(!permitted_license("MIT WITH LLVM-exception"));
    assert!(!permitted_license("MIT AND GPL-3.0-only"));
    for expression in [
        "GPL-3.0-only",
        "LGPL-2.1-only",
        "AGPL-3.0-only",
        "",
        "Custom",
    ] {
        assert!(!permitted_license(expression), "{expression}");
    }
}
