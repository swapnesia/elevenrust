# ElevenRust Desktop

**A native Rust desktop for Windows 11.** Start with a single app or replace the taskbar, Start menu and desktop together. Keep your existing Windows installation.

**[Download ElevenRust.exe · Windows x64](https://github.com/swapnesia/elevenrust/releases/latest/download/ElevenRust.exe)**　 [Release notes](https://github.com/swapnesia/elevenrust/releases/latest)　 [What changes](#what-changes-in-windows)　 [Benchmarks](#performance)　 [Setup and recovery](#setup-and-recovery)

[![Task Manager and File Explorer in the dark teal theme over Stillwater](docs/showcase/desktop.png)](docs/showcase/desktop.png)

*ElevenRust 0.8.24 · Stillwater in teal. The desktop composition combines fresh English window captures with sample processes and folders. The taskbar is illustrated.*

## From Start to your files

Press **Ctrl+Esc** to open Start. Pin apps together, right-click a group and choose **Launch missing apps** to open just the ones you still need. [See which shortcuts qualify](docs/launch-profiles.md).

![Dark teal Start, search results for Settings and the Settings home page](docs/showcase/dark.png)

Press **Alt+Space** to find apps, commands and files. Open **File Explorer** with **Win+E** in shell mode. Select a local PDF and press **Space** to preview it, use the arrow keys to turn pages and press **Esc** to return. If a file is busy, choose **Who is using this file?** to identify the app holding it open.

### The same desktop in daylight

![Light violet Start, Search and Settings with the same layout](docs/showcase/light.png)

In **Settings → Personalization**, choose Light or Dark and an accent. Apply a [built-in wallpaper](docs/showcase/wallpapers-4k.jpg) once and leave **Match built-in wallpaper to theme** on to recolor it with the desktop. Personal photos and video backgrounds keep their colors.

## Everyday apps

**Event Viewer** keeps the selected event beside the activity feed. Filter by source, severity or event ID, then switch between the message and XML. **Calculator** keeps a history of expressions and results. Click an answer to reuse it.

![Event Viewer inspecting a sample event next to Calculator with three calculations in history](docs/showcase/utilities.png)

**Notepad** opens documents in tabs. **Media Player** opens audio and video files and supports subtitles and playback speed controls.

![Tabbed Notepad with sample project notes and the dark Media Player window](docs/showcase/tools.png)

[How the English gallery was captured](docs/showcase/validation.md)

## What changes in Windows

Choose components in the installer. The desktop replacement is experimental. Some individual components also change Windows defaults.

| Windows surface | What ElevenRust provides | What changes when selected |
| --- | --- | --- |
| Desktop and folder windows | Desktop icons, tabs, previews, file operations and saved icon layouts | **File manager** runs alongside Explorer. **Explorer replacement** takes over the desktop and folder launches. |
| Taskbar and Start | Pinned groups, tray, clock, quick controls and window switching | The ElevenRust taskbar hides the stock bar. **Ctrl+Esc** opens Start. |
| Clipboard, Run and capture | Clipboard history, a Run panel and region capture | The replacement shell handles supported shortcuts such as **Win+V** and **Win+R**. |
| Windows Search | NTFS filename index and app launcher | Installing **File search** disables WSearch and blocks SearchHost. Windows features that depend on indexing can be affected. |
| Task Manager | Processes, performance, startup apps and services | **Ctrl+Shift+Esc** and **taskmgr.exe** open the Rust app. |
| Settings and shortcuts | Display, audio, network, appearance and shortcut preferences | **Win+I** opens ElevenRust Settings with the taskbar installed. Some operations still use Windows dialogs. |
| Notepad and Calculator | Tabbed editor, standard, scientific, programmer and conversion modes | Accessories redirect the supported Windows launches. |
| Administrative tools | Registry Editor, Event Viewer, Device Manager and Disk Management | Accessories redirect supported tools and consoles. Registry and disk operations affect the real system. |
| Photos and media | Photo Viewer with folder navigation, plus Media Player | Photo Viewer appears in **Open with**. Choose your default separately. Accessories redirect supported Media Player launches. |
| Command Prompt | A themed entry point from Search, Run and Explorer | Windows still runs the command interpreter and scripts. |
| Notifications | Notification center, themed preview and messages from ElevenRust tools | The portable build does not mirror third-party banners. [Permissions and delivery](docs/notification-delivery.md) |
| Disk usage | A treemap of file and folder sizes | Disk Analysis adds a standalone shortcut and needs administrator access. |

**Optional cleanup tools** are separate from the desktop. **Turn off the junk** changes policies and services. **Remove apps** can permanently remove bundled apps for all users and from the Windows image. Restoring the desktop does not reverse that removal.

## Performance

### App launch and RAM

**Preview** refers to [source build 137349f](https://github.com/swapnesia/elevenrust/tree/137349f933e5254360f016fc91053fa8e62e8bad). We ran the preview, 0.8.24 and WinRust 0.8.9 on the same Windows 11 PC, rotating the launch order. Each result is the median of seven runs after warmup.

![App launch times in milliseconds. File Explorer took 122.70 ms in the preview, 176.36 ms in WinRust and 171.38 ms in ElevenRust 0.8.24.](docs/showcase/benchmarks/launch.svg)

**File Explorer** responds in 122.70 ms in this test, taking 30.4% less time than WinRust. The window can respond while a folder is still loading or a photo is decoding. Each row has its own scale. Small differences can reverse on another run.

![Private RAM by process. Photo Viewer used 30.04 MiB in the preview, 38.99 MiB in WinRust and 38.62 MiB in 0.8.24.](docs/showcase/benchmarks/memory.svg)

**Photo Viewer** uses 23.0% less private RAM than WinRust with the same 4K image. Its window took 34.87 ms to respond versus 28.62 ms in WinRust. The preview keeps three color bytes per pixel after compositing transparency. **Notepad** went from 14.78 to 5.18 MiB compared with 0.8.24. RAM is measured one second after the window responds and excludes shared pages, GPU memory and background services.

### Taskbar and Start

![Median full repaint time for a 1920 × 48 taskbar and Start with five apps, in milliseconds.](docs/showcase/benchmarks/shell.svg)

These are **repaint times** for windows that are already open. Both surfaces share a process. The fixture draws the taskbar without live apps or tray icons and draws Start with five preloaded apps.

The separate Start opening test took 2,015.62 ms in the preview and 2,021.37 ms in WinRust. Both consistently waited about two seconds on the non-interactive desktop. This test cannot establish how quickly Start appears after a real key press.

### Windows comparison

The **Open file** dialog was available in all three implementations. The installed shell redirects other stock applications, so their native Windows timings remain unmeasured.

| Open file · 64 files | Windows 11 common dialog | WinRust | Preview | Preview vs Windows |
| --- | ---: | ---: | ---: | ---: |
| Time to respond | 400.06 ms | 45.62 ms | 43.44 ms | 89.1% less time |
| Private RAM including host | 10.21 MiB | 3.89 MiB | 3.82 MiB | 62.6% less RAM |

[Method and build details](docs/showcase/benchmarks/README.md) · [Launch and RAM samples](docs/showcase/benchmarks/timings.json) · [Taskbar and Start samples](docs/showcase/benchmarks/start.json)

### Filename search

How long does it take to find the same 64 PDFs again? ElevenRust 0.8.24 can reuse a ranked filename page when the client, query and index are unchanged.

![Repeated query median time on Windows 11. Win32 directory enumeration took 3.3343 ms, WinRust 0.6778 and ElevenRust 0.0117.](docs/showcase/search/latency.svg)

**Scope matters.** Windows enumerated a local NTFS folder with the Win32 API. Both Rust engines used prebuilt in-memory indexes. Windows Search was disabled. These figures measure a repeated filename query only, excluding index construction, IPC and drawing the window.

With a **new client** on each query, the median was **0.4495 ms** for ElevenRust and **1.1154 ms** for WinRust. The cache benefit depends on repeating a query before the index changes. [Method, raw samples and reproduction steps](docs/showcase/search/README.md)

## Setup and recovery

1. **First install** — Download the [latest launcher](https://github.com/swapnesia/elevenrust/releases/latest) and compare its SHA-256 with the matching manifest. Choose **Standalone apps** to start small. Review each component before installing.
2. **Update** — Open the installed ElevenRust launcher or press **F5**. Updates preserve settings and refresh managed components. Restart running apps and the taskbar to load new files. From 0.8.15 or 0.8.16, reopen the installed launcher after the first update.
3. **Try the shell** — Keep a recoverable snapshot before testing. [Native desktop compatibility](docs/native-desktop.md) keeps Windows Explorer in charge of desktop icons and menus.
4. **Switch back** — Choose **Restore Windows Desktop** in the launcher. Uninstall individual apps separately.

The updater verifies a project-signed manifest. The executable has no Windows Authenticode signature. Keep SmartScreen and Defender enabled. [Release process](docs/release-process.md)

## Development and support

[Build and test](docs/agents/build-and-test.md) · [Report an issue](https://github.com/swapnesia/elevenrust/issues/new/choose) · [Contributors](CONTRIBUTORS.md)

ElevenRust is an independent project based on [HuhDept/WinRust](https://github.com/HuhDept/WinRust). Neither Microsoft nor upstream WinRust publishes this build. [MIT](LICENSE-MIT) / [Apache-2.0](LICENSE-APACHE)
