<p><a href="https://github.com/swapnesia/elevenrust/releases/latest"><picture><source media="(max-width: 700px)" srcset="docs/showcase/ink/desktop-mobile.svg"><img width="100%" src="docs/showcase/ink/desktop.svg" alt="ElevenRust. Native Rust apps, taskbar and Start menu for Windows 11 x64. Open releases."></picture></a><br><a name="performance"></a><a name="elevenrust-vs-winrust"></a><a href="docs/showcase/benchmarks/README.md#head-to-head-ranking"><picture><source media="(max-width: 700px)" srcset="docs/showcase/ink/results-mobile.svg"><img width="100%" src="docs/showcase/ink/results.svg" alt="ElevenRust vs WinRust 0.8.9. Nine of 19 tasks used at least 5% less time or private memory. Archived results, not a 0.8.27 benchmark."></picture></a><br><a href="docs/showcase/benchmarks/README.md#windows-apps"><picture><source media="(max-width: 700px)" srcset="docs/showcase/ink/windows-mobile.svg"><img width="100%" src="docs/showcase/ink/windows.svg" alt="Notepad launch and 4K Photo Viewer private memory: ElevenRust, WinRust and Windows 11."></picture></a><br><a href="docs/showcase/desktop.png"><picture><source media="(max-width: 700px)" srcset="docs/showcase/ink/demo-mobile.svg"><img width="100%" src="docs/showcase/ink/demo.svg" alt="Illustrated examples: press Alt + Space and type *.pdf, or choose region capture in taskbar settings and annotate an area with PrtSc."></picture></a></p>

