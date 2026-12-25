# Comparing a repeated filename search

[ElevenRust 0.8.24](https://github.com/swapnesia/elevenrust/tree/3ec2b00daae401574c01291fc083c9d3bf41da96) and [WinRust 0.8.9](https://github.com/HuhDept/WinRust/tree/6f872c92133b77398afc2f735e8564154928c98b) ran on the same Windows 11 Pro machine, build 26300, Intel Core i7-12700KF, NTFS, Rust 1.101.0 GNU x64.

[Raw nanoseconds](samples.json) · [Test source](measure.rs)

One directory contained 8,192 empty files. The query **\*.pdf** matched 64. Both Rust indexes were populated before timing. The Windows baseline calls FindFirstFileExW and FindNextFileW on the actual directory with the same wildcard. It measures a warm filesystem enumeration, not the indexed Windows Search service or Explorer UI.

Each binary rotates three lanes over 36 rounds, discards five warmups and checks all 64 paths after every timed call. Windows returns paths with the same synthetic prefix. Each engine contributes 31 samples per lane. The chart pools both Windows lanes (62 samples). The repeated lane uses client 7. The fresh lane changes client ID to avoid a page hit while keeping the index warm. WinRust has no client page cache in this path.

| Median in ms | Windows enumeration | WinRust | ElevenRust |
| --- | ---: | ---: | ---: |
| Repeated request | 3.3343 | 0.6778 | 0.0117 |
| New client | n/a | 1.1154 | 0.4495 |

Time saved equals 100 × (1 − ElevenRust median / baseline median). This single-machine microbenchmark excludes service startup, index maintenance, transport and UI. Scheduling noise is visible in the two WinRust lanes, which use the same code. It cannot predict whole-system speed.

## Reproduce

Use disposable source copies of the linked commits and a Windows Rust GNU build environment. Copy measure.rs into plugins/rust-search/src/tour.rs in each copy. Append the following to its adjacent main.rs.

~~~rust
#[cfg(test)] mod tour;
#[cfg(test)]
fn tour_query(idx: &mut Index, _client: u32, q: &str) -> String {
    filename_reply(idx, 'C', _client, q)
}
~~~

For upstream WinRust replace the function body with this call.

~~~rust
render(idx, 'C', &split_terms(q), &[])
~~~

Create the test folder once in PowerShell. Use the same shell for both checkouts.

~~~powershell
$env:ER_SEARCH_FIXTURE = Join-Path $env:TEMP ([guid]::NewGuid().ToString())
New-Item -ItemType Directory $env:ER_SEARCH_FIXTURE
for ($i=0; $i -lt 8192; $i++) {
    $ext = if ($i % 128 -eq 0) { 'pdf' } else { 'txt' }
    $file = Join-Path $env:ER_SEARCH_FIXTURE ('report-{0:D4}.{1}' -f $i,$ext)
    [IO.File]::Create($file).Dispose()
}
$env:CARGO_PROFILE_TEST_OPT_LEVEL='3'
$env:CARGO_PROFILE_TEST_DEBUG='0'
~~~

From each repository root, use a separate Cargo target directory. Compile both binaries before the measured runs and wait for other builds to finish.

~~~powershell
cargo test --locked --manifest-path plugins/rust-search/Cargo.toml --bin rs --no-run
cargo test --locked --manifest-path plugins/rust-search/Cargo.toml --bin rs tour::filename_comparison -- --nocapture
~~~

The temporary directory contains only the generated test files and can be discarded after both runs.
