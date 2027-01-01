# Model credential and vision probe limitations

The model key editor currently uses gpui-kit 1.2.0 `InputState`. Its masked
presentation conceals the displayed value, but the underlying Rope and editing
history do not expose an API to wipe their allocations. Replacing the input or
setting it to an empty value is a logical reset, not evidence of physical
erasure. A draft key can also remain in the input while another settings page
is open. Consequently issue #6's in-memory zeroization criterion is **not yet
met** for entered keys. A secure input implementation or dependency change must
own and zeroize its editable storage and history, and handle the complete input
lifecycle. Existing application-owned key buffers wrapped in `Zeroizing` do not
erase earlier copies in the input component.

The Anthropic SDK, HTTP stack, OS input methods, and operating system may make
additional copies outside application control. Wiping application-owned buffers
cannot establish that these copies have been erased.

The vision check sends the deterministic 64 by 32 OK fixture and a second image
drawn uniformly from 63 two-letter challenges. A fixed response can pass one
challenge in 63, and a model may answer using other shortcuts; passing is not
proof of visual capability. The challenge space is intentionally small enough
to keep the rendered letters legible and is not an authentication mechanism.

The four-adapter integration test uses a loopback transport substitution for
the three official protocols because saved official profiles require HTTPS.
The compatible protocol test uses the normal saved-profile resolution and
production provider transport to a permitted HTTP loopback endpoint. No live
official service or public certificate chain is exercised by that test.
