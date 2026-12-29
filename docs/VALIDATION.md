# Implementation validation

Validated on Windows x64 with Rust 1.101.0. Foundation commit: `fd4d10e`.
The #2 implementation was validated as a working tree before its commit.

`pwsh -File scripts/verify.ps1` passed formatting, full workspace/all-target
type checking, Clippy with warnings denied, the active Windows SPDX dependency
guard, 14 tests, and doctests. Test compilation runs separately; each test
executable has a 60-second execution limit. The resolved test graph contains
537 packages with a permitted license branch, without a GPL-family requirement.

The first native `vane-snip.exe --smoke-test` passed: a real GPUI + Kit window,
tray and one physical-monitor overlay opened, then capture was cancelled and
the app exited successfully. This test does not change the clipboard or save
the captured desktop. The final native smoke and independent review receipts
are kept in `target/implementation-evidence` alongside complete command logs.

The GPUI mouse-click regression reproduced the capsule's mouse press bubbling
into the window selection handler. The handler now excludes the capsule region;
the primary action click leaves the selection intact. Magnifier placement also
avoids the capsule. Separate tests cover recognition action dispatch and Esc
releasing the frozen frame.

Refer to [capture acceptance](CAPTURE-ACCEPTANCE.md) for remaining real
mixed-DPI, clipboard-consumer and file-dialog verification. These hardware and
interactive checks have not been represented as automated passes.

The Standards review found an untranslated overwrite confirmation and suggested
named resize handles. The follow-up moves the confirmation into the English and
Chinese catalogs and passes the selected text to the native adapter; resizing
now uses named handles with explicit edge semantics. The full verification
script passed again with 15 tests, including bilingual confirmation coverage
and exact expected bounds for all eight resize handles. Complete follow-up logs
are retained as `target/implementation-evidence/review-fix-verification.log`.

The independent Standards recheck confirmed both findings were resolved. The
Spec review found that Kit custom button variants rendered the primary fill at
20% opacity. A native painted-quad test reproduced that alpha before the fix.
Primary capsules now use the Kit Primary variant with explicit normal, hover,
pressed and foreground theme colors, shared by both halves of the recognition
split button. The regression checks opaque fills and at least 7:1 contrast in
both light and dark themes for Capture and each split-button half in all three
states. The full verification passed with 16 tests and doctests; complete logs
are retained as `target/implementation-evidence/color-fix-verification.log`.

Final independent Standards and Spec rechecks of the primary-color fix were
requested on `c3cd95b`, but both reviewer runs exhausted retries with
`429 Too Many Requests`. Their availability failure is not a review pass. The
original findings have been addressed and regression-tested; independent review
of this final correction remains outstanding.
