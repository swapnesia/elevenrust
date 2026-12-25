# Build and release verification

[Open the latest Windows x64 release](https://github.com/swapnesia/elevenrust/releases/latest). Check the source commit and SHA-256 in its notes, and verify the exact installer before running it. The update package manifest is signed; the executable does not have a Windows Authenticode signature. Do not disable Windows protection.

## What was checked for 0.8.18

- The launcher and its 17 embedded Windows x64 components were built from the release source, indexed, and checked against the published signed package.
- Native appearance renders used synthetic data and six accents, including light and dark modes at 100%, 150%, and 200% display scaling. The accent changes the canvas, fields, cards, and selection states.
- In a separate Windows test, clicking a Personalization control caused an already-open window in another process to repaint with the new palette. A new process then read the same saved choice.
- The update flow is for previously managed installations. It checks a stable signed release, replaces only installed managed components, and preserves settings. The updater tests cover interruption, locked files and rollback; they do not certify replacing or restoring the Windows shell on a live PC.

## Reproduce

See [build and test](../agents/build-and-test.md) for workspace commands, [the release process](../release-process.md) for package checks, and [the publisher guide](../../tools/winrust-sign/elevenrust-publisher.md) for manifest verification. The README screenshots are native component renders with sample data, not a desktop installation capture.
