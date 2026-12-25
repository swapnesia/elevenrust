# Publishing ElevenRust releases

The only project release channel is [swapnesia/elevenrust](https://github.com/swapnesia/elevenrust/releases). New launcher previews require a signed manifest that matches the pinned ElevenRust public key. The manifest signature is independent of Windows Authenticode. The signing key for upstream WinRust is not valid for ElevenRust releases.

## Manual VM previews

For new VM previews, follow the [publisher guide](../tools/winrust-sign/elevenrust-publisher.md). For a manual-only VM build, use a suffixed public tag such as v0.8.16-preview.1, mark it prerelease and not latest, and publish ElevenRust.exe, manifest.txt and manifest.sig together. Keep the executable, embedded index and signed manifest at numeric version 0.8.16. The installed launcher does not discover this suffixed GitHub tag. Versions 0.8.15 and 0.8.16 can discover numeric tags even when GitHub marks them as prereleases. Version 0.8.17 and newer select stable releases only. Use a suffixed tag for every manual-only preview so both groups skip it. Older unsigned manual previews remain available but are excluded from the launcher download channel. Store no private key in the checkout. A preview is never marked latest. An indexed preview can refresh already installed, managed components when the user opens the launcher; it cannot perform a fresh shell installation or schedule a background update. Do not publish binaries with local workstation paths, credentials or other private data.

## Stable and signed release gate

1. Build from a clean checkout at the release commit. Match the package version and signed manifest version to the intended release. Use the same payload for testing and publishing.
2. Check the embedded Windows x64 components and record the SHA-256 of the final installer.
3. In a disposable Windows VM, snapshot before setup. Check standalone apps without swapping the shell, optional shell replacement, sign-out/sign-in, taskbar, Start, File Explorer, notifications at 100% and 150% scaling, and recovery back to the stock desktop. Do not promote a binary on the strength of headless unit tests alone.
4. For the signed update channel, provision an ElevenRust-only Ed25519 release key and keep its private part outside the repository, artifacts and logs. Build with the matching public key pinned via `ELEVENRUST_UPDATE_PUBLIC_KEY`. Never use the upstream release signing key. A build without a pinned key must not download executable updates.
5. Stage the binary and matching signed release manifest in a draft on GitHub, then independently download and verify those exact bytes before making it available. Do not enable background installation or unattended shell replacement through the preview channel.

The manifest signature verifies ElevenRust's package integrity. It is not a Windows Authenticode signature and does not silence SmartScreen.

## First-time GitHub setup

- Keep the About description and topics specific to what the project does; do not add unrelated popular keywords.
- Keep the public README, release notes and screenshot gallery in English. Label component renders with sample data separately from live installation screenshots. This does not change the app localization.
- Use [Issues](https://github.com/swapnesia/elevenrust/issues) for general feedback and the private security report form for sensitive findings.
- Do not copy upstream popularity badges, download counts, signing credentials, or unverified performance claims.
