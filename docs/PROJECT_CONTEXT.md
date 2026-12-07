# Wolf Paint DZ — Project Context

**Repository:** https://github.com/WolfCody/Wolf-Paint-DZ  
**Application ID:** `com.dzekiwolf.wolfpaintdz`  
**Context refreshed:** 2026-12-07  
**Default branch HEAD checked:** `543632e24cf1ae4e98085995031d0d549cf26a09`

This document is the durable hand-off for future development sessions. Keep it current when project architecture, verified implementation status, or development decisions materially change. The repository source, CI workflows, ADRs, and implementation documents remain authoritative.

## 1. Product vision

Wolf Paint DZ is a free, offline-first Android graphics editor with raster and vector document modes. Documents and imported resources remain local. The project must not introduce accounts, cloud sync, advertisements, subscriptions, analytics, telemetry, online AI, or runtime network dependencies.

## 2. Architecture invariants

- **Kotlin + Jetpack Compose:** Android UI, navigation, settings, dialogs, file selection, lifecycle, and platform integration.
- **Rust workspace:** authoritative graphics/document engine, including raster tiles, layers, brush/stroke processing, compositing, history, vector geometry, filters, and performance-sensitive work.
- **JNI:** narrow and validated boundary; prefer opaque document handles and explicit buffer ownership/lifetimes.
- **Android presentation:** use the planned editor presentation surface. Do not move the drawing engine into Compose Canvas or Android Bitmap APIs.
- **GPU:** `wgpu` is an optional renderer path. Keep a deterministic CPU reference and require the documented pixel-equivalence gate before relying on GPU output.

Preserve current workspace/crate boundaries and public APIs unless a measured problem justifies changing them. Reuse existing abstractions; do not create duplicates.

### Offline and compatibility constraints

- Do not add `android.permission.INTERNET` to source or merged manifests.
- Do not add networking clients, Firebase, analytics, telemetry, advertising, cloud storage, synchronization, or subscription code.
- Keep user content and imported resources local.
- Preserve the existing application ID and documented Android minimum API unless a verified technical blocker requires a separately documented decision.

## 3. Verified repository state at this refresh

The repository has progressed substantially beyond the initial Stage 2.1 baseline. The current `main` contains the Rust raster/tile foundation and later brush, history, compositor, input/JNI, and rendering work. Do not restart earlier stages or recreate features already present. Inspect the live branch, roadmap, ADRs, tests, and CI before selecting the next task.

Recent mainline capabilities observed during this session include:
- Sparse raster tile storage and copy-on-write snapshots.
- Raster layer/document integration and tile-level history.
- CPU compositor and viewport/rendering pipeline.
- Brush dab/stroke functionality and input/JNI buffer work.
- Compositor optimizations, including reduced intermediate frame copies and skipping empty screen regions.

### Latest merged brush rasterization optimization

**PR #29:** https://github.com/WolfCody/Wolf-Paint-DZ/pull/29  
**Merge commit:** `66eba1eed57e5e8bd1b4de6dee7f6dab96eaa9de`

The merged change updates `crates/core-brush/src/dab.rs::paint_dab` to process the clipped dab tile-by-tile rather than routing each covered pixel through `TileStore::pixel` and `TileStore::set_pixel`.

Intended and implemented properties:
- At most one mutable tile acquisition / copy-on-write operation per touched tile per dab.
- Lazy tile allocation until the first non-zero coverage pixel.
- Erasing a missing tile does not allocate it.
- A fully transparent brush source does not allocate or copy a tile.
- Output parity is checked against a test-only legacy implementation for hard/soft round dabs and erasers, including tile boundaries.

At the time this file was refreshed, the GitHub Actions run associated with the PR head was still reported as in progress. Do not describe that run as passing until its final conclusion is checked. The merge itself was confirmed through GitHub metadata, and the implementation was confirmed present on `main`.

## 4. Development workflow

For every task:
1. Read the current `README.md`, `docs/STAGE2_PLAN.md`, `docs/ARCHITECTURE.md`, relevant ADRs, and source/tests before coding.
2. Establish what is implemented, partial, or missing from code and tests—not from UI placeholders or stale notes.
3. Choose a narrow change consistent with the current roadmap and public interfaces.
4. Add correctness, boundary, negative, and regression tests.
5. Run formatting, Rust tests, relevant Clippy checks, project consistency/JNI checks, and applicable Android/CI checks.
6. Update documentation only with facts verified by code, test output, or CI.
7. Open a focused pull request for review.

## 5. Git safety and authorization

The developer explicitly authorizes creating branches, commits, and pull requests. The developer reviews and merges PRs personally. **Do not merge PRs on the developer's behalf.**

- Do not push implementation commits directly to `main`.
- Do not force-push, rewrite shared history, or delete branches.
- Do not disable or weaken CI protections to make checks green.
- If `main` changes during work, re-check refs and port changes safely without overwriting concurrent work.
- Keep PRs focused and scoped to one coherent task.

## 6. Verification discipline

Distinguish between:
- local host Rust tests,
- Android-target compilation,
- Android unit tests,
- APK/Release/R8 builds,
- emulator/device testing,
- GPU correctness and performance measurements.

Never claim a check passed unless its exact final result was inspected. Use the commands and toolchain configured by the current CI; typical checks may include:

```bash
cargo fmt --all -- --check
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
python3 scripts/check_project_consistency.py --strict
python3 scripts/check_jni_symbols.py
git diff --check
```

The current workflow files are authoritative if the exact command names or scopes differ.

## 7. Next action

Re-read the live `docs/STAGE2_PLAN.md`, `docs/ARCHITECTURE.md`, ADRs, `docs/PERF.md` (if present), workspace manifests, and current tests. Identify the next unfinished roadmap item and its acceptance criteria. Produce a short gap analysis before implementation. Prefer a measured, testable optimization or missing core feature over speculative refactoring. Preserve the offline-first and Rust-first architecture.
