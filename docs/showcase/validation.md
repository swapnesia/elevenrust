# Windows x64 preview

**VM only.** The table below documents the earlier local design preview, not the package published on GitHub. Verify the public binary using the checksum attached to [Preview 1](https://github.com/swapnesia/elevenrust/releases/tag/v0.8.8-preview.1). The UI gallery shows design concepts, not screenshots of a live installation.

| Evidence | Result |
| --- | --- |
| Original local design preview | `6be503a492a278011141df7aa4c4e974f9ee96e6` |
| Preview asset | `ElevenRust-Desktop-x64-UI-Preview.exe`, 36,115,968 bytes |
| Embedded components | 17 matched the local build outputs |
| SHA-256 | `a30318095b1a10daf68539da0b06395847645520b972e9adb36b3821121cb4b2` |

The broad isolated test run at `d8e4fdf` recorded **1,276 passes and 13 failures**. One layout assertion was updated to cover File Explorer’s two-row design and passed on its targeted rerun. The other **12 baseline failures remain**; the full suite was not rerun at the final commit. Real shell installation, mixed-DPI behavior and Windows recovery in a VM were not verified. The preview is unsigned; no speed or memory improvement is claimed.
