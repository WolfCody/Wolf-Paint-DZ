use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RasterTool {
    #[default]
    Freehand,
    Fill,
    Line,
    Rectangle,
    Ellipse,
}

impl RasterTool {
    pub fn label(self) -> &'static str {
        match self {
            Self::Freehand => "Brush",
            Self::Fill => "Fill",
            Self::Line => "Line",
            Self::Rectangle => "Rect",
            Self::Ellipse => "Ellipse",
        }
    }

    fn path(self, a: (f32, f32), b: (f32, f32)) -> Vec<(f32, f32)> {
        match self {
            Self::Freehand | Self::Fill => Vec::new(),
            Self::Line => vec![a, b],
            Self::Rectangle => vec![a, (b.0, a.1), b, (a.0, b.1), a],
            Self::Ellipse => {
                let (rx, ry) = ((b.0 - a.0) * 0.5, (b.1 - a.1) * 0.5);
                let radius = rx.abs().max(ry.abs());
                let steps = ((radius.sqrt() * 6.0).ceil() as usize).clamp(24, 512);
                let mut path = Vec::with_capacity(steps + 1);
                for i in 0..steps {
                    let angle = std::f32::consts::TAU * i as f32 / steps as f32;
                    let (sin, cos) = angle.sin_cos();
                    path.push((a.0 + rx * (1.0 + cos), a.1 + ry * (1.0 + sin)));
                }
                path.push(path[0]);
                path
            }
        }
    }
}

impl EditorRuntime {
    pub fn fit_view(&mut self) {
        self.stroke_cancel();
        let canvas = self
            .document
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .canvas();
        self.session
            .viewport
            .fit_canvas(canvas.width(), canvas.height());
        self.mark_full_frame_dirty();
    }

    pub fn raster_tool(&self) -> RasterTool {
        self.tool
    }

    pub fn select_raster_tool(&mut self, tool: RasterTool) {
        self.stroke_cancel();
        self.tool = tool;
        if tool != RasterTool::Freehand {
            self.session.brush.kind = core_brush::BrushKind::Round;
            if self.session.brush.tip == BrushTip::Smudge {
                self.session.brush.tip = BrushTip::Round;
            }
        }
    }

    pub fn shape_preview(&self) -> Option<Vec<(f32, f32)>> {
        let start = self.tool_start?;
        let end = self.last_pointer?;
        let path = self.tool.path(start, end);
        (!path.is_empty()).then_some(path)
    }

    pub(super) fn finish_tool(&mut self, start: (f32, f32), end: (f32, f32)) -> Result<()> {
        let mut document = self.document.lock().unwrap_or_else(|e| e.into_inner());
        if self.tool == RasterTool::Fill {
            // A tap selects the seed. Moving away cancels accidental fills.
            if (start.0 - end.0).hypot(start.1 - end.1) > 24.0 {
                return Ok(());
            }
            if !self.session.flood_fill(&mut document, start.0, start.1)? {
                return Ok(());
            }
        } else {
            let path = self.tool.path(start, end);
            let Some(&(x, y)) = path.first() else {
                return Ok(());
            };
            self.session.stroke_begin(&mut document, x, y, 1.0)?;
            for &(x, y) in &path[1..] {
                if let Err(error) = self.session.stroke_move(&mut document, x, y, 1.0) {
                    self.session.stroke_cancel(&mut document);
                    return Err(error);
                }
            }
            self.session.stroke_end(&mut document)?;
        }
        drop(document);
        self.mark_full_frame_dirty();
        self.mark_document_dirty(self.document_handle);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outlines_are_closed_and_ellipse_has_the_drag_bounds() {
        let a = (110.0, 100.0);
        let b = (10.0, 40.0);
        for tool in [RasterTool::Rectangle, RasterTool::Ellipse] {
            let path = tool.path(a, b);
            assert_eq!(path.first(), path.last());
            assert!(
                path.iter()
                    .all(|&(x, y)| { (10.0..=110.0).contains(&x) && (40.0..=100.0).contains(&y) })
            );
        }
        assert_eq!(RasterTool::Line.path(a, b), [a, b]);
    }
}
