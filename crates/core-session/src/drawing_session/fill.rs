use super::*;

const MAX_PIXELS: usize = 8 * 1024 * 1024;
const MAX_SEEDS: usize = 128 * 1024;

fn allocation_error(_: std::collections::TryReserveError) -> RpxError {
    RpxError::Internal("Insufficient memory for fill".into())
}

fn blend(src: [u8; 4], dst: [u8; 4], opacity: f32) -> [u8; 4] {
    let alpha = (src[3] as f32 * opacity).round() as u32;
    std::array::from_fn(|i| {
        let channel = if i == 3 { 255 } else { u32::from(src[i]) };
        ((channel * alpha + u32::from(dst[i]) * (255 - alpha) + 127) / 255) as u8
    })
}

impl DrawingSession {
    /// Four-connected exact-color fill on the active layer. All writes go to
    /// a COW snapshot until the region and its undo entry are complete.
    pub fn flood_fill(&mut self, document: &mut Document, x: f32, y: f32) -> Result<bool> {
        self.fill_bounded(document, x, y, MAX_PIXELS)
    }

    fn fill_bounded(
        &mut self,
        document: &mut Document,
        x: f32,
        y: f32,
        limit: usize,
    ) -> Result<bool> {
        if self.stroke.is_some() || self.has_image_import_preview() {
            return Err(RpxError::InvalidArgument(
                "Finish the current edit first".into(),
            ));
        }
        let (x, y) = self.viewport.screen_to_canvas(x, y);
        let canvas = document.canvas();
        let (width, height) = (canvas.width(), canvas.height());
        if !(0.0..width as f32).contains(&x) || !(0.0..height as f32).contains(&y) {
            return Ok(false);
        }
        let Some(layer) = self.active_layer else {
            return Ok(false);
        };
        if document.layer(layer).is_none_or(|m| m.locked || !m.visible) {
            return Err(RpxError::InvalidArgument(
                "Unlock and show the layer first".into(),
            ));
        }
        let Some(store) = document.layer_store_mut(layer) else {
            return Ok(false);
        };
        let seed = (x as u32, y as u32);
        let target = store.pixel(seed.0, seed.1);
        let paint = blend(self.brush.color, target, self.brush.opacity);
        if paint == target {
            return Ok(false);
        }

        let mut next = store.try_snapshot().map_err(allocation_error)?;
        let mut seeds = Vec::new();
        seeds.try_reserve(1).map_err(allocation_error)?;
        seeds.push(seed);
        let mut count = 0;
        while let Some((x, y)) = seeds.pop() {
            if next.pixel(x, y) != target {
                continue;
            }
            let mut left = x;
            while left > 0 && next.pixel(left - 1, y) == target {
                left -= 1;
            }
            let mut inside = [false; 2];
            let mut px = left;
            while px < width && next.pixel(px, y) == target {
                if count >= limit {
                    return Err(RpxError::InvalidArgument("Fill region is too large".into()));
                }
                count += 1;
                next.try_set_pixel(px, y, paint)
                    .map_err(|err| RpxError::Internal(err.to_string()))?;
                for (i, row) in [y.wrapping_sub(1), y + 1].into_iter().enumerate() {
                    let matches = row < height && next.pixel(px, row) == target;
                    if matches && !inside[i] {
                        if seeds.len() >= MAX_SEEDS {
                            return Err(RpxError::InvalidArgument(
                                "Fill region is too complex".into(),
                            ));
                        }
                        seeds.try_reserve(1).map_err(allocation_error)?;
                        seeds.push((px, row));
                    }
                    inside[i] = matches;
                }
                px += 1;
            }
        }

        let mut tiles = Vec::new();
        for (coord, after) in next.iter_occupied_tiles() {
            let before = store.shared_tile(coord);
            if before.is_some_and(|tile| Arc::ptr_eq(tile, after)) {
                continue;
            }
            tiles.try_reserve(1).map_err(allocation_error)?;
            tiles.push(TileSnapshot {
                layer,
                coord,
                before: before.cloned(),
            });
        }
        *store = next;
        if !self.history.push_committed_stroke(StrokeEntry { tiles }) {
            self.history_warning_pending = true;
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_model::CanvasSize;

    fn scene() -> (Document, DrawingSession, LayerId) {
        let size = CanvasSize::new(300, 30).unwrap();
        let mut doc = Document::new("fill", DocumentMode::Raster, size).unwrap();
        let id = doc.add_layer("ink").unwrap();
        let mut session = DrawingSession::new(300, 30);
        session.add_layer(id);
        session.brush.color = [255, 0, 0, 255];
        session.brush.opacity = 1.0;
        (doc, session, id)
    }

    #[test]
    fn fill_crosses_tiles_but_stops_at_contours_and_undo_restores_both() {
        let (mut doc, mut session, id) = scene();
        for y in 0..30 {
            doc.layer_store_mut(id).unwrap().set_pixel(270, y, [255; 4]);
        }
        assert!(session.flood_fill(&mut doc, 2.0, 2.0).unwrap());
        let store = doc.layer_store(id).unwrap();
        assert_eq!(store.pixel(269, 29), [255, 0, 0, 255]);
        assert_eq!(store.pixel(270, 29), [255; 4]);
        assert_eq!(store.pixel(271, 29), [0; 4]);
        assert!(!session.flood_fill(&mut doc, 2.0, 2.0).unwrap());
        assert!(session.undo(&mut doc));
        assert_eq!(doc.layer_store(id).unwrap().pixel(269, 29), [0; 4]);
        assert_eq!(doc.layer_store(id).unwrap().pixel(0, 0), [0; 4]);
        assert!(session.redo(&mut doc));
        assert_eq!(doc.layer_store(id).unwrap().pixel(259, 0), [255, 0, 0, 255]);
    }

    #[test]
    fn limits_and_invalid_seeds_leave_no_partial_edit() {
        let (mut doc, mut session, id) = scene();
        assert!(session.fill_bounded(&mut doc, 1.0, 1.0, 301).is_err());
        assert!(!session.flood_fill(&mut doc, -4.0, 1.0).unwrap());
        assert!(!session.flood_fill(&mut doc, f32::NAN, 1.0).unwrap());
        assert_eq!(doc.tiles_allocated(), 0);
        assert!(!session.history.can_undo());
        session.set_layer_locked(&mut doc, id, true).unwrap();
        assert!(session.flood_fill(&mut doc, 2.0, 2.0).is_err());
        assert_eq!(doc.tiles_allocated(), 0);
    }

    #[test]
    fn color_and_tool_opacity_are_applied_once() {
        assert_eq!(blend([255, 0, 0, 128], [0; 4], 0.5), [64, 0, 0, 64]);
        assert_eq!(
            blend([255, 0, 0, 255], [0, 0, 255, 255], 0.5),
            [128, 0, 127, 255]
        );
    }
}
