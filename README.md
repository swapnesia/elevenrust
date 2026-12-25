# ElevenRust Desktop

![ElevenRust four-pane mark on a blue fold](docs/showcase/masthead.svg)

ElevenRust is a set of native Rust apps for Windows 11. Use the tools you want alongside the regular Windows desktop, or try the optional shell for an ElevenRust taskbar, Start menu and Search.

**[Download ElevenRust.exe for Windows x64](https://github.com/swapnesia/elevenrust/releases/latest/download/ElevenRust.exe)** · [Latest release notes and checksums](https://github.com/swapnesia/elevenrust/releases/latest) · [Build from source](docs/agents/build-and-test.md)

## Install or update

- **First install:** Download the launcher above and compare its SHA-256 with the release notes. Open it, choose **Standalone apps**, then review the selected components. You do not need to replace the Windows shell to use the apps.
- **Already installed:** Open **ElevenRust** from Start, not an old installer in Downloads. The installed launcher checks for a signed stable update each time it opens; **F5** checks again. Updates replace the managed components you already have and preserve your settings. Reopen an app that was running to load its new version. If upgrading from 0.8.15 or 0.8.16, reopen the installed launcher once after the first update.
- **Trying the shell:** Full shell replacement and recovery are experimental. Keep a recoverable snapshot before testing. **Restore Windows Desktop** and uninstalling the apps are separate actions. [Native desktop compatibility](docs/native-desktop.md) explains how to keep Explorer in charge of desktop icons and menus.

The updater verifies a project-signed package manifest. That is **not** a Windows Authenticode signature: the executable is not Authenticode-signed. Do not disable SmartScreen or Defender. [Package verification](docs/showcase/validation.md) · [Release process](docs/release-process.md)

## Inside the desktop

| Component | What you can do |
| --- | --- |
| Start, taskbar and Search | Press **Ctrl+Esc** to open ElevenRust Start when its taskbar is running. Find apps, files or commands from Search. **Ctrl+Shift+Esc** stays separate. |
| File Explorer | Browse folders in tabs, preview a local PDF with **Space**, or ask **Who is using this file?** from its context menu. |
| Command Prompt | With Accessories installed, enter `cmd` in ElevenRust Search or Run. The ElevenRust entry opens the genuine Windows command interpreter in your configured console host; scripts and explicit `cmd.exe` still work normally. |
| Calculator | Start with the standard keypad, or switch to scientific, programmer or unit conversion mode. Recall a previous result from history; it sits below the keypad in a narrow window and beside it in a wide one. |
| Event Viewer | Filter Windows events, find a source or event ID, then select a row to read its message or inspect its XML. In narrow windows the details move below the event list. |
| Other tools | Inspect processes in Task Manager, see which folders use the most space with Disk Analysis, or open pictures in Photo Viewer. |
| Launch profiles | Right-click a group of Start pins to open eligible apps not already running. [Supported apps and how to set up a group](docs/launch-profiles.md). |
| Notifications | Open the notification center to preview the ElevenRust banner. [Windows permission and delivery limits](docs/notification-delivery.md). |

## Make it yours

In **Settings > Personalization**, pick Light or Dark and an accent. ElevenRust updates its surfaces and controls as you choose; Windows-owned dialogs and notifications keep their own appearance.

[![Light and dark Personalization windows showing two accents](docs/showcase/appearance-native.png)](docs/showcase/appearance-native.png)

**Match built-in wallpaper to theme** is on by default. Apply a [gallery wallpaper](docs/showcase/wallpapers-4k.jpg) once, then change the mode or accent: the same artwork is recolored without another Apply click. Turn the switch off to keep its colors. Personal photos, video backgrounds and multi-monitor arrangements are left alone.

<details>
<summary>See Start, Search and Settings in light and dark modes</summary>

![Start menu in light and dark modes](docs/showcase/start-native.png)

![Search in light and dark modes](docs/showcase/search-native.png)

![Settings in light and dark modes](docs/showcase/settings-native.png)

</details>

The interface screenshots are English native renders from 0.8.18 with sample data, not a capture of a live shell installation. See [what was verified](docs/showcase/validation.md).

## Development and support

[Build and test](docs/agents/build-and-test.md) · [Report an issue](https://github.com/swapnesia/elevenrust/issues/new/choose). When reporting a slowdown, include the component, your Windows build and whether it happens on first launch or every time. Native implementation alone is not a benchmark.

ElevenRust is an independent project based on [HuhDept/WinRust](https://github.com/HuhDept/WinRust). It is not an official WinRust or Microsoft release. [Contributors](CONTRIBUTORS.md) · [MIT](LICENSE-MIT) / [Apache-2.0](LICENSE-APACHE)
