# Yomu — Security and Input Validation Audit

**Threat Model:** Offline-first desktop manga reader. All imported archives (CBZ/CBR/ZIP/RAR), image folders, images, `ComicInfo.xml`, `themes.toml`, `library.json`, `progress.json`, and CLI arguments are treated as untrusted input.

---

## 1. Verified Safe Controls
- **`#![forbid(unsafe_code)]`:** Enforced in `src/lib.rs:4`, `src/main.rs:3`, `src/progress.rs:1`, and all `src/app/*.rs` modules. Zero `unsafe` in Yomu's own code.
- **Path Traversal & Symlink Containment:** Archives never extract to disk; `is_safe_archive_entry_name` (`src/archive.rs:106-126`) blocks `/`, `\`, `\0`, `:`, `.`, `..`, dotfiles, and `__MACOSX`. Folder reads canonicalize and verify `canon_full.starts_with(canon_root)` (`src/archive.rs:672-698`); directory import tracks `visited_dirs` (`src/library.rs:2208, 2242`).
- **Atomic Temp Files:** `write_bytes_atomically_impl` (`src/library.rs:1459-1537`) uses `create_new(true)` (`O_CREAT | O_EXCL`) inside `$XDG_DATA_HOME/yomu/` with PID + nanos + atomic counter.
- **Desktop Integration:** `src/app/desktop.rs` uses `Command::new(...).arg(...)` without shell invocation.
- **Dependency Vulnerability Scan (`cargo audit`):** 866 crates scanned, **0 known vulnerabilities**; 9 `unmaintained` warnings on transitive crates (`chrono`, `instant`, `paste`, `rustls-pemfile`, `rustybuzz`, `ttf-parser`, `zbus_names`, `zvariant`, `zvariant_derive`).

---

## 2. Security & Input Validation Findings

| ID | Severity | Title | Location | Minimal Remediation |
|---|---|---|---|---|
| `AUDIT-011` | **HIGH** | Potential UB on null `p1` in `UCM_PROCESSDATA` / `UCM_CHANGEVOLUMEW` & dangling stack callback pointers in `vendor/unrar` | `vendor/unrar/src/open_archive.rs:504-510, 704-727, 738-745` | Guard `p1 == 0`; clear `RARSetCallback(handle, None, 0)` via RAII guard before `user_data` drops |
| `AUDIT-012` | **HIGH** | Panic on NUL bytes in untrusted paths at `vendor/unrar` FFI boundary | `vendor/unrar/src/pathed/linux.rs:7-9`, `all.rs:7-9` | Return `UnrarResult` instead of `.unwrap()`/`.expect()` or reject `\0` before FFI |
| `AUDIT-013` | **HIGH** | Unbounded archive entry count in `list_zip_pages`, `list_rar_pages`, `read_comic_info`, and `RarSession::known_positions` (DoS) | `src/archive.rs:206-242, 396, 834-853` | Enforce `MAX_ARCHIVE_ENTRIES` (e.g., `100_000`) across enumeration and `known_positions` |
| `AUDIT-028` | **MEDIUM** | Memory amplification (up to ~3.36 GiB across 4 import workers at `MAX_PIXELS = 120M`) & unchecked slice indexing `&luma[..total]` / `&rgb[..total]` | `src/imaging.rs:24, 135-156, 289-333`, `src/library.rs:2089-2092` | Use `.get(..total).context(...)?`; consider lower `MAX_COVER_PIXELS` for parallel cover generation |
| `AUDIT-029` | **MEDIUM** | Integer overflow (`self.current_page + 1`) in `Book::progress` & `Book::is_finished` on untrusted `progress.json` / `library.json` | `src/library.rs:617, 621` | Use `self.current_page.saturating_add(1)` (matching `display_page_number`) |
| `AUDIT-030` | **MEDIUM** | RAR multi-page `probe_pages_dimensions` decompresses up to 256 MiB per non-final entry | `src/archive.rs:1038-1055` | Bound header-probe decompression or cap total probe bytes per batch |
| `AUDIT-067` | **LOW** | Unbounded `themes.toml` read on UI thread (`fs::read_to_string`) & unvalidated numeric fields (`font_size`, `radius`) | `src/ui/theme.rs:96-101, 167-184, 286-292, 341-346` | Enforce 1 MiB file size cap before reading; clamp/validate numeric theme fields |
| `AUDIT-068` | **LOW** | Unbounded `ComicInfo.xml` per-field lengths / control chars & uncapped `library.json` / `progress.json` reads | `src/library.rs:492-514, 1340`, `src/progress.rs:351` | Cap `ComicInfo` field lengths, strip control chars, and add generous size guard on JSON reads |
