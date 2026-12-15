# Editable vector workspace

Choose **New canvas → Vector**. Pen, Line, Rect and Oval add editable objects. Use Move to pick and translate a visible, unlocked object; Undo and Redo operate on complete gestures and preserve object IDs. A color control and line width are available. The scale-to-fit preview uses the same Rust rasterizer as vector tiles, with a capped texture and no raster source-of-truth. Shapes in progress use a provisional outline.

**Save** writes an app-private `.dzv` file using atomic core-session persistence. Back leaves only after a successful save of changed work. **Vector projects** in the home screen and **Vectors** in the raster gallery reopen saved drawings as editable objects. Identically named new projects are saved separately. Raster projects and their undo history are untouched.

Current limits: one editing workspace at a time, fit-to-screen only, no SVG import/export, vector layer editing, live autosave for vector files, or pressure-dependent line width. Unsupported render features are reported rather than flattened or silently dropped. Android device acceptance: draw with finger/stylus, move a shape, undo and redo creation and movement, save, restart, reopen in Vector projects, and edit again. Verify no marks on toolbar clicks or focus loss.
