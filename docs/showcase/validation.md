# Archived English gallery · 0.8.24

For the current README, see the [0.8.27 window captures](studio/frames/README.md).

The [source revision](https://github.com/swapnesia/elevenrust/tree/3ec2b00daae401574c01291fc083c9d3bf41da96) matches the release tag. Each application view in the 0.8.24 gallery was rendered again from this revision on Windows 11. The gallery uses isolated settings and English labels.

- **Desktop** combines two native windows captured on a private desktop with the Stillwater artwork, a title and an illustrative taskbar. The local capture build substitutes sample process rows, resource counters and a Studio folder path. The figures inside Task Manager are illustrative.
- **Start, Search and Settings** use the native offscreen painters with a sample app catalog, stock fixture icons and English search examples. The panels show cropped views at 144 DPI.
- **Calculator and Event Viewer** use native test windows with synthetic arithmetic and event data. The test build selects English in place of its usual Russian test locale.
- **Notepad and Player** were captured in separate light and dark sessions with a sample note and an empty player.

No capture changes ship in the application. These views do not certify shell installation or recovery. The performance chart has its own [test method](search/README.md).

# Build and release verification

[Open the latest Windows x64 release](https://github.com/swapnesia/elevenrust/releases/latest). Check the release tag and matching manifest, and verify the exact installer before running it. The update package manifest is signed; the executable does not have a Windows Authenticode signature. Do not disable Windows protection.

## What was checked for 0.8.18

- The launcher and its 17 embedded Windows x64 components were built from the release source, indexed, and checked against the published signed package.
- Native appearance renders used synthetic data and six accents, including light and dark modes at 100%, 150%, and 200% display scaling. The accent changes the canvas, fields, cards, and selection states.
- In a separate Windows test, clicking a Personalization control caused an already-open window in another process to repaint with the new palette. A new process then read the same saved choice.
- The update flow is for previously managed installations. It checks a stable signed release, replaces only installed managed components, and preserves settings. The updater tests cover interruption, locked files and rollback; they do not certify replacing or restoring the Windows shell on a live PC.

## Reproduce

See [build and test](../agents/build-and-test.md) for workspace commands, [the release process](../release-process.md) for package checks, and [the publisher guide](../../tools/winrust-sign/elevenrust-publisher.md) for manifest verification. The earlier 0.8.18 checks above are historical.
