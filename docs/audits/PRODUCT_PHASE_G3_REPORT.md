# Yomu — Phase G.3 Implementation Report: Metadata & Runtime QA

**Date:** 2026-12-01  
**Scope:** Optional offline `ComicInfo.xml` metadata parsing, `Details` view integration, security/compatibility tests, and Linux/Wayland Runtime QA.

---

## 1. Optional `ComicInfo.xml` Support

- **Bounded Extraction ([`src/archive.rs`](file:///home/sabisho/Projects/yomu/src/archive.rs#L771-L868)):**
  - Added `MAX_COMIC_INFO_BYTES = 512 * 1024` (512 KiB) and `read_comic_info(path, kind)`:
    - Reads `ComicInfo.xml` (case-insensitive, preferring root-level in CBZ/ZIP) via `checkout_archive` / `resolve_safe_folder_entry` with `is_safe_archive_entry_name` and `.take(MAX_COMIC_INFO_BYTES + 1)` bounds.
    - Never extracts the archive to disk. Missing, oversized, or unreadable entries return `None` silently without blocking import or opening.
- **Zero-Dependency Parser & Data Model ([`src/library.rs`](file:///home/sabisho/Projects/yomu/src/library.rs#L255-L485)):**
  - Added `BookMetadata` (`number`, `summary`, `writer`, `penciller`, `publisher`, `genres`, `year`) stored as `#[serde(default, skip_serializing_if = "Option::is_none")] pub metadata: Option<Box<BookMetadata>>` on `Book` (0 bytes heap overhead when absent; 100% backward-compatible with `library.json` v3).
  - Implemented `parse_comic_info_xml(bytes)` supporting XML entities, CDATA, comments, case-insensitive tag names, and unknown/nested tag skipping without adding external XML crate dependencies.
  - **Explicit Precedence (`build_book`):** `ComicInfo.xml <Title>` overrides filename-derived title when present; explicit import `group` (folder/series) takes precedence over `ComicInfo.xml <Series>`, falling back to `<Series>` when `group` is `None`.

---

## 2. Details View Integration ([`src/ui/details.rs`](file:///home/sabisho/Projects/yomu/src/ui/details.rs))

- Removed synthetic placeholder synopsis (`"Part of the ..."` / `"Imported local comic book..."`) and generic tags (`["Manga", "Archive"]`).
- Renders `genres`, `Collapsible` summary, `#number` subtitle, and `Info` tab fields (`Writer`, `Penciller`, `Publisher`, `Year`) **only when actually present** in `book.metadata`.

---

## 3. Tests & Validation (`devenv shell`)

- **Targeted Tests (`task-1153`):**
  - `library::tests::comic_info_xml_parsing_security_and_compatibility`: **ok**
  - `library::tests::comic_info_cbz_import_precedence_and_backward_compatibility`: **ok**
  - `tests::test_phase_g3_comic_info_details_sparse_and_complete`: **ok**
- **Updated Test:** `tests::test_manga_details_collapsible_synopsis_toggle_and_state_preservation` updated to attach authentic `BookMetadata` summary before asserting `toggle-synopsis-btn`.
- **Full Validation Matrix (`task-1176`):**
  - `cargo fmt --all -- --check`: **exit 0**
  - `cargo check --all-targets --all-features`: **exit 0**
  - `cargo clippy --all-targets --all-features -- -D warnings`: **exit 0**
  - `cargo test --all-targets`: **520 passed, 0 failed** (`225` lib + `295` bin; `20` ignored benchmarks; `540` total)
  - `cargo build --release`: **exit 0**
- **Runtime QA:** See [RUNTIME_QA_CHECKLIST.md](file:///home/sabisho/Projects/yomu/RUNTIME_QA_CHECKLIST.md).
