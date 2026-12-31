<p><a href="https://github.com/swapnesia/elevenrust/releases/latest"><picture><source media="(max-width: 700px)" srcset="docs/showcase/ink/desktop-mobile.svg"><img width="100%" src="docs/showcase/ink/desktop.svg" alt="ElevenRust. Native Rust apps, taskbar and Start menu for Windows 11 x64. Open releases."></picture></a></p>

**[↓ Download for Windows x64](https://github.com/swapnesia/elevenrust/releases/latest/download/ElevenRust.exe)**　 [Changelog ↗](https://github.com/swapnesia/elevenrust/releases/latest)　 [Source ↗](https://github.com/swapnesia/elevenrust/tree/v0.8.27)　 [Filename search ↓](#filename-search)　 [Gallery ↓](#desktop-tour)　 [Benchmarks ↓](#performance)　 [Recovery ↓](#setup-and-recovery)

**First install?** Choose **Standalone apps** to keep Windows Explorer in charge. Shell replacement is experimental. Installing File search changes Windows indexing. [Check what changes first.](#what-changes-in-windows)

## Filename search

A repeated `*.pdf` query took **98.27% less time than WinRust** and **99.65% less time than Windows directory enumeration**. All three returned the same 64 matches from 8,192 files.

[![Repeated filename search: ElevenRust 0.0117 ms, WinRust 0.6778 ms, Windows directory enumeration 3.3343 ms.](docs/showcase/benchmarks/search-v0825.svg)](docs/showcase/search/README.md)

ElevenRust 0.8.24 reused a cached result. Both Rust indexes were warm. The Windows reference used Win32 file enumeration, **not indexed Windows Search**. [Method](docs/showcase/search/README.md) · [Raw samples](docs/showcase/search/samples.json) · [More benchmarks ↓](#performance)

## Desktop tour

[![Stillwater desktop with the ElevenRust Task Manager and File Explorer](docs/showcase/desktop.png)](docs/showcase/desktop.png)

**01　Stillwater**　 / 　[Open at 1920 × 1080](docs/showcase/desktop.png)

*ElevenRust 0.8.24 on Windows 11. This desktop composition pairs native window captures with sample data and an illustrated taskbar. [Capture notes](docs/showcase/validation.md)*

**02　Start · Search · Settings**　 / 　[Dark teal](docs/showcase/dark.png)　 [Light violet](docs/showcase/light.png)

[![Dark teal Start menu, a search for settings and the Settings home screen](docs/showcase/dark.png)](docs/showcase/dark.png)

[![The same three ElevenRust windows with a light violet accent](docs/showcase/light.png)](docs/showcase/light.png)

**03　Personalization**　 / 　[Color modes and accents](docs/showcase/appearance-native.png)

[![Personalization controls with light teal and dark violet selections](docs/showcase/appearance-native.png)](docs/showcase/appearance-native.png)

**04　System tools**　 / 　[Event Viewer and Calculator](docs/showcase/utilities.png)

[![Event Viewer showing a sample timeline beside Calculator with its expression history](docs/showcase/utilities.png)](docs/showcase/utilities.png)

**05　Everyday apps**　 / 　[Notepad and Media Player](docs/showcase/tools.png)

[![A tabbed note in light mode next to the dark media player](docs/showcase/tools.png)](docs/showcase/tools.png)

**06　Desktop wallpapers**　 / 　Select a wallpaper to open the 4K original.

<p><a href="assets/elevenrust-wallpapers/01.jpg"><img width="32.6%" src="assets/elevenrust-wallpapers/thumbs/01.jpg" alt="Silk Current"></a> <a href="assets/elevenrust-wallpapers/04.jpg"><img width="32.6%" src="assets/elevenrust-wallpapers/thumbs/04.jpg" alt="Portico"></a> <a href="assets/elevenrust-wallpapers/02.jpg"><img width="32.6%" src="assets/elevenrust-wallpapers/thumbs/02.jpg" alt="Paper Magnolia"></a><br><a href="assets/elevenrust-wallpapers/06.jpg"><img width="32.6%" src="assets/elevenrust-wallpapers/thumbs/06.jpg" alt="Kingfisher"></a> <a href="assets/elevenrust-wallpapers/03.jpg"><img width="32.6%" src="assets/elevenrust-wallpapers/thumbs/03.jpg" alt="Pearl Chamber"></a> <a href="assets/elevenrust-wallpapers/05.jpg"><img width="32.6%" src="assets/elevenrust-wallpapers/thumbs/05.jpg" alt="Stillwater"></a></p>

<details>
<summary><strong>Desktop shortcuts and examples</strong></summary>

### Open a workspace without duplicates

Press <kbd>Ctrl</kbd> + <kbd>Esc</kbd> with the ElevenRust taskbar active. Pin two desktop apps, then drag one onto the other. Right-click the group and choose **Launch missing apps**. If your editor is already open, only the other app starts. [Supported shortcuts](docs/launch-profiles.md)

### Find a PDF and read it in place

1. Open Search with <kbd>Alt</kbd> + <kbd>Space</kbd> and type `*.pdf`.

2. Press <kbd>Ctrl</kbd> + <kbd>Enter</kbd> to open the result's folder.

3. In ElevenRust File Explorer, select a local PDF and press <kbd>Space</kbd>. Turn pages with the arrow keys. Press <kbd>Esc</kbd> to return.

### Match the wallpaper to your accent

Choose **Settings → Personalization**, pick Light or Dark and set an accent. Apply a [built-in wallpaper](docs/showcase/wallpapers-4k.jpg) once. Leave **Match built-in wallpaper to theme** on to recolor it automatically. Personal photos and videos keep their original colors.

### Capture just the part you need

Right-click the ElevenRust taskbar, open **Settings → Screenshots**, and turn on **The key captures a region**. Press <kbd>PrtSc</kbd> if it is your screenshot key. Drag over the part you want, then mark it up. In 0.8.27, an interrupted or tiny replacement drag keeps the existing crop and annotations.

### Everyday apps

Filter **Event Viewer** by source, severity or event ID. Switch between the selected message and its XML without losing your place. In **Calculator**, try `2+3*4` and click **14** in the history to reuse it.

Edit multiple files in **Notepad** tabs. Open a video in **Media Player**, load subtitles and change playback speed.

</details>

<p><a name="performance"></a><a name="elevenrust-vs-winrust"></a><a href="docs/showcase/benchmarks/README.md#head-to-head-ranking"><picture><source media="(max-width: 700px)" srcset="docs/showcase/ink/results-mobile.svg"><img width="100%" src="docs/showcase/ink/results.svg" alt="ElevenRust vs WinRust 0.8.9. Nine of 19 tasks used at least 5% less time or private memory. Archived results, not a 0.8.27 benchmark."></picture></a><br><a href="docs/showcase/benchmarks/README.md#windows-apps"><picture><source media="(max-width: 700px)" srcset="docs/showcase/ink/windows-mobile.svg"><img width="100%" src="docs/showcase/ink/windows.svg" alt="Notepad launch and 4K Photo Viewer private memory: ElevenRust, WinRust and Windows 11."></picture></a></p>

<details>
<summary><strong>Numbers behind the charts · all nine wins, Windows references and trade-offs</strong></summary>

**Baseline: WinRust 0.8.9.** These are archived medians, not new measurements of 0.8.27. The desktop runs used [revision 137349f](https://github.com/swapnesia/elevenrust/tree/137349f933e5254360f016fc91053fa8e62e8bad). The search runs used ElevenRust 0.8.24.

**Nine of 19 comparisons** showed at least 5% less time or private memory before rounding. Repaint measures one frame of an already open panel. Both search indexes were warm, but only the repeat query could reuse a result.

| Task | ElevenRust | Baseline | Saved |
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

**Windows 11 references**

| Median | ElevenRust | Baseline | Windows 11 |
| :--- | ---: | ---: | ---: |
| Calculator · ms | **112.03** | 145.07 | 300.81 |
| Notepad · ms | **81.45** | 85.84 | 223.55 |
| Open file · ms | **43.44** | 45.62 | 400.07 |
| Photo Viewer · MiB | **30.04** | 38.99 | 60.17 |
| Open file · MiB | **3.82** | 3.89 | 10.21 |

**Launch time and memory trade-offs**

Photo Viewer used less memory in ElevenRust, but its window opened sooner in the baseline build. These four tasks have no matching Windows sample.

| Task | ElevenRust | Baseline |
| :--- | ---: | ---: |
| Photo Viewer launch | 34.87 ms | **28.62 ms** |
| Media Player launch | 51.50 ms | **48.91 ms** |
| Calculator private memory | 5.15 MiB | **4.98 MiB** |
| File Explorer private memory | 5.93 MiB | **5.90 MiB** |

Small differences can reverse between runs. The Microsoft apps ran in a separate interactive session. The file picker includes its host. Private memory covers one process, one second after its window responded.

[Filename search](#filename-search) shows the repeated request. A new client could not reuse the cached result.

[App measurements](docs/showcase/benchmarks/README.md) · [Launch](docs/showcase/blue/launch.svg) · [Memory](docs/showcase/blue/memory.svg) · [Search](docs/showcase/search/README.md) · [Repaint](docs/showcase/benchmarks/README.md#taskbar-and-start)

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

[0.8.27 integration notes](https://github.com/swapnesia/elevenrust/blob/v0.8.27/docs/winrust-0.9.1-integration.md) · [Build and test](docs/agents/build-and-test.md) · [Report an issue](https://github.com/swapnesia/elevenrust/issues/new/choose)

---

### Credits and license

ElevenRust is an independently maintained fork of [HuhDept/WinRust](https://github.com/HuhDept/WinRust). Original work © 2026 Lemxy. Thanks to the [contributors](CONTRIBUTORS.md).

This README was rewritten for ElevenRust. The project is available under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
