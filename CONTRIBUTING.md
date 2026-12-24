# Contributing to ElevenRust

Use a Windows VM with a snapshot for shell changes. Never test the installer, updater, cleanup or restore path on a workstation with data you need.

- For a UI change, include a screenshot or a labeled mockup, plus keyboard and scaling checks.
- For bug fixes, include a short reproduction and a focused test when possible. If you tested only a mock or isolated suite, say so.
- Keep Windows recovery and user choices intact. Checking for a download must not install it.
- Preserve upstream and third-party copyright notices. Contributions follow the applicable license of the files they change.

Build the installer and its embedded plugins together from a VS Build Tools terminal with the Rust stable MSVC toolchain:

```powershell
powershell -NoProfile -File scripts/build-all.ps1
```

Browse the issue forms for bug reports and design ideas.
