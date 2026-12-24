# ReShell roadmap

ReShell replaces frequently used PowerShell and Python scripts with small Rust executables. Good candidates spend time starting the interpreter, parsing, walking files or reading logs. A rewrite will not make a network request or an external program finish sooner.

## What has been tested

| Component | Evidence | Not yet verified |
| --- | --- | --- |
| CLI | The `ReShell/` Cargo project builds a roughly 330 KB executable; subcommands live in `src/`. | Shared logging, `bench.ps1` and a standalone launcher card are pending. |
| `reshell saver on/off` | The GUID parser passed its test. In 15 runs on November 15, 2026, ReShell took about 19 ms to launch versus 340 ms for `powershell -NoProfile` with `Add-Type`. | These are startup times, not full command times. ReShell still calls `powercfg` externally. Stopping launchers and changing the power plan or display refresh rate were not tested on a live system. |
| `reshell hotkeys` | Builds; the registry parser passed its test. | Not tested on a live system. Stop the old `desktop-hotkeys.ps1` before testing so both hooks do not fire. |
| Launcher packaging | As of November 15, 2026, the launcher embeds `payload\reshell.exe`. The topbar installer places it in `Program Files\topbar`, registers `reshell` under the current user's Run key and starts it. Removing topbar removes it. With no arguments, ReShell runs `hotkeys`. | Installation through the launcher was not tested in that report. |

## How to choose a replacement

Keep the script beside its replacement until verification is complete. Preserve its arguments and behavior unless a difference is documented. Use one executable per script or one subcommand of `reshell.exe`. Package it through `plugin-launcher`, like rust-search and rtaskmgr-win32, so users can install it and roll it back.

Starting Windows PowerShell can take over 300 ms, particularly if `Add-Type` compiles C# on each run. The original roadmap targets 10-100x faster file traversal and parsing where these operations dominate. This range is not a measured result for ReShell. Record a before-and-after measurement for each replacement.

## Phase 0: Foundation

1. Build one executable with `reshell <command> [arguments]`. Match the other plugins: static CRT, `opt-level=3`, LTO and `panic=abort`.
2. Use the `windows` crate for Win32 calls. Log to `%LOCALAPPDATA%\reshell\log.txt` and save the previous state before changing system settings.
3. Benchmark the script and its replacement with `scripts/bench.ps1`, using `hyperfine` or 20 runs with `Measure-Command`. Write the results to `BENCH.md`.
4. Add a ReShell card with install and uninstall actions to `plugin-launcher` and list the payload in `payload.txt`.

## Phase 1: Replace two existing scripts

- **Power saver:** Replace `SuperSaver.ps1` with `reshell saver on` and `reshell saver off`. The design covers the power plan, refresh rate (`EnumDisplaySettings` / `ChangeDisplaySettings`) and brightness. The implementation sets brightness in the power plan via `powercfg`, not WMI. Turning the saver off restores the Balanced plan instead of forcing brightness to 70. The previous refresh rate is kept in `%LOCALAPPDATA%\reshell\saver_hz.txt`, not in `%TEMP%`.
- **Desktop shortcuts:** Replace `desktop-hotkeys.ps1` with a background Rust process using `SetWindowsHookEx`. The design maps Win+1/2/3 to a desktop and Win+backtick to the previous desktop, without keeping a PowerShell process (reported at roughly 60-100 MB) resident for one hook. The initial design considered the undocumented `IVirtualDesktopManagerInternal` interface with a Windows-build-specific GUID table. Instead, the implementation reads the current desktop and desktop count from `...\Explorer\VirtualDesktops` and sends Ctrl+Win+Left/Right the required number of times. This avoids a dependency on a private COM interface, but requires enabled Windows shortcuts and goes through the desktop-switch animation.
- Benchmark both replacements in `BENCH.md`. Retire the scripts only after a week of trouble-free daily use.

## Phase 2: Utilities, added as needed

| Proposed command | Scope |
| --- | --- |
| `reshell clean` | Preview files and space before cleaning temporary files, browser caches, `SoftwareDistribution\Download` and dumps. Ask for confirmation and use the Recycle Bin by default. |
| `reshell du <path>` | Calculate folder sizes from the NTFS Master File Table (MFT), reusing the reader in rust-search. |
| `reshell log <file-or-channel>` | Tail and filter logs. For Windows Event Log channels, use `EvtQuery` instead of `Get-WinEvent`. |
| `reshell startup` | List and disable startup entries in Run keys, the Startup folder, scheduled tasks and services. Save the previous state. |

Consider other local scripts that run more than once a day or take longer than a second.

## Phase 3: Reversible system settings

The proposed `reshell tweak` supports `list`, `apply <name>`, `revert <name>` and `status`. Candidates include telemetry services, background apps, animations and Game DVR. Document the key or service for each change, save its previous value **before** applying it, and specify how to measure the effect. Exclude tweaks without a measurable benefit.

Compare boot times from `Microsoft-Windows-Diagnostics-Performance`, memory usage after startup and process counts. Record the before-and-after results in `BENCH.md`. Integrate with the launcher's **Revert all** action.

## Phase 4: Evaluate background processes individually

Candidates include Widgets, background OneDrive processes and unneeded Xbox or Edge update services. These are proposals, not changes that ReShell makes today. Consider a component only if its CPU or memory cost is measurable on a clean system and disabling it is reversible. If its function is still needed, evaluate a lightweight replacement separately.

## Follow-up and limits

- Call ReShell directly from shortcuts and scheduled tasks instead of `powershell -c`. Use the Windows subsystem for background commands that should not show a console.
- Add quiet operation and support for `plugin-launcher install reshell --yes`. Test on a clean Windows 11 virtual machine.
- System tweaks require administrator access. Hotkeys and the saver generally do not, although some policies restrict power-plan changes.
- Private virtual desktop COM interfaces can change between Windows builds. Reconsider dependencies on them before adding new desktop features.
