# Model credential and vision probe limitations

## Application-owned key zeroization

The model and DeepL key inputs use `SecretInput` backed by `SecretBuffer`, a fixed-capacity
(4,096-byte) `Zeroizing<Vec<u8>>` buffer with no reallocation and no edit/undo
history. The input replaces erased bytes immediately with zeroes, wipes the full
backing buffer on `clear()` and `Drop`, disables copy/cut to the clipboard,
rejects multiline input, exposes `Role::PasswordInput` with a localized
accessibility label, disables autocorrect/autocapitalize/suggestions via
`TextInputConfiguration`, and returns only masked `'•'` characters from
`EntityInputHandler::text_for_range`.

The model input buffer is cleared when switching or adding profiles, deleting the
currently edited profile, saving or clearing a key, leaving the Models settings
page, hiding the window (including capture-triggered hide and visibility
transitions), or closing the window. Saving a model key passes the buffer slice
directly to Windows DPAPI (`CryptProtectData`) without an intermediate heap
`String` copy. Decrypted DPAPI output buffers are zeroized before `LocalFree`,
and credential values returned by `WindowsCredentials::read` and stored inside
the three LLM provider structs are wrapped in `zeroize::Zeroizing`.

The DeepL input is cleared on save, clear, leaving Models (including opening
the embedded translation view via `open-translation`), hiding, and closing the
window. Its save buffer and decrypted model/DeepL string handoffs remain inside
`Zeroizing` owners, including validation failures before transport.

The Windows adapter lives in `crates/app/src/windows_credentials.rs`; the core
defines only `SecretStore` and credential status. DPAPI persistence tests run
with the app adapter. Core model-resolution wire tests inject an in-memory
secret store, and the native result-workspace tests exercise the real Windows
composition root with a keyless loopback profile. Local `OpenAiCompatible`
profiles without a saved key are labeled local/keyless in both profile list
cards and the draft editor badge, rather than missing a key.

Maximum key length in the UI input is 4,096 bytes (while
`WindowsCredentials::write` accepts up to 16,384 bytes).

## Uncontrollable third-party, SDK, and OS memory boundaries

Zeroizing application-owned buffers cannot erase copies created outside
application control:

- **`gpui_platform_windows` IME (`WM_IME_COMPOSITION`)**: creates unzeroized
  `String` values from UTF-16 composition/result buffers before invoking the
  input handler.
- **OS and GPUI clipboard**: `ClipboardItem::text()` allocates an unzeroized
  `String` before the app wraps its copy in `Zeroizing`; the OS clipboard and
  clipboard history retain anything the user copied there.
- **Platform keystroke/text-input dispatch**: transient `&str` / UTF-16 buffers
  inside the windowing backend are outside application control.
- **Anthropic SDK**: `anthropic::Client::builder().api_key(self.key.to_string())`
  requires an owned `String` and retains it without zeroization.
- **HTTP/TLS stack**: `reqwest`, `http::HeaderValue` (`Authorization`,
  `x-goog-api-key`), and OS/TLS socket buffers copy credential bytes without
  zeroization.
- **Operating system & assistive/IME hosts**: Windows DPAPI internals,
  paging/swap, hibernation files, crash dumps, and external IME or assistive
  technology processes may retain copies.

## Vision probe limitations

The vision check sends one deterministic 64 by 32 OK fixture, supporting
single-image visual models. A model returning a fixed OK response can pass;
the check establishes request compatibility and expected response handling,
not proof that the model used visual understanding.

The four-adapter core integration test uses a loopback transport substitution for
the three official protocols because saved official profiles require HTTPS.
The compatible protocol test uses the normal saved-profile resolution and
production provider transport to a permitted HTTP loopback endpoint. No live
official service or public certificate chain is exercised by that test.

OpenAI and Gemini support JSON response format; Anthropic rejects an unsupported
JSON-format request explicitly. All adapters honor non-streaming requests;
language detection can use thinking-capable models without a 20-token cap.
