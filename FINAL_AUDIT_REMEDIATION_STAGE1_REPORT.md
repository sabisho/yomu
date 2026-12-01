# Yomu — Final Audit Remediation, Stage 1: Parser and Reader Reliability

**Date:** 2026-12-01  
**Source of Truth:** [FINAL_INTEGRATED_AUDIT_REPORT.md](file:///home/sabisho/Projects/yomu/FINAL_INTEGRATED_AUDIT_REPORT.md)  
**Scope:** P1 `ComicInfo.xml` parser robustness (`src/library.rs`) and P2 safe next/previous volume switching (`src/app/reader_controller.rs`).

---

## 1. P1 — `ComicInfo.xml` Parser Robustness (`src/library.rs`)

### Root Causes
1. `parse_comic_info_xml` checked `raw_val.strip_prefix("<![CDATA[")` before trimming surrounding XML formatting whitespace, so indented or multi-line CDATA blocks (e.g. `<Summary>\n  <![CDATA[...]]>\n</Summary>`) failed `strip_prefix`, hit `raw_val.contains('<')`, and were silently dropped.
2. `parse_comic_info_xml` used `?` on `body[i..].to_ascii_lowercase().find(&close_needle)` and required exact `</{tag_name}>` without whitespace before `>`. Any single unclosed or whitespace-padded closing tag anywhere inside `<ComicInfo>` aborted the entire function and discarded all previously parsed metadata.

### Implementation Details
- Added `find_closing_tag(body_lower, from, tag_name)` to match `</{tag_name}` with optional ASCII whitespace before `>` using a single pre-lowercased slice (`lower`).
- Updated root `<ComicInfo ...>` / `</ComicInfo >` matching to respect tag boundaries and optional whitespace before `>`.
- Checked `trimmed_after_open.strip_prefix("<![CDATA[")` directly after the opening tag, extracting multi-line/whitespace-padded CDATA cleanly even when CDATA contains `<` or fake closing tags, and requiring no trailing non-whitespace garbage between `]]>` and the closing tag.
- Replaced the function-aborting `?` on missing closing tags with `continue` (and safe recovery past unclosed CDATA), skipping malformed/unclosed optional fields while preserving all previously parsed and subsequent valid fields.

### Tests Added
- `library::tests::comic_info_xml_cdata_whitespace_and_malformed_tag_recovery` ([src/library.rs](file:///home/sabisho/Projects/yomu/src/library.rs)): verifies multi-line whitespace-padded CDATA containing XML-like characters and literal `&amp;`, whitespace before `>` in closing tags, unclosed unknown and known tags without discarding surrounding valid fields, unclosed CDATA recovery, and `None` when only an unclosed tag is present.

---

## 2. P2 — Safe Next/Previous Volume Switching (`src/app/reader_controller.rs`)

### Root Causes
1. `step_volume` compared `Book.series` case-sensitively (`== Some(s)`), diverging from `Library::add`'s case-insensitive series normalization (`eq_ignore_ascii_case`).
2. `step_volume` called `open_book(&target_id, ...)` unconditionally, which invoked `cleanup_current_reader()` synchronously before the background existence check in `reader_initialized`, ejecting the user back to the library if the adjacent volume was missing on disk.

### Implementation Details
- Updated `step_volume` to match `series` case-insensitively (`eq_ignore_ascii_case`) while preserving parent-directory grouping when `series` is unset and never falling back to unrelated series.
- Added an off-UI-thread preflight probe (`cx.background_executor().spawn`) checking `std::fs::metadata(&target_path)` and `archive::list_pages_with_format(&target_path, target_kind)` (non-empty pages) *before* saving progress or tearing down the active reader.
- If the target volume is missing or unreadable, `step_volume` surfaces a toast and leaves the active book, reader state, decoded textures, and reading position untouched.
- If the preflight probe succeeds (and the user is still on the originating book), `step_volume` saves outgoing progress and calls `open_book(&target_id, window, cx)`, preserving normal texture cleanup and transition behavior.

### Tests Added / Updated
- Updated `tests::test_phase_g2_reader_next_prev_volume_and_boundaries` ([src/tests.rs](file:///home/sabisho/Projects/yomu/src/tests.rs)): asserts that a missing next volume retains the current reader on `v1_id` at `page == 2` with the `"missing from disk"` toast.
- Added `tests::test_stage1_step_volume_mixed_case_missing_prev_and_texture_cleanup` ([src/tests.rs](file:///home/sabisho/Projects/yomu/src/tests.rs)): verifies mixed-case series stepping (`"MixedSeries"` -> `"mixedseries"`), progress persistence, old texture drainage (`garbage.is_empty()`), no unrelated-series fallback, and missing previous volume preservation of reader state, page index, and cached textures.

---

## 3. Validation Results (`devenv shell`)

- `cargo fmt --all -- --check`: **exit 0**
- `cargo check --all-targets --all-features`: **exit 0**
- `cargo clippy --all-targets --all-features -- -D warnings`: **exit 0**
- `cargo test --all-targets`: **522 passed, 0 failed** (`226 passed; 0 failed; 2 ignored` lib + `296 passed; 0 failed; 18 ignored` bin; `20` ignored benchmarks; `542` total)
- `cargo build --release`: **exit 0**

---

## 4. Remaining Limitations

- Non-UTF-8 `ComicInfo.xml` encodings (e.g. UTF-16) and namespace-prefixed child tags (e.g. `<ci:Title>`) remain unsupported by design under the dependency-free UTF-8 parser.
- Remaining Stage 2+ items from [FINAL_INTEGRATED_AUDIT_REPORT.md](file:///home/sabisho/Projects/yomu/FINAL_INTEGRATED_AUDIT_REPORT.md) (`Downloads` keyboard navigation, `LibraryRowCache` staleness guard, `AGENTS.md` doc sync, and live Wayland interactive/VRAM verification) were intentionally left untouched in Stage 1.
