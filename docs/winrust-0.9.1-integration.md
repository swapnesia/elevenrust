# ElevenRust 0.8.27: WinRust 0.9.1 integration audit

This is a **selective source port**, not a rebrand of the upstream installer. The starting ElevenRust tree was `8046cfcd9b34eed337fb14e64e2baf585c07b08a` (0.8.26; [published ElevenRust source](https://github.com/swapnesia/elevenrust/commit/cbc3588bd98eef6225ebe30e0f7db6fd4adaa6d4)). The [WinRust release](https://github.com/HuhDept/WinRust/releases/tag/v0.9.1) points at [4ff03850](https://github.com/HuhDept/WinRust/commit/4ff03850167daf2408a3c9e5fb5c513812ba3102). No later upstream main commits or upstream binaries were used. Credit for the upstream changes belongs to the authors in the linked HuhDept/WinRust commit and pull-request histories; these are adaptations for the ElevenRust fork.

## What was compared

The previous port had already considered upstream work *after* 0.9.0. Its audit stopped at [8228d33c](https://github.com/HuhDept/WinRust/commit/8228d33c6bf54479538376f4eac6bd37a2651931). The [remaining upstream range](https://github.com/HuhDept/WinRust/compare/8228d33c6bf54479538376f4eac6bd37a2651931...4ff03850167daf2408a3c9e5fb5c513812ba3102) has **237 first-parent commits and 799 changed paths**. Those are upstream counts, not claims about how much ElevenRust adopted. Reproduce the full inventory in a local clone containing the upstream objects:

```sh
git log --first-parent --oneline 8228d33c..4ff03850
git diff --name-status 8228d33c 4ff03850
```

| Area | Included in ElevenRust | Limits / deliberately not changed |
| --- | --- | --- |
| Screenshot editor | Keep crop and annotations when a replacement drag is too small or loses capture. Hit-test the buttons in the monitor work area; use compact controls when all labels cannot fit. Take window bounds alongside the captured frame. | Keep the existing PrtSc setting and the island button's identical behavior. Not an automatic change from full-screen to region mode. |
| Taskbar / Start / notices | A close action asks the target window to close normally; its unsaved-work confirmation is respected. Keep the search field focused only in ElevenRust's own active Start. Skip ElevenRust notification cards over an exclusive display. | No suppression of Windows, security or other applications' notifications. No global input-hook changes, new themes or forced window activation. |
| Explorer | Home/This PC file search, rename/sort, safer handling of shell cancellation, native context menu ordering, thumbnail work limits and Recycle Bin history. ZIP/7z extraction in the existing Explorer preserves download-origin markings and does not overwrite existing files. | No new archiver, desktop fences or archive utility. Existing fork-specific Recycle Bin targeting is retained. |
| Search | Wildcards inside filenames; EN/RU layout alternatives; more document formats for content search. Filename matching and document text extraction remain separate; Office macros are not executed. Persist only a cache that fits the reader’s limit; keep the launcher accessible when another app owns its preferred shortcut. | No service/registry changes on the test machine. A private fixture is not a live-machine indexing benchmark. |
| Settings | Dispatch WLAN registration off the UI thread; reconcile completion with the matching connection profile. Refine unnecessary paints and use the Windows folder dialog with explicit Cancel/error results. | No certificate, network adapter, Windows Update policy or theme changes required. No real network was joined in verification. |
| WinTools / Task Manager | Bound Notepad replacement, comparison and growing-file reads. Correct modified-memory accounting and duplicate/placeholder GPU representations. Preserve exponent signs when evaluating scientific numbers in Calculator. Add regression coverage for already-supported history/registry-path and disk-map behavior. | Do not count already-working behavior as a new feature. No throughput/RAM claims from code or test counts; hardware sensors are not validated by virtual measurements. |
| Installer / updater | Copy to an owned sibling file before replacing the installed executable; report a failed update instead of calling it current. Explorer, taskbar and standalone tool cleanup target owned names rather than entire directories. | The launcher still uses ElevenRust's release URL, original key and payload names. No new UAC/policy bypass, upstream developer channel, unattended installer or automatic update of the running shell. |

Representative upstream references: snipping `740696f3`, `93683c4b`, `ae350e4b`, `eb3d5c47`; taskbar `36960b72`, `383de38c`, `bb1fd398`; Explorer `fe6d8afb`, `e9e07310`, `708b8690`, `3a9c72c9`, `226a1207`, `0cb6cf45`; Search `a30d8756`, `26155052`, `9392d7ec`, `be3dafcb`; Settings `834ea135`, `bf1d88d6`; tools `3e734325`, `08314b14`, `711ec9ca`, `5edcfcf1`, `b4e25a99`; installer `0f25a668`, `f8a2e26e`, `3ad97cbd`. A reference describes a behavior adapted or checked, not an entire upstream commit.

Examples of upstream features outside this pass: third-party mod widgets, new taskbar/theme presets, changes to system network/update policy, desktop fences, display brightness controls, IFEO repair, static IPv4, and new hardware sensor or device-management features. This audit does not assert parity for the rest of the upstream release.

## Independent regression checks

The [standalone probes](qa/port-091-matrices.rs) exercise the same source modules used by the apps:

- Editor: five monitor sizes/DPIs × four taskbar edges and origins. A first sweep reproduced eight out-of-bounds toolbars on portrait/high-DPI displays. After the compact layout fix all 20 fit, and every button's center hit the expected command.
- Search: all 94,501 combinations in a small enumerated filename/pattern space (ASCII, Cyrillic and a supplementary Unicode character) matched an independent dynamic-programming reference.
- Notepad: 27,280 case-sensitive replacement examples matched standard string replacement, including UTF-16 output, the count, terminator and end-of-text caret.

Run on Windows without starting the desktop shell or installer:

```powershell
$probe = Join-Path $env:TEMP 'elevenrust-091-matrices.exe'
rustc --edition=2024 --test docs/qa/port-091-matrices.rs -o $probe
if ($LASTEXITCODE -eq 0) { & $probe --test-threads=1 }
```

The native harness passed all 18 tests on integrated source revision `d463c565`; these examples are deterministic correctness fixtures, not end-to-end scenarios or benchmark samples. Native offscreen/fixture coverage is not a fresh installation, a live in-place upgrade, a signed release, a physical multi-monitor session or a guarantee for third-party shell extensions.

## Integrated Windows workspace results

Code revision: `d463c56520e9a8015eac6c90c589c4518940a6a5`. Windows x64, Rust 1.101.0, locked/offline dependencies. The Cargo workspace run excluded the launcher; Rust Search has its own manifest, so its results are separate as well. The command was:

```powershell
cargo test --locked --workspace --exclude plugin-launcher --no-fail-fast -- --test-threads=1 --skip reg::tests::native_write_enumerate_delete
```

Of 1,498 executed tests, **1,485 passed on the restricted Windows run; all 13 other tests passed individually on the same compiled test binaries with the required native access**. The first run itself returned a nonzero exit code. There were 38 ignored tests; one additional test (the native registry writer) was deliberately filtered out. Counts are from outer test harnesses only; nested subprocess output is not counted twice.

<details>
<summary>13 exact native rechecks</summary>

- `data::tests::refresh_fills_processes_and_series`
- `hw::tests::real_hardware_is_readable`
- `model::tests::processes_rows_group_and_expand`
- `perf::tests::pdh_counters_work_and_system_info_is_sane`
- `startup::tests::reads_the_live_event_log`
- `jobs::tests::a_folder_cannot_be_moved_into_itself_through_a_junction_or_verbatim_prefix`
- `jobs::tests::a_move_with_a_folder_link_keeps_the_source`
- `recycle::tests::a_folder_with_a_junction_is_deleted_and_the_target_stays`
- `fly::tests::win_button_always_opens_start`
- `settings::tests::panel_first_frame_is_ready_before_the_bar_dispatches_other_work`
- `tests::switcher_close_preserves_selection_until_the_window_closes`
- `wmi::tests::reads_live_wmi`
- `svc::tests::reads_live_services`

</details>

Native retries queried system information and tested owned GUI/junction fixtures in separate temporary profiles. None ran an installer, registered a service, replaced the taskbar or changed the user's registry. Separate Windows checks covered Search's first-character interaction on a private desktop and the Settings theme painter in light/dark mode at 96, 144 and 192 DPI. They do not establish live installation, hardware compatibility or stable-release promotion.
