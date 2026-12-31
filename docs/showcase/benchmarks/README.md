# Desktop measurements

[Source preview 137349f](https://github.com/swapnesia/elevenrust/tree/137349f933e5254360f016fc91053fa8e62e8bad), [ElevenRust 0.8.24](https://github.com/swapnesia/elevenrust/tree/3ec2b00daae401574c01291fc083c9d3bf41da96) and [WinRust 0.8.9](https://github.com/HuhDept/WinRust/tree/6f872c92133b77398afc2f735e8564154928c98b) ran on Windows 11 Pro build 26300, Intel Core i7-12700KF, NTFS, GNU x64 Rust 1.101.0.

## All desktop results

The [three-way charts](../../../README.md#launch) compare tasks with results for all three systems on the same PC. Windows app activation differs from launching the Rust programs. The separate File Explorer reference used different hardware and is not ranked. The charts below include all measured apps and both repaint tests.

![All launch times](launch.svg)
![All private memory measurements](memory.svg)
![Full repaint comparison](shell.svg)

## Head-to-head ranking

The [WinRust rankings](../../../README.md#elevenrust-vs-winrust) include every archived pair with at least 5% savings. The 19 comparisons are seven launch times, seven private memory measurements, Start opening, two repaints and two [filename searches](../search/README.md). Each metric counts once. Windows reference values do not enter this ranking.

For each pair, compute `100 × (WinRust median − ElevenRust median) / WinRust median` in the original units. Filter and sort before rounding. For example, the Open file dialog saves 4.78% on launch and misses the cutoff. Notepad saves 5.11% and qualifies. The cutoff is descriptive, not a statistical significance test.

## What the numbers mean

[Process samples](timings.json) contain pairs of elapsed milliseconds and private resident bytes. Each row reports the median of seven launches after one discarded warmup per build. The runner rotates the starting build each round. In the raw data, ElevenRust is the preview and Previous is the published 0.8.24 build. A negative percentage means ElevenRust used less time or memory. The calculation is 100 × (ElevenRust median / baseline median − 1). Small differences can reverse between runs.

- **Launch** starts before CreateProcess and ends when the first visible window at least 220 × 150 pixels responds to WM_NULL. This excludes the shortcut or shell dispatch. Folder enumeration, image decoding or animation can still be in progress.
- **RAM** is the process unique set size (USS) one second after that response, in MiB (1,048,576 bytes). Shared pages, child processes, GPU allocations and background services are outside this measure. Adding the bars would not give total desktop RAM.
- **Environment** is a separate, non-interactive Win32 desktop with temporary profile paths. Visibility is a window flag. Focus changes and compositor waits can behave very differently here. These are controlled test results, not a prediction of click-to-screen latency. The installed shell redirects ordinary Windows launches. The Microsoft app samples below use package activation in a separate session.
- **Open file** includes the host process. Windows uses GetOpenFileNameW via the WinRust test host, bypassing the Rust picker. Each Rust host calls its own picker with the same all-files filter. The Windows common dialog is distinct from File Explorer.

## Windows apps

[Windows samples](windows.json) came from the original Microsoft packages on Windows 11 build 26300 with ElevenRust installed. Each series excludes one warmup and contains seven observations. These are reference measurements from an interactive desktop. The Rust process runs used a separate non-interactive desktop. The homepage shows the percentage reduction against the indicated baseline, calculated as 100 × (1 − ElevenRust median / baseline median). Activation, scheduling and window hosting differ across desktops.

| Application | Version | Measurement | Median |
| --- | --- | --- | ---: |
| Windows Calculator | 11.2607.0.0 | Package activation to responsive host frame | 300.81 ms |
| Windows Notepad | 11.2609.11.0 | Package activation to responsive document window | 223.55 ms |
| Microsoft Photos | 2608.1401.21.0 | Window process private RAM | 60.17 MiB |

Calculator and Notepad samples are milliseconds. Both used IApplicationActivationManager.ActivateApplication with the packaged app ID. The timer stopped after a visible window of at least 220 × 150 pixels acknowledged WM_NULL. Calculator used the frame containing its CoreWindow. Notepad used the document window for the same 1,536-byte text fixture as the Rust test, including when a child process owned it.

Photos samples are bytes of unique resident memory one second after the viewer responded. The ms-photos viewer protocol opened the same 3840 × 2160 PNG. The test verified the filename in the title and measured only the window process. Photos can retain background processes across activations.

The [upstream Explorer measurement](https://github.com/HuhDept/WinRust/blob/6f872c92133b77398afc2f735e8564154928c98b/README.md#benchmark) is a five-run median on Windows 11 IoT Enterprise build 26300. It uses different hardware and an independently defined folder-opening test. The starred percentage compares the published median with the preview median. It does not isolate the effect of switching shells on identical hardware.

## Repeat the process test

Use a disposable Windows test account with Python 3.11, pywin32 and psutil. The runner terminates each child it creates after sampling. Use trusted builds only.

1. Create adjacent WinRust, Previous and ElevenRust directories under a results directory. Put rust-explorer.exe, wintools.exe and photoview.exe in each. Previous uses the published 0.8.24 payload verified by SHA-256. Build the preview with cargo build --locked --release -p rust-explorer -p photoview -p wintools. Put rust-shortcuts.exe in WinRust and ElevenRust only. Shortcuts and the file picker were unchanged from 0.8.24 and reused those binaries for the preview. Build WinRust from the linked revision with Cargo release settings, omitting the MSVC-only DELAYLOAD and delayimp linker arguments from plugins/wintools/build.rs for GNU.
2. In each checkout save [dialog.rs](dialog.rs) as plugins/rust-explorer/picker/examples/dialog.rs. Enable Win32_UI_Controls_Dialogs in the picker windows-sys features. Run cargo build --release -p winrust-picker --example dialog and copy the resulting dialog.exe into the matching directory.
3. From the ElevenRust root run the command below. The [runner](launch.py) creates 64 equal text files, opens one in Notepad, uses the folder for Explorer and both dialog types, and supplies the same PNG to both viewers.

~~~powershell
python docs/showcase/benchmarks/launch.py C:\bench\results assets/elevenrust-wallpapers/tones/01.png 7
~~~

## Taskbar and Start

[Shell samples](start.json) contain three arrays of raw nanoseconds for each build, in this order.

1. **Start open** measures the toggle through UpdateWindow and GdiFlush. Three warmups precede seven opens. Closing and destroying the window happen outside the timer. Both builds encounter a roughly two-second delay on this non-interactive desktop. These samples cannot predict interactive opening time.
2. **Taskbar repaint** measures a full call to the taskbar paint routine plus GdiFlush on a 1920 × 48 test window without live app or tray content.
3. **Start repaint** measures a synchronous redraw and GdiFlush on the last open Start panel with five fixture apps and stock icons.

The repaint chart uses 51 samples after four warmups per surface at 100% scale. It excludes input, composition, live app discovery, background services and animation completion. The test executable shares memory across both surfaces, so the RAM chart omits them. This benchmark never registers a shell or starts another taskbar.

Append [the fixture](start.rs) to plugins/topbar/src/fly.rs in the preview and plugins/topbar/src/fly/mod.rs in WinRust in disposable source copies. Set CARGO_PROFILE_TEST_DEBUG=0 and run the command below. Only topbar gets the optimization override. Use the same test profile for both versions.

~~~powershell
cargo test --locked --config profile.test.package.topbar.opt-level=3 --no-run --bin topbar -p topbar --message-format=json
~~~

Run each resulting test executable with arguments measure_start_open --test-threads=1 on a separate non-interactive desktop like the process runner. Set START_SAMPLES to an absolute output path for each run and use temporary profile paths. Store the two arrays of results under WinRust and ElevenRust in start.json. Run [charts.py](charts.py) with Python 3.11 to regenerate the full charts and legacy highlights from the desktop and search JSON files.

Run [the README chart renderer](../blue/render.py) with Python 3.11 or newer to rebuild the four blue charts from the archived JSON files. It needs only the standard library.
