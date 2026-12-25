# Desktop measurements

[ElevenRust 0.8.24](https://github.com/swapnesia/elevenrust/tree/3ec2b00daae401574c01291fc083c9d3bf41da96) and [WinRust 0.8.9](https://github.com/HuhDept/WinRust/tree/6f872c92133b77398afc2f735e8564154928c98b) ran on Windows 11 Pro build 26300, Intel Core i7-12700KF, NTFS, GNU x64 Rust 1.101.0.

## What the numbers mean

[Process samples](timings.json) contain pairs of elapsed milliseconds and private resident bytes. Each row reports the median of seven launches after one discarded warmup per build. The runner rotates the starting build each round. A negative percentage means ElevenRust used less time or memory. The calculation is 100 × (ElevenRust median / baseline median − 1). Small differences can reverse between runs.

- **Launch** starts before CreateProcess and ends when the first visible window at least 220 × 150 pixels responds to WM_NULL. This excludes the shortcut or shell dispatch. Folder enumeration, image decoding or animation can still be in progress.
- **RAM** is the process unique set size (USS) one second after that response, in MiB (1,048,576 bytes). Shared pages, child processes, GPU allocations and background services are outside this measure. Adding the bars would not give total desktop RAM.
- **Environment** is a separate, non-interactive Win32 desktop with temporary profile paths. Visibility is a window flag. Focus changes and compositor waits can behave very differently here. These are controlled test results, not a prediction of click-to-screen latency. The installed shell redirects ordinary Windows launches, so stock app comparisons require a clean Windows session.
- **Open file** includes the host process. Windows uses GetOpenFileNameW via the WinRust test host, bypassing the Rust picker. Each Rust host calls its own picker with the same all-files filter. The Windows common dialog is distinct from File Explorer.

## Repeat the process test

Use a disposable Windows test account with Python 3.11, pywin32 and psutil. The runner terminates each child it creates after sampling. Use trusted builds only.

1. Create adjacent WinRust and ElevenRust directories under a results directory. Put rust-explorer.exe, wintools.exe, photoview.exe and rust-shortcuts.exe in each. ElevenRust files matched the published installer payload by SHA-256. Build WinRust from the linked revision with Cargo release settings, omitting the MSVC-only DELAYLOAD and delayimp linker arguments from plugins/wintools/build.rs for GNU.
2. In each checkout save [dialog.rs](dialog.rs) as plugins/rust-explorer/picker/examples/dialog.rs. Enable Win32_UI_Controls_Dialogs in the picker windows-sys features. Run cargo build --release -p winrust-picker --example dialog and copy the resulting dialog.exe into the matching directory.
3. From the ElevenRust root run the command below. The [runner](launch.py) creates 64 equal text files, opens one in Notepad, uses the folder for Explorer and both dialog types, and supplies the same PNG to both viewers.

~~~powershell
python docs/showcase/benchmarks/launch.py C:\bench\results assets/elevenrust-wallpapers/tones/01.png 7
~~~

## Start menu test

Start is part of the taskbar process. [Raw Start samples](start.json) are nanoseconds from an in-process test, with three warmups and 21 measured opens. The fixture preloads five synthetic apps and stock icons at 100% scaling. It times the Start toggle through UpdateWindow and GdiFlush, then destroys the panel outside the timed interval. This does not measure keyboard input, catalog loading, completion of the animation or an independent RAM footprint.

Append [the fixture](start.rs) to plugins/topbar/src/fly.rs in ElevenRust and plugins/topbar/src/fly/mod.rs in WinRust in disposable source copies. Build each with the following command and CARGO_PROFILE_TEST_DEBUG=0. Only the topbar package has the optimization override. These are test executables, so compare Start only against the same fixture.

~~~powershell
cargo test --locked --config profile.test.package.topbar.opt-level=3 --no-run --bin topbar -p topbar --message-format=json
~~~

Run each resulting test executable with arguments measure_start_open --test-threads=1 on a separate non-interactive desktop like the process runner. Set START_SAMPLES to an absolute output path for each run and use temporary profile paths. Both test suites ran while the application benchmark was active, so scheduling and graphics contention may affect the results.
