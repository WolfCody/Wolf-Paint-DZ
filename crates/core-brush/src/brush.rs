#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrushKind {
    Round,
    Eraser,
}

/// Procedural brush-tip family used by the raster dab engine.
///
/// These tips are deterministic and require no external texture assets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BrushTip {
    /// Crisp or soft circular pen tip.
    #[default]
    Round,
    /// Rotated elliptical chisel tip for flat and calligraphic strokes.
    Chisel,
    /// Fine deterministic grain over a graphite-like circular tip.
    Pencil,
    /// Smooth radial falloff for airbrush-style strokes.
    Airbrush,
    /// Soft, lightly granulated wash tip.
    Watercolor,
    /// Samples the canvas beneath each dab and redistributes that colour.
    Smudge,
}

/// A built-in brush preset. Presets only contain parameters supported by the
/// current CPU raster engine; wet pigment simulation and additive compositing
/// are deliberately not implied by their display names.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BrushPreset {
    pub name: &'static str,
    pub category: &'static str,
    pub tip: BrushTip,
    pub hardness: f32,
    pub flow: f32,
    pub opacity: f32,
    pub angle_degrees: f32,
}

/// Twelve curated presets, grouped in the same order as the mobile brush tabs.
pub const BUILTIN_BRUSH_PRESETS: [BrushPreset; 12] = [
    BrushPreset { name: "Dip Pen (Hard)", category: "Pen", tip: BrushTip::Round, hardness: 1.00, flow: 1.00, opacity: 1.00, angle_degrees: 0.0 },
    BrushPreset { name: "Dip Pen (Soft)", category: "Pen", tip: BrushTip::Round, hardness: 0.62, flow: 0.82, opacity: 0.92, angle_degrees: 0.0 },
    BrushPreset { name: "G-Pen", category: "Pen", tip: BrushTip::Chisel, hardness: 0.94, flow: 0.96, opacity: 1.00, angle_degrees: 22.0 },
    BrushPreset { name: "Felt Tip Pen", category: "Pencil", tip: BrushTip::Round, hardness: 0.78, flow: 0.88, opacity: 0.96, angle_degrees: 0.0 },
    BrushPreset { name: "Graphite Pencil", category: "Pencil", tip: BrushTip::Pencil, hardness: 0.38, flow: 0.62, opacity: 0.78, angle_degrees: 0.0 },
    BrushPreset { name: "Mechanical Pencil", category: "Pencil", tip: BrushTip::Pencil, hardness: 0.88, flow: 0.92, opacity: 0.94, angle_degrees: 0.0 },
    BrushPreset { name: "Charcoal", category: "Pencil", tip: BrushTip::Pencil, hardness: 0.18, flow: 0.74, opacity: 0.66, angle_degrees: 0.0 },
    BrushPreset { name: "Airbrush (Normal)", category: "Airbrush", tip: BrushTip::Airbrush, hardness: 0.08, flow: 0.48, opacity: 0.52, angle_degrees: 0.0 },
    BrushPreset { name: "Soft Glow", category: "Airbrush", tip: BrushTip::Airbrush, hardness: 0.04, flow: 0.76, opacity: 0.40, angle_degrees: 0.0 },
    BrushPreset { name: "Watercolor", category: "Paint & Mix", tip: BrushTip::Watercolor, hardness: 0.28, flow: 0.44, opacity: 0.46, angle_degrees: 0.0 },
    BrushPreset { name: "Flat Brush", category: "Paint & Mix", tip: BrushTip::Chisel, hardness: 0.86, flow: 0.78, opacity: 0.92, angle_degrees: 0.0 },
    BrushPreset { name: "Smudge", category: "Paint & Mix", tip: BrushTip::Smudge, hardness: 0.34, flow: 0.40, opacity: 0.54, angle_degrees: 0.0 },
];

#[derive(Debug, Clone)]
pub struct Brush {
    pub kind: BrushKind,
    pub tip: BrushTip,
    pub angle_degrees: f32,
    pub size: f32,
    pub hardness: f32,
    pub opacity: f32,
    pub flow: f32,
    pub spacing: f32,
    pub color: [u8; 4],
}

impl Default for Brush {
    fn default() -> Self {
        Self {
            kind: BrushKind::Round,
            tip: BrushTip::Round,
            angle_degrees: 0.0,
            size: 20.0,
            hardness: 0.9,
            opacity: 1.0,
            flow: 1.0,
            spacing: 0.25,
            color: [0, 0, 0, 255],
        }
    }
}
