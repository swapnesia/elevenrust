# ElevenRust Desktop

![ElevenRust's four-pane mark over a dark blue fold](docs/showcase/masthead.svg)

A native Windows 11 shell and desktop toolkit built in Rust and Win32. Use the standalone apps, or try the optional desktop shell with its own taskbar, Start menu and file search.

[Latest Windows x64 release](https://github.com/swapnesia/elevenrust/releases/latest) | [Get started](#get-started) | [Appearance](#appearance) | [Build and verify](docs/showcase/validation.md)

## See it in use

[![Light and dark ElevenRust Personalization with teal and purple accents](docs/showcase/appearance-native.png)](docs/showcase/appearance-native.png)

Native Windows rendering of ElevenRust 0.8.18 with sample data, not a design mockup or a capture of a live shell installation.

<details>
<summary>More native screenshots: Start, Search, and Settings</summary>

![Start menu in light and dark mode](docs/showcase/start-native.png)

![Standalone Search in light and dark mode](docs/showcase/search-native.png)

![Settings in light and dark mode](docs/showcase/settings-native.png)

</details>

| Component | What it does |
| --- | --- |
| Desktop | Start menu, taskbar, tray and quick controls for sound and network. |
| Search and files | Find apps, files and commands from the taskbar. Tabbed File Explorer and a separate Recycle Bin. |
| System tools | Task Manager, read-only storage analysis, photo viewer and a shortcut editor. |
| Appearance | Light and Dark modes, instant accent switching and six original 4K wallpapers. |

## Get started

**Already installed?** Open ElevenRust from Start. The launcher checks for the newest stable signed update on every launch, or when you press **F5**. It updates only managed components already installed. The new launcher takes over the window after a successful update. If you are coming from 0.8.15 or 0.8.16, reopen it once after the first update. Open apps keep running and load new files on their next launch.

**New installation?** Download `ElevenRust.exe` from the [official release](https://github.com/swapnesia/elevenrust/releases/latest), verify the published SHA-256, and review the component plan. Select **Standalone apps** to keep your current Windows shell. Full shell replacement and recovery are experimental; use a saved snapshot when testing them. **Restore Windows Desktop** is separate from uninstalling the apps.

The updater verifies a signed package manifest. The executable is not Authenticode-signed; do not disable Windows protection to run it. See [release verification and recovery](docs/showcase/validation.md).

**Command Prompt.** With Accessories installed, type `cmd` in ElevenRust Search or Run, use the taskbar Terminal action, or open a command prompt in an Explorer folder. The accent-colored header belongs to ElevenRust; the session runs the genuine Windows command interpreter in your configured console host. Pins keep their priority in Search. Explicit `cmd.exe`, scripts, administrator actions and Windows Terminal remain available as before.

## Appearance

Open **Settings > Personalization**. Choose **Light** or **Dark**, then select an accent swatch, follow the system accent, or pick a custom color. ElevenRust updates the window backgrounds, cards, search fields and menus without a separate Apply button. Taskbar layout is a separate setting.

[![Six original wallpaper designs in their original colors](docs/showcase/wallpapers-4k.jpg)](docs/showcase/wallpapers-4k.jpg)

**Match built-in wallpaper to theme** is on by default. Choose a built-in wallpaper and apply it once. After that, changing the mode or accent updates that same image automatically. Turn the switch off to keep the current colors. A personal picture, a video background or a multi-monitor arrangement is left alone. Windows-owned dialogs and notifications keep their own appearance.

## Help and source

- [Report a problem or suggest a change](https://github.com/swapnesia/elevenrust/issues/new/choose). Include your Windows build, display scaling and steps to reproduce.
- [Build and test](docs/agents/build-and-test.md) | [Release process](docs/release-process.md) | [Windows desktop compatibility](docs/native-desktop.md)

ElevenRust is independent software based on [HuhDept/WinRust](https://github.com/HuhDept/WinRust), not an official WinRust or Microsoft release. See [upstream credits](CONTRIBUTORS.md) and the [MIT](LICENSE-MIT) / [Apache-2.0](LICENSE-APACHE) licenses.
