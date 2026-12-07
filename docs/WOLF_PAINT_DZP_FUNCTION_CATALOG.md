# Wolf Paint DZP — function catalogue

**Original source:** `Свод Функций Wolf Paint DZ.pdf`, supplied by the project owner on 2026-12-07.  
**Preservation:** the PDF is stored unchanged as [WOLF_PAINT_DZP_FUNCTION_CATALOG.pdf](WOLF_PAINT_DZP_FUNCTION_CATALOG.pdf).  
**Owner's mark:** 🐾

The 13-page catalogue records the current raster-engine baseline, planned capabilities, architecture boundaries, offline/dependency constraints, six additional engineering recommendations and a seven-step development roadmap. It is the product-scope reference; implementation status must always be checked against source code, tests and current CI.

## Important status note

The PDF's first pages capture an earlier CI snapshot in which runs #175–#180 were red. That historical snapshot is retained as part of the original document. It is superseded by the subsequent PR #81 merge and the successful main run #184 on 2026-12-07 (`c34309d`). See [PROJECT_CONTEXT.md](PROJECT_CONTEXT.md) and [CI.md](CI.md) for the verified repository state.

The PDF's roadmap is a scope plan, not a claim that every listed feature is already implemented. In particular, .rpx persistence/autosave, the full filter catalogue, extended brush import, masks/selections, vector scene editing, animation/timelapse and the optional wgpu renderer remain separate development stages unless later source/tests demonstrate otherwise.