**[↓ Download for Windows x64](https://github.com/swapnesia/elevenrust/releases/latest/download/ElevenRust.exe)**　 [Changelog ↗](https://github.com/swapnesia/elevenrust/releases/latest)　 [Source ↗](https://github.com/swapnesia/elevenrust/tree/v0.8.27)　 [Benchmarks ↗](docs/showcase/benchmarks/README.md)　 [Recovery ↓](#setup-and-recovery)

**First install?** Choose **Standalone apps** to keep Windows Explorer in charge. Shell replacement is experimental. Installing File search changes Windows indexing. [Check what changes first.](#what-changes-in-windows)

<details>
<summary><strong>Numbers behind the charts · all nine wins, Windows references and trade-offs</strong></summary>

These rankings use published samples, **not a new test of 0.8.27**. The app tests compare [ElevenRust revision 137349f](https://github.com/swapnesia/elevenrust/tree/137349f933e5254360f016fc91053fa8e62e8bad), WinRust 0.8.9 and Windows 11 Pro build 26300. The blue bars at the top show savings. In the three-way charts, shorter bars mean less time or memory.

**ElevenRust vs WinRust**

In **9 of 19 comparisons**, ElevenRust used at least 5% less time or private memory than WinRust 0.8.9. File Explorer opened in **123 ms instead of 176 ms**. The Start menu took **28.1% less time to repaint** an open panel, not to open it.

| Task | ElevenRust | WinRust | Saved |
| :--- | ---: | ---: | ---: |
| Repeat search | 11.7 µs | 677.8 µs | **98.3%** |
| Search, new client | 449.5 µs | 1,115.4 µs | **59.7%** |
| File Explorer launch | 122.705 ms | 176.361 ms | **30.4%** |
| Start menu repaint | 4.6345 ms | 6.4452 ms | **28.1%** |
| Photo Viewer private RAM | 30.04 MiB | 38.99 MiB | **23.0%** |
| Calculator launch | 112.034 ms | 145.073 ms | **22.8%** |
| Shortcuts launch | 25.927 ms | 29.421 ms | **11.9%** |
| Taskbar repaint | 2.3554 ms | 2.6168 ms | **10.0%** |
| Notepad launch | 81.448 ms | 85.838 ms | **5.1%** |


[Search](docs/showcase/search/README.md) used ElevenRust 0.8.24 with a warm index. Only the repeated query could reuse the previous result. [App](docs/showcase/benchmarks/README.md) and [repaint](docs/showcase/benchmarks/README.md#taskbar-and-start) tests used revision 137349f. Savings are based on unrounded medians, not overall PC speed.

### Launch

Opening the same text file in Notepad took **81.45 ms** in ElevenRust, **85.84 ms** in WinRust and **223.55 ms** in Windows. The timer stopped at the first responsive window.

[![Launch medians in milliseconds, ElevenRust / WinRust / Windows: Calculator 112.03 / 145.07 / 300.81, Notepad 81.45 / 85.84 / 223.55, Open file 43.44 / 45.62 / 400.07.](docs/showcase/blue/launch.svg)](docs/showcase/benchmarks/README.md#windows-apps)

The Windows Calculator and Notepad figures are references: packaged apps launched on an interactive desktop, while the Rust apps ran on a separate test desktop. **Open file** measures the file picker, not File Explorer.

### Memory

With the same 4K PNG open, ElevenRust Photo Viewer used **23.0% less private memory than WinRust** and **50.1% less than Microsoft Photos**. The measurement covers the window process, not total desktop or GPU memory.

[![Private memory in MiB, ElevenRust / WinRust / Windows: Photo Viewer 30.04 / 38.99 / 60.17, Open file 3.82 / 3.89 / 10.21.](docs/showcase/blue/memory.svg)](docs/showcase/benchmarks/README.md#what-the-numbers-mean)

<details>
<summary><strong>All three systems in numbers</strong> · smaller is better</summary>

| Median | ElevenRust | WinRust | Windows 11 |
| :--- | ---: | ---: | ---: |
| Calculator · ms | **112.03** | 145.07 | 300.81 |
| Notepad · ms | **81.45** | 85.84 | 223.55 |
| Open file · ms | **43.44** | 45.62 | 400.07 |
| Photo Viewer · MiB | **30.04** | 38.99 | 60.17 |
| Open file · MiB | **3.82** | 3.89 | 10.21 |

</details>

<details>
<summary><strong>Where WinRust won</strong> · launch time and memory trade-offs</summary>

Photo Viewer used less memory in ElevenRust, but WinRust opened its window sooner. These rows have no matching Windows sample.

| Task | ElevenRust | WinRust 0.8.9 |
| :--- | ---: | ---: |
| Photo Viewer launch | 34.87 ms | **28.62 ms** |
| Media Player launch | 51.50 ms | **48.91 ms** |
| Calculator private memory | 5.15 MiB | **4.98 MiB** |
| File Explorer private memory | 5.93 MiB | **5.90 MiB** |

Small differences can reverse between runs. [Every app and repaint test](docs/showcase/benchmarks/README.md#all-desktop-results) · [Process samples](docs/showcase/benchmarks/timings.json) · [Windows samples](docs/showcase/benchmarks/windows.json)

</details>

### Search

Run the same `*.pdf` query twice. On the second request, ElevenRust can reuse the result. In this test, all three paths returned the same 64 files.

[![Repeated PDF filename match: ElevenRust 0.0117 ms, WinRust 0.6778 ms, Windows directory enumeration 3.3343 ms.](docs/showcase/blue/search.svg)](docs/showcase/search/README.md)

This test used ElevenRust **0.8.24** and WinRust **0.8.9** with warm indexes. A fresh client took **0.4495 ms** and **1.1154 ms** respectively. The Windows reference reads the directory directly. It does **not** measure indexed Windows Search, UI or startup. [Reproduce the test](docs/showcase/search/README.md#reproduce) · [Raw samples](docs/showcase/search/samples.json)

</details>

<a name="desktop-tour"></a>

<details>
<summary><strong>Desktop tour · screenshots, shortcuts and examples</strong></summary>

[![Task Manager and File Explorer over the Stillwater wallpaper](docs/showcase/desktop.png)](docs/showcase/desktop.png)

*English gallery, 0.8.24. The composition uses captured windows, sample data and an illustrated taskbar. [Capture notes](docs/showcase/validation.md)*

### Open a workspace without duplicates

Press <kbd>Ctrl</kbd> + <kbd>Esc</kbd> with the ElevenRust taskbar active. Pin two desktop apps, then drag one onto the other. Right-click the group and choose **Launch missing apps**. If your editor is already open, only the other app starts. [Supported shortcuts](docs/launch-profiles.md)

![Start, Search and Settings in dark teal](docs/showcase/dark.png)

### Find a PDF and read it in place

1. Open Search with <kbd>Alt</kbd> + <kbd>Space</kbd> and type `*.pdf`.
2. Press <kbd>Ctrl</kbd> + <kbd>Enter</kbd> to open the result's folder.
3. In ElevenRust File Explorer, select a local PDF and press <kbd>Space</kbd>. Turn pages with the arrow keys. Press <kbd>Esc</kbd> to return.

### Match the wallpaper to your accent

Choose **Settings → Personalization**, pick Light or Dark and set an accent. Apply a [built-in wallpaper](docs/showcase/wallpapers-4k.jpg) once. Leave **Match built-in wallpaper to theme** on to recolor it automatically. Personal photos and videos keep their original colors.

<details>
<summary>See the same three windows in light violet</summary>

![Start, Search and Settings in light violet](docs/showcase/light.png)

</details>

### Capture just the part you need

Right-click the ElevenRust taskbar, open **Settings → Screenshots**, and turn on **The key captures a region**. Press <kbd>PrtSc</kbd> if it is your screenshot key. Drag over the part you want, then mark it up. In 0.8.27, an interrupted or tiny replacement drag keeps the existing crop and annotations.

### Everyday apps

Filter **Event Viewer** by source, severity or event ID. Switch between the selected message and its XML without losing your place. In **Calculator**, try `2+3*4` and click **14** in the history to reuse it.

![Event Viewer with a selected item next to Calculator and its history](docs/showcase/utilities.png)

<details>
<summary>Notepad and Media Player</summary>

Edit multiple files in **Notepad** tabs. Open a video in **Media Player**, load subtitles and change playback speed.

![Tabbed Notepad with sample project notes and the dark Media Player window](docs/showcase/tools.png)

</details>

</details>

<a name="what-changes-in-windows"></a>

<details>
<summary><strong>What changes in Windows · component by component</strong></summary>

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

</details>

<a name="setup-and-recovery"></a>

**Setup and recovery**

1. **First install**. Download the [latest launcher](https://github.com/swapnesia/elevenrust/releases/latest) and compare its SHA-256 with the matching manifest. Choose **Standalone apps** to start small. Review each component before installing.
2. **Update**. Open the installed ElevenRust launcher or press **F5**. Updates preserve settings and refresh managed components. Restart running apps and the taskbar to load new files. From 0.8.15 or 0.8.16, reopen the installed launcher after the first update.
3. **Try the shell**. Keep a recoverable snapshot before testing. [Native desktop compatibility](docs/native-desktop.md) keeps Windows Explorer in charge of desktop icons and menus.
4. **Switch back**. Choose **Restore Windows Desktop** in the launcher. Uninstall individual apps separately.

The updater verifies a project-signed manifest. The executable has no Windows Authenticode signature. Keep SmartScreen and Defender enabled. [Release process](docs/release-process.md)

**Development and support**

[0.8.27 integration notes](https://github.com/swapnesia/elevenrust/blob/v0.8.27/docs/winrust-0.9.1-integration.md) · [Build and test](docs/agents/build-and-test.md) · [Report an issue](https://github.com/swapnesia/elevenrust/issues/new/choose) · [Contributors](CONTRIBUTORS.md)

ElevenRust is an independent project based on [HuhDept/WinRust](https://github.com/HuhDept/WinRust). Neither Microsoft nor upstream WinRust publishes this build. [MIT](LICENSE-MIT) / [Apache-2.0](LICENSE-APACHE)
