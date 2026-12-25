# ElevenRust

![ElevenRust's four-pane mark over a dark blue fold](docs/showcase/masthead.svg)

**A native Windows desktop shell in Rust and Win32.** The taskbar, Start menu, file search and File Explorer use one visual language, while the Windows accent stays the default. Shell replacement is optional.

[Latest update](https://github.com/swapnesia/elevenrust/releases/latest) · [Interface](#interface) · [Preview and recovery](#preview-and-recovery) · [Source and license](#source-and-license)

## What's inside

| Area | What you can use |
| --- | --- |
| Desktop | Taskbar with a background transparency slider, Start menu, application and file search, and a tabbed File Explorer. |
| Quick controls | Network and sound controls, plus a separate notification center. ElevenRust does not move or suppress banners rendered by Windows. |
| Personalization | Light and Dark modes, eight color swatches, a Windows accent option and a custom picker. Click a choice to tint the shell immediately. Six original 4K vector-based wallpapers can keep their original colors or follow the accent. |
| Tools and setup | Task Manager, read-only storage analysis, photo viewer and shortcut editor. Setup shows the component plan before it runs. |

## Interface

These images are **approved design concepts**, not captures of the running Rust build. They use sample data. Some controls use a different native layout in the preview.

[![Desktop concept showing Start, search, and File Explorer](docs/showcase/workspace.png)](docs/showcase/workspace.png)

| Quick settings and notifications | Theme editor and six wallpapers |
| --- | --- |
| [![Quick settings and notification center concept](docs/showcase/controls.png)](docs/showcase/controls.png) | [![Theme editor concept with six wallpaper thumbnails](docs/showcase/theme.png)](docs/showcase/theme.png) |
| **Task Manager** | **Storage analysis** |
| [![Task Manager concept with process rows and resource usage](docs/showcase/task-manager.png)](docs/showcase/task-manager.png) | [![Storage analysis concept with space estimates and exclusions](docs/showcase/storage.png)](docs/showcase/storage.png) |

[Setup, recovery, shortcuts and photo viewer](docs/showcase/setup.png) · [See all six wallpapers](docs/showcase/wallpapers-4k.jpg)


Native 0.8.9 render fixtures, using test inputs rather than capturing a live shell: [Settings](docs/showcase/native-settings-0.8.9.png) · [Taskbar](docs/showcase/native-taskbar-0.8.9.png).

### Native notification render

![ElevenRust notification rendered from the native Rust and Win32 code with test data](docs/showcase/native-toast.png)

Rendered off-screen with test data. This shows the native card, not its placement over a live desktop.

## Preview and recovery

**[Latest ElevenRust release for Windows x64](https://github.com/swapnesia/elevenrust/releases/latest)** is offered to existing installations: open your installed launcher or press **F5** to update, then sign out and back in. The package manifest is signed, but the executable is not Authenticode-signed. A fresh replacement of the Windows shell and its recovery remain experimental; use a disposable VM with a snapshot to test that option.

- The standalone-apps option does not replace your current shell. The full desktop is a separate choice. Read the exact component plan before confirming.
- Keep the VM snapshot and your recovery files. **Restore Windows Desktop** is separate from uninstalling all ElevenRust components. After restoration, sign in again and check Start, the taskbar and Explorer; if the result is uncertain, use the snapshot.
- The launcher executable is not Authenticode-signed. **Do not disable Windows protection to run it.** Check the SHA‑256 supplied with the exact file, and do not run an unverified copy.

[Build and verification details](docs/showcase/validation.md) · [Release checklist](docs/release-process.md)

### Updating ElevenRust

The launcher checks ElevenRust Releases when opened. On an existing managed installation it applies a newer, signed and indexed package only to components already installed. Preferences and open programs stay untouched; running components use the new files next time they open. No new component or background installation task is added. Starting with 0.8.17, setup can hand its window over to the verified installed launcher after updating. When updating from 0.8.15 or 0.8.16 with that old launcher still open, close it once and reopen ElevenRust from Start. For a first installation or an incompatible package, use the usual setup confirmation. The release signature verifies the package but is not Windows Authenticode signing.

### Appearance

Open **Settings → Personalization** and select **Light** or **Dark**, then choose an accent. The canvas, cards, search fields, selection and menus change in the open ElevenRust windows without an Apply step. Text, focus and check marks keep contrast even with black, white or yellow accents. Existing preset files remain intact; the new interface uses their light/dark mode and accent, not the old skins. Personal media, app icons, chart series and Windows-owned dialogs keep their own colors.

### Theme-linked wallpapers

In Personalization, choose a built-in wallpaper and apply it. **Theme colors for built-in wallpapers** can preview and use the current accent and light/dark palette, or be switched off for the original artwork. On a single display, a confirmed built-in wallpaper then follows changes to the theme. Personal pictures, video wallpapers, and Windows-managed backgrounds are left alone. Automatic refresh does not change independent wallpapers on multiple monitors.

## Feedback

Use [GitHub Issues](https://github.com/swapnesia/elevenrust/issues/new/choose) for bug reports or design ideas. Include your Windows build, scaling and VM software so the issue can be reproduced.

## Source and license

ElevenRust is an independent project based on [HuhDept/WinRust](https://github.com/HuhDept/WinRust), not an official release of WinRust or Microsoft. This repository opens with a source snapshot based on [WinRust v0.8.8](https://github.com/HuhDept/WinRust/tree/adf32f898f7d269e6633189e2aa55e084e3cdb23). Original history is available upstream; [contributor credits](CONTRIBUTORS.md) are preserved here.

The project is dual-licensed under the [MIT License](LICENSE-MIT) or [Apache License 2.0](LICENSE-APACHE), at your option. The original notices remain in those files.
