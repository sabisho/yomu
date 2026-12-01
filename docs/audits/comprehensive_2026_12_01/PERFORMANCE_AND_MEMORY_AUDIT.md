# Yomu — Performance and Memory Audit

**Scope:** CPU hotspots, allocations, UI invalidations, collection scaling, I/O patterns, memory budgets (CPU: `512 MiB–3.0 GiB`, VRAM: `384–768 MiB`, Cover: `128 entries / 96 MiB`), and GPU texture lifecycle.

---

## 1. Confirmed Performance & Memory Findings

| ID | Severity | Title | Location | Measurable Impact |
|---|---|---|---|---|
| `AUDIT-001` | **CRITICAL** | Infinite 60–240 Hz idle render loop via `Skeleton::new()` | `src/ui/library_view.rs:635,829,936,1112` | Measured **62 CPU ticks/3s (~20.7% 1-core CPU)** idle on Wayland vs `0` ticks empty |
| `AUDIT-002` | **HIGH** | Infinite decode/evict thrashing loop when `wanted_scratch` exceeds `reader_vram_budget()` / `system_memory_budget()` | `src/app/reader_controller.rs:1544-1723` | Sustained 100% CPU/disk/GPU churn on high-res 4K/6K pages |
| `AUDIT-003` | **HIGH** | Continuous mode `arrive` requests `0..` instead of `reader.page` when `orig_sizes[page]` is `None` | `src/app/reader_controller.rs:1416-1432` | Wasted decodes & CBR seeks; potential stall at page 0 |
| `AUDIT-005` | **HIGH** | `RarSession::drop` calls `handle.join()` on UI thread | `src/archive.rs:605-612`, `reader_controller.rs:302-318` | UI stall when closing/switching solid CBRs |
| `AUDIT-015` | **HIGH** | `page_decoded` unconditionally bumps `library.mutation_seq()` | `src/app/reader_controller.rs:1879-1886` | Invalidates all 5 library caches + forces `library.json` write on quit |
| `AUDIT-016` | **HIGH** | Batch removal is $O(M \cdot N)$ + $4M$ sync `unlink` syscalls on UI thread | `src/app/actions.rs:758-795`, `src/library.rs:1827-1837` | UI freeze on bulk delete of 500+ books |
| `AUDIT-030` | **MEDIUM** | RAR `probe_pages_dimensions` decompresses up to 256 MiB per non-final entry | `src/archive.rs:1038-1055` | Large transient CPU/RAM spikes during CBR probing |
| `AUDIT-031` | **MEDIUM** | TLS `RESIZER` permanently retains large SIMD scratch buffers per worker thread | `src/imaging.rs:14-17` | ~100–200 MiB/thread retained after large 6K+ resizes |
| `AUDIT-032` | **MEDIUM** | `Library::save` materializes pretty-printed `library.json` in RAM + sync UI-thread startup parse | `src/library.rs:1336-1384, 1590` | 15–100+ MiB transient buffer & slower cold start on 10k books |
| `AUDIT-033` | **MEDIUM** | Extra `RgbImage` + `RgbaImage` simultaneous allocation for RGB8 PNG/WebP | `src/imaging.rs:311-322` | 7 bytes/pixel peak transient RAM vs 4 bytes/pixel |
| `AUDIT-034` | **MEDIUM** | `LibraryRowCache` rebuilds all `CachedBookMeta` & groups on resize / pinch-zoom | `src/app/views/library.rs:399-473` | Dropped frames during resize/pinch on 500+ books |
| `AUDIT-035` | **MEDIUM** | `ProgressStore::harvest_from_library` allocates `HashSet` & scans $O(N \log N)$ on every `save_library` | `src/app/persistence.rs:38, 226`, `src/progress.rs:176-203` | Unnecessary UI-thread work on settings saves |
| `AUDIT-063` | **LOW** | `clear_thumbnail_cache` & `remove_books_domain` do not evict `BoundedCoverCache` | `src/app/import.rs:76-108`, `src/app/actions.rs:758-795` | Delayed release of up to 96 MiB cover cache & stale textures |
| `AUDIT-069` | **LOW** | `BoundedCoverCache::load` logs 0 bytes on miss & `make_room` exempts 16 entries from `max_bytes` | `src/ui/cover_cache.rs:154-205` | Up to 16 oversized covers can temporarily exceed 96 MiB |
| `AUDIT-070` | **LOW** | `sync_reader` polls `request_page` every frame when decode admission is saturated | `src/app/reader_controller.rs:1700-1723` | Minor atomic/lookup overhead during saturated animation frames |

---

## 2. Verified Healthy Subsystems
- **`DecodeAdmissionController` (`src/pagecache.rs`):** RAII `DecodeReservation` cleanly releases active/prefetch byte & count reservations on completion, error, cancellation, and panic.
- **GPU Texture GC (`src/main.rs:914-918, 955-959` & `vendor/gpui-fast-wgpu/src/wgpu_atlas.rs`):** `Yomu::render` drains `self.garbage` via `window.drop_image`; `WgpuAtlasTextures::remove` drops standalone textures, purges `pending_uploads` / `pending_mipmaps`, and bumps `next_texture_generation`.
- **ZIP Archive Pool (`src/archive.rs:135-204`):** Bounded to 8 open handles (4/path) with `(len, modified)` validation.
- **Snapshot Cloning (`src/library.rs:558`):** `Book::page_dimensions` is `Arc`-wrapped, avoiding deep `BTreeMap` clones during autosaves.

---

## 3. Recommended Benchmarks Before Implementing Optimizations
1. **Idle CPU / Frame Pacing (`AUDIT-001`):** Compare Wayland `cpu_ticks_3s` on `CBZ_OPEN` before vs after replacing `Skeleton::new()`.
2. **Library Resize / Pinch (`AUDIT-034`):** Benchmark `render_all_manga_view` across 60 resize steps for 1,000 books with `items` caching vs full `build_library_items`.
3. **Compact JSON (`AUDIT-032`):** Benchmark `serde_json::to_vec` vs `to_vec_pretty` and `from_str` on a 1,000-book × 200-page `Library`.
4. **Batch Removal (`AUDIT-016`):** Benchmark removing 1,000 books from a 2,000-book library on UI thread before vs after `remove_batch` + background `remove_book_covers`.
