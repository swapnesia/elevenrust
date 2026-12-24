# rs-du: NTFS disk usage and cache cleanup

`rs-du` reports which folders and files use the most space on an NTFS drive. In one live-drive test, the analyzer processed 1.5 million records in about 2-3 seconds. That test covered **analysis only**. The cache cleaner is implemented but has not been tested on a live drive. Duplicate detection is not implemented.

## Analyze a drive

Run `rs-du [drive]` as an administrator. The analyzer reads the NTFS Master File Table (MFT) and adds each record's size to its parent folders. The rust-search index stores only the parent and name (see `Ent` in `rust-search/src/main.rs`), not file sizes. The analyzer uses the rust-search MFT traversal as a reference, reads size fields from the `$DATA` and `$FILE_NAME` attributes, and leaves the search index unchanged.

- By default, the report shows allocated size (space used on disk). Pass `--logical` for logical file sizes.
- Set the tree depth with `--depth`, the number of top entries with `--top`, or request machine-readable output with `--json`.
- Files with multiple hard links are counted once. The analyzer does not follow junctions or symbolic links. Non-NTFS drives are skipped.

## Preview cache cleanup

Start with `rs-du --clean`. It lists candidates and estimated space without removing anything. To make changes, use `--apply` or select items in interactive `--ask` mode. Each item has a name, a short explanation and a risk category (see `src/clean.rs`).

| Category | Candidates and limits |
| --- | --- |
| **Green: safe to remove** | Temporary files, error reports and dumps, Windows Update cache and INetCache. For Temp and INetCache, only regular top-level files qualify; all checked timestamps must be at least a day old. Subdirectories and reparse points are kept. |
| **Yellow: can be rebuilt** | Caches for Chrome, Edge, Yandex, Brave and Firefox (not passwords or history), Telegram, Discord, Teams, VS Code, NVIDIA/AMD/DirectX shaders and Steam. Developer caches include Cargo, npm, pip, NuGet and eligible Rust `target` directories. |
| **Red: opt in** | Recycle Bin contents, `Windows.old`, installers and archives in Downloads older than 90 days, and videos or archives larger than 1 GB untouched for more than 180 days. Large-file candidates must be in user folders, not cloud storage or AppData. |

A Rust `target` directory is eligible only beside a `Cargo.toml`, and only if it and its children (for example, `debug` and `release`) have not changed in 30 days. The cleaner does not suggest removing `node_modules`: it may be part of an installed program. Items under 1 MB are hidden. The cleaner is designed to avoid files in use and not to remove system directories indiscriminately; the explicit categories above describe what it considers.

| Command | Action |
| --- | --- |
| `rs-du --clean` | Preview only. |
| `rs-du --clean --apply` | Apply green and yellow items. |
| `rs-du --clean --apply --safe` | Apply only green items. |
| `rs-du --clean --apply --all` | Include red items as well. |
| `rs-du --clean --ask` | Prompt before acting. Enter cleans green and yellow items, `a` includes everything, and a comma-separated list adds the corresponding red items. Enter `n` to cancel without changing files. |

The cleaner logs its selection before removal. Ordinary caches do not go to the Recycle Bin. Downloads and large-file candidates are offered only when the process account matches the active session and the user's profile can be verified. If the accounts differ or verification fails, the cleaner omits both categories.

**Quarantine applies specifically to red Downloads and large-file candidates.** Instead of deleting these files, the cleaner moves them to `X:\.rs-du-quarantine` for 30 days. The manifest, `quarantine-X.tsv`, lives alongside `rs-du.exe` and requires administrator access to write. Use `rs-du --restore` to recover files or `rs-du --purge` to free the space immediately.

## Read-only Storage window

`rs-du --storage-preview` opens the read-only Storage window; an optional drive letter may precede the flag. It shows Windows-reported capacity and estimates for available categories. It does not scan the MFT or delete anything. Commands that change files remain console-only.

## Roadmap and exclusions

1. MFT file sizes, folder totals and top entries: implemented and benchmarked on a live drive (see above). Reading the MFT requires administrator access.
2. Cache cleaner: implemented; live-drive verification is pending.
3. Duplicate detection: planned. Group files by size, then a hash of the beginning, then a full hash. The proposed default is report-only; removal would be manual or require an explicit choice of which copy to keep.
4. Launcher integration: planned card in `plugin-launcher` and entry in `payload.txt`.

There is no background service or schedule. Uninstalled-program leftovers, restore-point creation, disk visualization and a file-changing GUI are not implemented. The current recovery feature is the limited file quarantine described above, not a system restore point.
