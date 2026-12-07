# Wolf Paint DZ — Project Context

**Repository:** https://github.com/WolfCody/Wolf-Paint-DZ  
**Application ID:** `com.dzekiwolf.wolfpaintdz`  
**Context refreshed:** 2026-12-07  
**Default branch:** `main`  
**Main HEAD checked during refresh:** `66eba1eed57e5e8bd1b4de6dee7f6dab96eaa9de`

This file is the durable project hand-off. Keep it current when architecture, roadmap status, or development decisions materially change. The repository's implementation docs and code remain authoritative for exact APIs and detailed acceptance criteria.

## Product vision

Wolf Paint DZ is a free, offline-first Android graphics editor with raster and vector document modes. User documents remain local. The project must not introduce accounts, cloud sync, ads, subscriptions, analytics, telemetry, online AI, or runtime network dependencies.

## Architecture invariants

- **Kotlin + Jetpack Compose:** Android UI, navigation, settings, dialogs, file selection, lifecycle, and platform integration.
- **Rust workspace:** authoritative graphics/document engine: raster tiles, layers, brushes, strokes, compositing, history, vector geometry, filters, and performance-sensitive work.
- **JNI:** narrow, validated bridge; use safe opaque handles and explicit buffer ownership/lifetimes.
- **Android presentation:** use the planned editor presentation surface; do not move the drawing engine into Compose Canvas or Android Bitmap APIs.
- **GPU:** `wgpu` is an optional renderer path. Keep a deterministic CPU reference and require the documented pixel-equivalence gate before relying on GPU output.

Preserve the current workspace/crate boundaries and public APIs unless a measured problem justifies changing them. Do not duplicate existing abstractions.

### Offline and compatibility constraints

- Do not add `android.permission.INTERNET` to source or merged manifests.
- Do not add network clients, Firebase, analytics, telemetry, ads, cloud storage, synchronization, or subscription code.
- Keep user content and imported resources local.
- Preserve the existing application ID and documented Android minimum API unless a verified technical blocker and explicit design decision justify a change.

## Verified repository state at context refresh

The repository has progressed beyond the original Stage 2.1 starting point. The current `main` already contains the Rust raster/tile foundation and subsequent brush, history, compositor, input/JNI, and rendering work. Do not restart these stages or recreate features that already exist. Always inspect the live default branch and relevant docs before planning another slice.

Recent mainline work observed during this session includes:
- Sparse raster tile storage with copy-on-write snapshots.
- Raster layer/document integration and tile-level history.
- CPU compositor and viewport/rendering pipeline.
- Brush dab/stroke functionality and input/JNI buffer work.
- Rendering/compositor optimizations, including reduced intermediate frame copies.
- Existing PR #28 was merged before the latest work described below.

The original R8 hardening is considered historical completed work; do not rewrite or weaken its checks without a reproducible regression. Confirm current CI configuration before relying on historical test counts or workflow names.

## Current development item

**PR #29:** https://github.com/WolfCody/Wolf-Paint-DZ/pull/29  
**Branch:** `perf/brush-tile-local-raster-impl`

This PR optimizes `crates/core-brush/src/dab.rs::paint_dab` by traversing the clipped dab tile-by-tile rather than using `TileStore::pixel` and `TileStore::set_pixel` for every covered pixel.

Intended properties:
- At most one mutable tile acquisition / copy-on-write operation per touched tile per dab.
- Keep tile allocation lazy until the first non-zero coverage pixel.
- Erasing a missing tile must not allocate it.
- A fully transparent brush source must not allocate or copy a tile.
- Preserve the legacy pixel output for hard/soft round dabs and erasers, including across tile boundaries.

The PR contains a test-only legacy implementation as an output oracle, plus tests for hard/soft brush parity, eraser parity, premultiplied-alpha behavior, tile-boundary behavior, COW isolation, sparse erasing, and transparent brush allocation. CI was still running when this context was refreshed; do not describe the PR as passing until the workflow reports success. The developer reviews and merges PRs personally.

## Development workflow

For every task:
1. Read the current `README.md`, `docs/STAGE2_PLAN.md`, `docs/ARCHITECTURE.md`, relevant ADRs, and source/tests before editing.
2. Establish what is already implemented, partially implemented, or missing from code and tests—not from UI placeholders or stale notes.
3. Choose a narrow change consistent with the current roadmap and public interfaces.
4. Add correctness, boundary, negative, and regression tests.
5. Run formatting, Rust tests, relevant Clippy checks, project consistency/JNI checks, and applicable Android/CI checks.
6. Update docs only with facts verified by code, test output, or CI.
7. Open a focused PR. Never merge it on the developer's behalf.

## Git safety and authorization

The developer explicitly authorizes creating branches, commits, and pull requests. The developer will review and merge each PR. Do not merge PRs, push implementation commits directly to `main`, force-push, rewrite shared history, or delete branches. Do not disable or weaken CI protections to make checks green. If main changes during work, re-check refs and rebase/port changes safely without overwriting concurrent work.

## Verification discipline

Distinguish clearly between:
- local host Rust tests,
- Android-target compilation,
- Android unit tests,
- APK/Release/R8 builds,
- emulator/device testing,
- GPU correctness/performance measurements.

Never claim a check passed unless its exact result was inspected. Use the exact commands configured in the current workflow; typical project checks may include:

```bash
cargo fmt --all -- --check
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
python3 scripts/check_project_consistency.py --strict
python3 scripts/check_jni_symbols.py
git diff --check
```

The current CI workflow is authoritative if command names or scopes differ.
