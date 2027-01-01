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

The first final independent rechecks on `c3cd95b` exhausted retries with
`429 Too Many Requests`. The requested retries reviewed `e442e52`: Standards
reported no new findings and confirmed its original findings remain resolved;
Spec confirmed the primary-color finding resolved and found one additional P2.

The white magnifier inherited `#FAFAFA` label text from the Kit Root in dark
mode. A native regression under the actual Kit Root reproduced that unreadable
combination. The shared magnifier panel now sets explicit `#002107` text on its
white background, and the same regression passes in both light and dark modes
with opaque text and at least 7:1 contrast. The full verification passed with
17 tests and doctests; complete logs are retained as
`target/implementation-evidence/magnifier-fix-verification.log`. The independent
Spec recheck reviewed `64f9ea3`, confirmed both primary-color and magnifier P2
findings resolved, and reported no new actionable code findings. It also
confirmed the regression exercises actual Kit Root inheritance. The first
Standards follow-up failed with `429 Too Many Requests`; the separate retry
reviewed `7b2aea7` and passed with zero documented-rule violations and zero
actionable Fowler baseline judgments. It confirmed the original localization,
resize-handle and primary-color findings remain resolved, and that the
magnifier helper and actual-Root regression follow the documented standards.

Both independent review axes are complete with no unresolved code findings.
Subsequent changes to this record only update review status; application code
and the verified 17-test tree are unchanged. The mixed-DPI hardware, real
clipboard-consumer and interactive save/overwrite acceptance gates above remain
manual validation gaps.
