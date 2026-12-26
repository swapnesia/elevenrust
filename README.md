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

**Selected results with at least 5% less time or private RAM than WinRust 0.8.9.** Each chart ranks the largest savings first, using medians from the same Windows 11 PC. Shorter bars are better. Each comparison has its own scale.

### Filename search

![ElevenRust used 98.27% less time for a repeated query and 59.70% less with a new client.](docs/showcase/benchmarks/search-wins.svg)

The query matched 64 PDFs among 8,192 files. Both Rust engines used warm indexes. ElevenRust 0.8.24 could reuse the previous result for the repeated query. The Windows bar measures Win32 directory enumeration. Indexed Windows Search was disabled.

### Apps

![Compared with WinRust, File Explorer used 30.4% less launch time, Photo Viewer used 23.0% less RAM, and Calculator, Shortcuts and Notepad used 22.8%, 11.9% and 5.1% less launch time.](docs/showcase/benchmarks/app-wins.svg)

The [ElevenRust preview](https://github.com/swapnesia/elevenrust/tree/137349f933e5254360f016fc91053fa8e62e8bad) ran seven times per app after warmup. Launch timing ends when the window responds. All three photo viewers opened the same 4K image. We measured private RAM one second after the window responded.

**Windows** figures for Calculator, Notepad and Photos come from a separate run of Microsoft apps on Windows 11 with ElevenRust installed. The [420 ms Explorer reference](https://github.com/HuhDept/WinRust/blob/6f872c92133b77398afc2f735e8564154928c98b/README.md#benchmark) comes from a different machine, so it sits outside the bar scale. [Windows samples and conditions](docs/showcase/benchmarks/README.md#windows-apps)

### Start and taskbar

![ElevenRust used 28.1% less time to repaint Start and 10.0% less to repaint the taskbar.](docs/showcase/benchmarks/shell-wins.svg)

Each result covers 51 redraws of an already open surface. Start contained five apps. The 1920 × 48 taskbar had no live app or tray icons.

The Start and taskbar fixtures, Shortcuts settings and fresh search client are specific to the Rust implementations. These comparisons cover the two Rust builds only.

[Full desktop results and test method](docs/showcase/benchmarks/README.md) · [Search results and test method](docs/showcase/search/README.md)

## Setup and recovery

1. **First install** — Download the [latest launcher](https://github.com/swapnesia/elevenrust/releases/latest) and compare its SHA-256 with the matching manifest. Choose **Standalone apps** to start small. Review each component before installing.
2. **Update** — Open the installed ElevenRust launcher or press **F5**. Updates preserve settings and refresh managed components. Restart running apps and the taskbar to load new files. From 0.8.15 or 0.8.16, reopen the installed launcher after the first update.
3. **Try the shell** — Keep a recoverable snapshot before testing. [Native desktop compatibility](docs/native-desktop.md) keeps Windows Explorer in charge of desktop icons and menus.
4. **Switch back** — Choose **Restore Windows Desktop** in the launcher. Uninstall individual apps separately.

The updater verifies a project-signed manifest. The executable has no Windows Authenticode signature. Keep SmartScreen and Defender enabled. [Release process](docs/release-process.md)

## Development and support

[Build and test](docs/agents/build-and-test.md) · [Report an issue](https://github.com/swapnesia/elevenrust/issues/new/choose) · [Contributors](CONTRIBUTORS.md)

ElevenRust is an independent project based on [HuhDept/WinRust](https://github.com/HuhDept/WinRust). Neither Microsoft nor upstream WinRust publishes this build. [MIT](LICENSE-MIT) / [Apache-2.0](LICENSE-APACHE)
