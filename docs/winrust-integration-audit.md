# WinRust 0.9.0 integration audit

## Comparison boundaries

- ElevenRust starting commit: `636b967a` (v0.8.25). The source-only handoff checkpoint is `d9bbfc53`; it includes the new Explorer InfoTip and all 11 source deletions. The existing working tree and its index were left intact.
- Original fork reference: `adf32f898f7d269e6633189e2aa55e084e3cdb23`. Upstream WinRust release: `b2ee2549` (v0.9.0). This audit is pinned to `8228d33c6bf54479538376f4eac6bd37a2651931`, 296 first-parent commits beyond the release.
- GitHub upstream main was `f3af7da8577eb86f2c7e077ff76b052990d4a50a` when checked. GitHub reported 13 additional commits; this is a separate follow-up, not part of this integration baseline.
- The integration is feature-based. Applying part of an upstream patch does not establish parity or imply that the rest of its commit shipped.

## Feature decisions

| Upstream reference | Area | ElevenRust disposition |
| --- | --- | --- |
| `5d47b507` | Weekday reminders | Present and extended: invalid repeat rules keep the draft, series cancellation requires confirmation, and writes retain existing records the parser does not understand. Session-local suppression handles retries after write failures. Cross-process races and real DST transitions still need end-to-end tests. |
| `e3c7e47d` | Group minimize and restore | Present in handoff. Preserve its maximized-window handling. |
| `47cbb293` | GPU VRAM widget | Adapted in handoff for a background sampler and hybrid systems. No new performance measurement. |
| `fafe1f44` | Snap wrap and current-monitor restore | Ported with physical work-area and DPI saved at snap time. Pure Windows geometry tests cover monitor wrap, stacked displays and restoration after the source display disappears; a physical multi-display session is unverified. |
| `fc32b34c` | Explorer full-name InfoTip | Hardened for deactivation, DPI changes and label editing. Old preview GDI handles are freed; media, InfoTip and the fork's PDF preview remain separate. |
| `9a8194eb` | Devices sidebar and MTP | Named MTP devices listed in the sidebar without passing COM objects between threads. Per-device This PC rows, native device icons and hardware tests remain open. |
| `e1e991b4`, `52674249` | Desktop icon placement and fence hit-testing | Per-monitor icon spacing and layout projection remain open. Fences are absent in this fork; the upstream Fences fix is not independently applicable. |
| `e70fd3e4` | Default to confirming permanent deletion | Not adopted. The safe default is retained. |
| `722887f6` | Windows network adapter status and properties | Present in handoff; this is not a change to the system proxy. |
| `9bf8c302` | Windows proxy setting for downloads | Adapted selectively. ElevenRust's updater policy remains its own. |
| `8077a3d1`, `77360420` | Preserve unrelated files and Windows Search recovery data | Present in handoff. The completed-restoration marker now survives a failed owned-file cleanup, preventing retries from replaying legacy defaults. Disposable file fixtures passed; live uninstall and rollback still need a Windows test environment. |
| `8228d33c` | Upstream Developer Channel | Not enabled. No upstream binaries, verification keys or signing channel are substituted for ElevenRust's. |

| `1606eb4e` | Preserve an empty Search recovery journal until cleanup completes | Adapted with fixture coverage for access denied, locked files and unrelated neighbors. |
| `5b40a735` | Parallel indexed drive requests | Launcher, Start and Explorer use a bounded ordered collector. It retains legacy re-queries and exclusion checks. No end-to-end speed claim. |
| `f1bb98f0`, `1b1270ff` | PhotoView ordering and directory filtering | PhotoView and Explorer share natural sorting; album scans ignore folders with image extensions. Printing and animated GIF support were not migrated in this pass. |
| `7cd4e79b`, `beaaad32` | Calculator operators and remainder | Adapted for full-width math operators and exact integral decimal remainders without changing the ElevenRust interface. |

The locale parser requires a full language subtag (for example, `arn-CL` does not select Arabic). Launcher usage and language validation share the canonical list of 15 codes; this does not imply complete localization or right-to-left layout support.

## Verification boundaries

Historical handoff logs are useful for triage, not final results. The workspace run excluded the installer; Explorer and Search runs overlap the reported workspace scope. The previous installer type check passed but its test executable failed to link. Do not add overlapping counts or present a type check as a linked program.

No live shell replacement, installer, services or registry changes on the user's system. No publishing, tagging, or signing was performed for this audit. Reassess this section with actual integrated test results before claiming release readiness.

## Native integration results

Code candidate: `559a9f284fa545c24b50cf39e8fcb286fd196a85`. The local Windows x86-64 release launcher is 42,336,768 bytes with SHA-256 `8a55f5609b5f64cebc3b34c4953ffc08f095084950413365a7d2b296bfdac711`. Each of its 17 AMD64 components matches a Cargo release output and is embedded once. The existing payload index can be generated, and the administrator manifest is unchanged. The binary is unsigned and was not executed. This is not a published release.

| Check | Result |
| --- | --- |
| Native launcher test suite | 181 passed, 0 failed, 5 intentionally ignored. |
| Workspace, serial, at `12750684` | 1,442 passed, 13 failed, 38 ignored. |
| Workspace, parallel, at `12750684` | 1,442 passed, 12 failed, 38 ignored; the native registry-write fixture was intentionally not repeated on the user's Windows host. |
| Stand-alone Rust Search, at `12750684` | 86 passed, 1 failed before its actual assertions because its directory-junction fixture could not be created, 6 ignored. |
| Strict Clippy | Rust Search passed. Workspace lint remains blocked by three unused helpers in launcher test-target combinations; warnings were not suppressed. |

The workspace failures occurred in live-data and native-fixture tests: private desktop creation, junction creation, WMI/SMBIOS, process and PDH counters, event log, service access, and the registry fixture. These scenarios are unverified rather than accepted as passing. A read-back found no registry fixture key after the denied test. The calendar and monitor-geometry tests (17 and 14 respectively) and the off-screen badge test passed. The first launcher-test run found localized shortcut regressions; the final suite passes with all 135 tool/locale name combinations covered.

No system install, rollback, signing, or publishing was performed. Do not release on the strength of the component and build results alone.
