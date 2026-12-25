# Publishing an ElevenRust launcher update

Use a local Windows account you control, on a trusted signing machine. The new launcher download channel uses a **pinned Ed25519 public key** and an exact SHA-256 hash for the release asset. This is separate from Authenticode and does not change Windows SmartScreen or Defender.

1. Build the release tool from reviewed source: `cargo build --release --locked -p winrust-sign`. Set `$signer` to the absolute path to that executable. Never substitute a tool from a release asset or untrusted checkout.
2. **First bootstrap only**: run `$public = .\scripts\sign-elevenrust-release.ps1 -Mode Init -Signer $signer`. This returns only the public key; record it and pin it when building the bootstrap launcher. The default vault is `%LOCALAPPDATA%\ElevenRust\Publisher\publisher-key.dpapi`. Repeating Init is an error; it never replaces an existing key. To display the current public key later, use `-Mode PublicKey`, not Init.
3. Protect the publisher account. The local secret is DPAPI-encrypted for **CurrentUser**. It is decrypted only in memory and is sent to the reviewed signer over an anonymous pipe, never in process arguments, a plaintext file, an environment variable or build logs. Losing the protected Windows profile can make future releases unverifiable by installed launchers; keep a tested, securely encrypted Windows profile/DPAPI recovery backup. A copy of the blob by itself on another PC is not a recovery strategy. Never commit the vault or put it in an artifact or release directory. Do not use the legacy tool's `keygen` / `sign` commands for this channel.
4. Build and test the executable. For a release that supports applying an update from the launcher, create the canonical asset with the included payload index before signing. It references the files already embedded in the EXE; the installer is not copied or executed a second time. Use the same canonical numeric tag for the index and the signature. The GitHub prerelease flag alone does not keep a correctly signed numeric tag out of the installed launcher's feed.

~~~powershell
python scripts/index-elevenrust-payload.py target/release/plugin-launcher.exe payload payload.txt v0.8.16 C:\release-staging\v0.8.16\ElevenRust.exe
~~~

The staging directory must already exist and the output file must not exist. Do not append or modify anything after signing. The following commands **do not upload or install anything**:

~~~powershell
$release = @{
    Signer = $signer
    Tag = 'v0.8.16'
    ReleaseDir = 'C:\release-staging\v0.8.16'
    ExpectedPublicKey = $pinnedPublicKey # independent value from the trusted launcher build
}
.\scripts\sign-elevenrust-release.ps1 -Mode Sign @release
.\scripts\sign-elevenrust-release.ps1 -Mode Verify @release
~~~

5. Choose the channel deliberately. For a **manual-only VM preview**, use a suffixed public tag such as **v0.8.16-preview.1**, mark it as a prerelease and do not mark it latest. Keep the internal PE, payload index and signed manifest at numeric 0.8.16 (pass v0.8.16 to Sign and Verify). The 0.8.15 release feed ignores this suffixed tag; older clients that use GitHub's latest-release endpoint do not receive a prerelease. A signed **numeric** GitHub tag such as v0.8.16 can be offered automatically by 0.8.15 even if marked prerelease: reserve numeric public tags for updates intended for those installations. Ship later automatic updates with a higher internal version so manual testers can advance too.
6. Publish all three assets together: `ElevenRust.exe`, `manifest.txt`, `manifest.sig`. Use the agreed release channel; do not promote a VM-only preview to stable. Before announcing, download the three public assets to a **new directory** and rerun Verify using the independently pinned public key. Verify does not open the vault, and rejects the wrong asset, tag, exact manifest bytes or signature. Do not edit a published version's assets in place; publish a new tag instead.

For maintainer testing: `scripts/test-elevenrust-release-signing.ps1 -Signer $signer` creates and cleans up a separate disposable Windows DPAPI key in a uniquely named temp directory and exercises successful and rejected operations. It never uses the default publisher vault.
