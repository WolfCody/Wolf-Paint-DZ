#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrushKind {
    Round,
    Eraser,
}

/// Smallest supported raster brush diameter in canvas pixels.
pub const MIN_BRUSH_SIZE: f32 = 1.0;

/// Largest supported raster brush diameter in canvas pixels.
pub const MAX_BRUSH_SIZE: f32 = 1000.0;

/// Three-anchor monotonic pressure response curve.
///
/// Input pressure is normalised to 0..=1. The anchors define the output at
/// input pressures 0, 0.5 and 1 respectively. The default is an identity
/// response, preserving the historical linear brush behaviour.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PressureCurve {
    pub low: f32,
    pub mid: f32,
    pub high: f32,
}

impl Default for PressureCurve {
    fn default() -> Self {
        Self {
            low: 0.0,
            mid: 0.5,
            high: 1.0,
        }
    }
}

impl PressureCurve {
    /// Returns whether all anchors are finite, bounded and monotonic.
    pub fn is_valid(self) -> bool {
        self.low.is_finite()
            && self.mid.is_finite()
            && self.high.is_finite()
            && (0.0..=1.0).contains(&self.low)
            && (0.0..=1.0).contains(&self.mid)
            && (0.0..=1.0).contains(&self.high)
            && self.low <= self.mid
            && self.mid <= self.high
    }

    /// Maps raw normalised pen pressure through the configured response curve.
    /// Invalid curves fall back to identity rather than poisoning raster state.
    pub fn apply(self, pressure: f32) -> f32 {
        let pressure = if pressure.is_finite() {
            pressure.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if !self.is_valid() {
            return pressure;
        }
        if pressure <= 0.5 {
            self.low + (self.mid - self.low) * (pressure * 2.0)
        } else {
            self.mid + (self.high - self.mid) * ((pressure - 0.5) * 2.0)
        }
    }
}

/// Maximum physical stylus inclination reported by Android, in radians.
pub const MAX_STYLUS_TILT_RADIANS: f32 = std::f32::consts::FRAC_PI_2;

/// Lower bound for the minor-axis ratio of a tilt-shaped brush footprint.
pub const MIN_TILT_MINOR_AXIS_RATIO: f32 = 0.2;

/// Controls how stylus inclination narrows a brush footprint.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TiltDynamics {
    /// When false, all stylus samples retain the existing circular/selected-tip geometry.
    pub enabled: bool,
    /// Minor-axis radius as a fraction of the nominal radius at maximum inclination.
    pub minimum_minor_axis_ratio: f32,
}

impl Default for TiltDynamics {
    fn default() -> Self {
        Self {
            enabled: false,
            minimum_minor_axis_ratio: 0.35,
        }
    }
}

impl TiltDynamics {
    /// Validates settings before they enter the live brush pipeline.
    pub fn is_valid(self) -> bool {
        self.minimum_minor_axis_ratio.is_finite()
            && (MIN_TILT_MINOR_AXIS_RATIO..=1.0).contains(&self.minimum_minor_axis_ratio)
    }
}

/// Normalized orientation axes from one native stylus sample.
///
/// Android defines orientation 0 as pointing up the current screen, +PI/2
/// as pointing right, -PI/2 as pointing left, and +/-PI as pointing down.
/// Tilt is the angle away from perpendicular: 0 is upright and PI/2 is flat.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StylusInput {
    pub tilt_radians: f32,
    pub orientation_radians: f32,
}

impl Default for StylusInput {
    fn default() -> Self {
        Self {
            tilt_radians: 0.0,
            orientation_radians: 0.0,
        }
    }
}

impl StylusInput {
    /// Sanitizes physical axes at the core boundary; invalid axes degrade to a neutral sample.
    pub fn sanitized(self) -> Self {
        let tilt_radians = if self.tilt_radians.is_finite() {
            self.tilt_radians.clamp(0.0, MAX_STYLUS_TILT_RADIANS)
        } else {
            0.0
        };
        let orientation_radians = if self.orientation_radians.is_finite() {
            normalize_orientation(self.orientation_radians)
        } else {
            0.0
        };
        Self {
            tilt_radians,
            orientation_radians,
        }
    }

    /// Interpolates inclination and follows the shortest arc for angular orientation.
    pub fn interpolate(self, next: Self, t: f32) -> Self {
        let start = self.sanitized();
        let end = next.sanitized();
        let t = if t.is_finite() {
            t.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let orientation_delta =
            normalize_orientation(end.orientation_radians - start.orientation_radians);
        Self {
            tilt_radians: start.tilt_radians + (end.tilt_radians - start.tilt_radians) * t,
            orientation_radians: normalize_orientation(
                start.orientation_radians + orientation_delta * t,
            ),
        }
    }
}

fn normalize_orientation(angle: f32) -> f32 {
    let pi = std::f32::consts::PI;
    (angle + pi).rem_euclid(2.0 * pi) - pi
}

/// Procedural brush-tip family used by the deterministic CPU dab engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BrushTip {
    #[default]
    Round,
    Chisel,
    Pencil,
    Airbrush,
    Watercolor,
    Smudge,
    /// Sparse, deterministic particle coverage for spray and splatter effects.
    Spray,
    /// Broken, grainy coverage that leaves intentional gaps in a stroke.
    DryBrush,
    /// Opaque felt-tip coverage with a flatter interior and soft perimeter.
    Marker,
}

/// A built-in recipe for the currently implemented procedural tip families.
/// Presets preserve the user's current size and colour when selected.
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

const fn preset(
    name: &'static str,
    category: &'static str,
    tip: BrushTip,
    hardness: f32,
    flow: f32,
    opacity: f32,
    angle_degrees: f32,
) -> BrushPreset {
    BrushPreset {
        name,
        category,
        tip,
        hardness,
        flow,
        opacity,
        angle_degrees,
    }
}

/// 104 ready-to-use brush recipes in eight compact mobile-library categories.
/// Several recipes intentionally share a tip family but provide distinct
/// pressure-independent edge, flow and opacity character.
pub const BUILTIN_BRUSH_PRESETS: [BrushPreset; 104] = [
    // Pen
    preset(
        "Dip Pen Hard",
        "Pen",
        BrushTip::Round,
        1.00,
        1.00,
        1.00,
        0.0,
    ),
    preset(
        "Dip Pen Soft",
        "Pen",
        BrushTip::Round,
        0.62,
        0.82,
        0.92,
        0.0,
    ),
    preset("G-Pen", "Pen", BrushTip::Chisel, 0.94, 0.96, 1.00, 22.0),
    preset("Mapping Pen", "Pen", BrushTip::Round, 0.98, 0.92, 0.98, 0.0),
    preset("Crowquill", "Pen", BrushTip::Round, 0.90, 0.72, 0.88, 0.0),
    preset("School Pen", "Pen", BrushTip::Round, 0.96, 0.88, 0.98, 0.0),
    preset("Fineliner", "Pen", BrushTip::Round, 1.00, 0.78, 0.94, 0.0),
    preset(
        "Technical Pen",
        "Pen",
        BrushTip::Round,
        1.00,
        0.84,
        0.96,
        0.0,
    ),
    // Pencil
    preset(
        "Graphite HB",
        "Pencil",
        BrushTip::Pencil,
        0.38,
        0.62,
        0.78,
        0.0,
    ),
    preset(
        "Graphite 2H",
        "Pencil",
        BrushTip::Pencil,
        0.72,
        0.54,
        0.58,
        0.0,
    ),
    preset(
        "Graphite 2B",
        "Pencil",
        BrushTip::Pencil,
        0.28,
        0.70,
        0.82,
        0.0,
    ),
    preset(
        "Mechanical 0.5",
        "Pencil",
        BrushTip::Pencil,
        0.88,
        0.92,
        0.94,
        0.0,
    ),
    preset(
        "Charcoal Soft",
        "Pencil",
        BrushTip::Pencil,
        0.18,
        0.74,
        0.66,
        0.0,
    ),
    preset(
        "Chalk Pencil",
        "Pencil",
        BrushTip::Pencil,
        0.24,
        0.48,
        0.72,
        0.0,
    ),
    preset(
        "Soft Graphite 6B",
        "Pencil",
        BrushTip::Pencil,
        0.12,
        0.86,
        0.90,
        0.0,
    ),
    preset(
        "Blue Sketch Pencil",
        "Pencil",
        BrushTip::Pencil,
        0.42,
        0.58,
        0.66,
        0.0,
    ),
    // Airbrush
    preset(
        "Airbrush Fine",
        "Airbrush",
        BrushTip::Airbrush,
        0.08,
        0.48,
        0.52,
        0.0,
    ),
    preset(
        "Airbrush Soft",
        "Airbrush",
        BrushTip::Airbrush,
        0.04,
        0.76,
        0.40,
        0.0,
    ),
    preset(
        "Airbrush Dense",
        "Airbrush",
        BrushTip::Airbrush,
        0.12,
        0.92,
        0.72,
        0.0,
    ),
    preset(
        "Soft Glow",
        "Airbrush",
        BrushTip::Airbrush,
        0.02,
        0.62,
        0.34,
        0.0,
    ),
    preset(
        "Wide Spray",
        "Airbrush",
        BrushTip::Spray,
        0.06,
        0.36,
        0.44,
        0.0,
    ),
    preset(
        "Shadow Mist",
        "Airbrush",
        BrushTip::Spray,
        0.10,
        0.28,
        0.30,
        0.0,
    ),
    preset(
        "Bloom Airbrush",
        "Airbrush",
        BrushTip::Airbrush,
        0.01,
        0.82,
        0.48,
        0.0,
    ),
    preset(
        "Soft Shadow",
        "Airbrush",
        BrushTip::Airbrush,
        0.06,
        0.34,
        0.38,
        0.0,
    ),
    // Paint & Mix
    preset(
        "Watercolor Light",
        "Paint & Mix",
        BrushTip::Watercolor,
        0.28,
        0.44,
        0.46,
        0.0,
    ),
    preset(
        "Watercolor Dense",
        "Paint & Mix",
        BrushTip::Watercolor,
        0.46,
        0.72,
        0.72,
        0.0,
    ),
    preset(
        "Watercolor Edge",
        "Paint & Mix",
        BrushTip::Watercolor,
        0.66,
        0.58,
        0.64,
        0.0,
    ),
    preset(
        "Flat Brush",
        "Paint & Mix",
        BrushTip::Chisel,
        0.86,
        0.78,
        0.92,
        0.0,
    ),
    preset(
        "Flat Wash",
        "Paint & Mix",
        BrushTip::Chisel,
        0.42,
        0.54,
        0.60,
        0.0,
    ),
    preset(
        "Smudge",
        "Paint & Mix",
        BrushTip::Smudge,
        0.34,
        0.40,
        0.54,
        0.0,
    ),
    preset(
        "Opaque Gouache",
        "Paint & Mix",
        BrushTip::Watercolor,
        0.82,
        0.92,
        0.94,
        0.0,
    ),
    preset(
        "Dry Watercolor",
        "Paint & Mix",
        BrushTip::Watercolor,
        0.18,
        0.34,
        0.42,
        0.0,
    ),
    // Marker
    preset(
        "Felt Tip Pen",
        "Marker",
        BrushTip::Marker,
        0.78,
        0.88,
        0.96,
        0.0,
    ),
    preset(
        "Alcohol Marker",
        "Marker",
        BrushTip::Marker,
        0.34,
        0.64,
        0.58,
        0.0,
    ),
    preset(
        "Brush Marker",
        "Marker",
        BrushTip::Chisel,
        0.58,
        0.82,
        0.86,
        18.0,
    ),
    preset(
        "Broad Marker",
        "Marker",
        BrushTip::Chisel,
        0.76,
        0.90,
        0.92,
        35.0,
    ),
    preset(
        "Soft Marker",
        "Marker",
        BrushTip::Marker,
        0.22,
        0.58,
        0.62,
        0.0,
    ),
    preset(
        "Dry Marker",
        "Marker",
        BrushTip::DryBrush,
        0.42,
        0.66,
        0.74,
        0.0,
    ),
    preset(
        "Twin Marker",
        "Marker",
        BrushTip::Marker,
        0.58,
        0.72,
        0.68,
        0.0,
    ),
    preset(
        "Brush Tip Marker",
        "Marker",
        BrushTip::Chisel,
        0.44,
        0.70,
        0.82,
        28.0,
    ),
    // Ink
    preset("Sumi Ink", "Ink", BrushTip::Round, 0.52, 0.86, 0.92, 0.0),
    preset("Brush Ink", "Ink", BrushTip::Chisel, 0.32, 0.78, 0.88, 42.0),
    preset("Dry Ink", "Ink", BrushTip::DryBrush, 0.56, 0.72, 0.86, 0.0),
    preset(
        "Wet Ink Look",
        "Ink",
        BrushTip::Watercolor,
        0.20,
        0.58,
        0.70,
        0.0,
    ),
    preset(
        "Calligraphy",
        "Ink",
        BrushTip::Chisel,
        0.92,
        1.00,
        1.00,
        48.0,
    ),
    preset(
        "Soft Brush Ink",
        "Ink",
        BrushTip::Round,
        0.16,
        0.72,
        0.80,
        0.0,
    ),
    preset(
        "Expressive Ink",
        "Ink",
        BrushTip::Chisel,
        0.26,
        0.84,
        0.92,
        34.0,
    ),
    preset("Outline Ink", "Ink", BrushTip::Round, 0.98, 0.90, 1.00, 0.0),
    // Texture
    preset(
        "Rough Graphite",
        "Texture",
        BrushTip::Pencil,
        0.14,
        0.82,
        0.76,
        0.0,
    ),
    preset(
        "Grain Pencil",
        "Texture",
        BrushTip::Pencil,
        0.30,
        0.52,
        0.68,
        0.0,
    ),
    preset(
        "Paper Charcoal",
        "Texture",
        BrushTip::Pencil,
        0.08,
        0.62,
        0.58,
        0.0,
    ),
    preset(
        "Pastel Soft",
        "Texture",
        BrushTip::Pencil,
        0.22,
        0.42,
        0.64,
        0.0,
    ),
    preset(
        "Pastel Hard",
        "Texture",
        BrushTip::Pencil,
        0.68,
        0.78,
        0.84,
        0.0,
    ),
    preset(
        "Dry Brush",
        "Texture",
        BrushTip::DryBrush,
        0.72,
        0.36,
        0.76,
        0.0,
    ),
    preset(
        "Sponge Texture",
        "Texture",
        BrushTip::Spray,
        0.16,
        0.54,
        0.62,
        0.0,
    ),
    preset(
        "Stipple Brush",
        "Texture",
        BrushTip::Spray,
        0.04,
        0.22,
        0.46,
        0.0,
    ),
    // Special
    preset(
        "Soft Erase Look",
        "Special",
        BrushTip::Airbrush,
        0.04,
        0.72,
        0.42,
        0.0,
    ),
    preset(
        "Edge Blender",
        "Special",
        BrushTip::Smudge,
        0.68,
        0.56,
        0.62,
        0.0,
    ),
    preset(
        "Soft Blender",
        "Special",
        BrushTip::Smudge,
        0.12,
        0.32,
        0.40,
        0.0,
    ),
    preset(
        "Chisel Detail",
        "Special",
        BrushTip::Chisel,
        0.98,
        0.88,
        0.96,
        12.0,
    ),
    preset(
        "Round Detail",
        "Special",
        BrushTip::Round,
        1.00,
        0.94,
        1.00,
        0.0,
    ),
    preset(
        "Wash Texture",
        "Special",
        BrushTip::Spray,
        0.12,
        0.40,
        0.50,
        0.0,
    ),
    preset(
        "Feather Blender",
        "Special",
        BrushTip::Smudge,
        0.08,
        0.24,
        0.34,
        0.0,
    ),
    preset(
        "Hard Detail",
        "Special",
        BrushTip::Round,
        1.00,
        1.00,
        1.00,
        0.0,
    ),
    // Pen — additional studio, monoline and drafting variants
    preset("Studio Pen", "Pen", BrushTip::Round, 1.00, 0.96, 0.98, 0.0),
    preset(
        "Monoline Pen",
        "Pen",
        BrushTip::Round,
        0.96,
        0.92,
        0.96,
        0.0,
    ),
    preset(
        "Drafting Pen",
        "Pen",
        BrushTip::Round,
        1.00,
        0.78,
        0.92,
        0.0,
    ),
    preset("Flex Nib", "Pen", BrushTip::Chisel, 0.88, 0.88, 0.98, 16.0),
    preset(
        "Fine Liner 02",
        "Pen",
        BrushTip::Round,
        1.00,
        0.70,
        0.88,
        0.0,
    ),
    // Pencil — harder, softer and loose-sketch graphite recipes
    preset(
        "Graphite 4H",
        "Pencil",
        BrushTip::Pencil,
        0.80,
        0.42,
        0.48,
        0.0,
    ),
    preset(
        "Graphite 4B",
        "Pencil",
        BrushTip::Pencil,
        0.24,
        0.78,
        0.84,
        0.0,
    ),
    preset(
        "Graphite 8B",
        "Pencil",
        BrushTip::Pencil,
        0.10,
        0.92,
        0.96,
        0.0,
    ),
    preset(
        "Colored Pencil",
        "Pencil",
        BrushTip::Pencil,
        0.46,
        0.52,
        0.72,
        0.0,
    ),
    preset(
        "Loose Sketch",
        "Pencil",
        BrushTip::Pencil,
        0.30,
        0.64,
        0.70,
        0.0,
    ),
    // Airbrush — narrow, broad, low-flow and particle variants
    preset(
        "Airbrush Ultra Fine",
        "Airbrush",
        BrushTip::Airbrush,
        0.04,
        0.30,
        0.36,
        0.0,
    ),
    preset(
        "Airbrush Wide",
        "Airbrush",
        BrushTip::Airbrush,
        0.02,
        0.82,
        0.30,
        0.0,
    ),
    preset(
        "Airbrush Low Flow",
        "Airbrush",
        BrushTip::Airbrush,
        0.03,
        0.18,
        0.22,
        0.0,
    ),
    preset(
        "Highlight Mist",
        "Airbrush",
        BrushTip::Airbrush,
        0.01,
        0.48,
        0.54,
        0.0,
    ),
    preset(
        "Particle Cloud",
        "Airbrush",
        BrushTip::Spray,
        0.02,
        0.44,
        0.58,
        0.0,
    ),
    // Paint & Mix — glaze, bloom, wash, gouache and blending recipes
    preset(
        "Watercolor Glaze",
        "Paint & Mix",
        BrushTip::Watercolor,
        0.38,
        0.28,
        0.34,
        0.0,
    ),
    preset(
        "Watercolor Bloom",
        "Paint & Mix",
        BrushTip::Watercolor,
        0.08,
        0.56,
        0.48,
        0.0,
    ),
    preset(
        "Watercolor Wash",
        "Paint & Mix",
        BrushTip::Watercolor,
        0.20,
        0.64,
        0.54,
        0.0,
    ),
    preset(
        "Gouache Detail",
        "Paint & Mix",
        BrushTip::Watercolor,
        0.90,
        0.86,
        0.94,
        0.0,
    ),
    preset(
        "Soft Blend Smudge",
        "Paint & Mix",
        BrushTip::Smudge,
        0.18,
        0.46,
        0.42,
        0.0,
    ),
    // Marker — fine/broad chisel, pastel, layering and dry-felt recipes
    preset(
        "Chisel Marker Fine",
        "Marker",
        BrushTip::Chisel,
        0.82,
        0.76,
        0.90,
        18.0,
    ),
    preset(
        "Chisel Marker Bold",
        "Marker",
        BrushTip::Chisel,
        0.72,
        0.94,
        0.98,
        35.0,
    ),
    preset(
        "Pastel Marker",
        "Marker",
        BrushTip::Marker,
        0.22,
        0.46,
        0.64,
        0.0,
    ),
    preset(
        "Layering Marker",
        "Marker",
        BrushTip::Marker,
        0.42,
        0.48,
        0.54,
        0.0,
    ),
    preset(
        "Dry Felt Marker",
        "Marker",
        BrushTip::DryBrush,
        0.52,
        0.58,
        0.72,
        0.0,
    ),
    // Ink — detail, broad sumi, comic and lettering profiles
    preset(
        "Sumi Detail",
        "Ink",
        BrushTip::Round,
        0.86,
        0.74,
        0.90,
        0.0,
    ),
    preset(
        "Sumi Broad",
        "Ink",
        BrushTip::Chisel,
        0.38,
        0.90,
        0.96,
        40.0,
    ),
    preset(
        "Comic Inker",
        "Ink",
        BrushTip::Round,
        1.00,
        0.94,
        1.00,
        0.0,
    ),
    preset(
        "Brush Lettering",
        "Ink",
        BrushTip::Chisel,
        0.42,
        0.90,
        0.96,
        32.0,
    ),
    preset(
        "Contour Ink",
        "Ink",
        BrushTip::Round,
        0.74,
        0.76,
        0.90,
        0.0,
    ),
    // Texture — canvas grain, speckle, pastel, charcoal and bristle recipes
    preset(
        "Canvas Grain",
        "Texture",
        BrushTip::Pencil,
        0.18,
        0.58,
        0.64,
        0.0,
    ),
    preset(
        "Speckle Scatter",
        "Texture",
        BrushTip::Spray,
        0.02,
        0.32,
        0.52,
        0.0,
    ),
    preset(
        "Dusty Pastel",
        "Texture",
        BrushTip::Pencil,
        0.16,
        0.48,
        0.56,
        0.0,
    ),
    preset(
        "Charcoal Grain",
        "Texture",
        BrushTip::Pencil,
        0.06,
        0.68,
        0.62,
        0.0,
    ),
    preset(
        "Dry Bristle",
        "Texture",
        BrushTip::DryBrush,
        0.62,
        0.44,
        0.82,
        0.0,
    ),
    // Special — soft/directional blending and chisel/particle variants
    preset(
        "Soft Edge Blender",
        "Special",
        BrushTip::Smudge,
        0.06,
        0.24,
        0.28,
        0.0,
    ),
    preset(
        "Directional Blender",
        "Special",
        BrushTip::Smudge,
        0.42,
        0.34,
        0.44,
        0.0,
    ),
    preset(
        "Fine Chisel",
        "Special",
        BrushTip::Chisel,
        0.98,
        0.84,
        0.96,
        10.0,
    ),
    preset(
        "Wide Chisel",
        "Special",
        BrushTip::Chisel,
        0.58,
        0.88,
        0.92,
        45.0,
    ),
    preset(
        "Particle Wash",
        "Special",
        BrushTip::Spray,
        0.08,
        0.52,
        0.54,
        0.0,
    ),
];

#[derive(Debug, Clone)]
pub struct Brush {
    pub kind: BrushKind,
    pub tip: BrushTip,
    pub angle_degrees: f32,
    pub pressure_curve: PressureCurve,
    pub tilt_dynamics: TiltDynamics,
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
            pressure_curve: PressureCurve::default(),
            tilt_dynamics: TiltDynamics::default(),
            size: 20.0,
            hardness: 0.9,
            opacity: 1.0,
            flow: 1.0,
            spacing: 0.25,
            color: [0, 0, 0, 255],
        }
    }
}

#[cfg(test)]
mod stylus_input_tests {
    use super::*;

    #[test]
    fn invalid_stylus_axes_degrade_to_neutral_and_valid_axes_are_bounded() {
        assert_eq!(
            StylusInput {
                tilt_radians: f32::NAN,
                orientation_radians: f32::INFINITY,
            }
            .sanitized(),
            StylusInput::default()
        );
        let bounded = StylusInput {
            tilt_radians: f32::MAX,
            orientation_radians: f32::MAX,
        }
        .sanitized();
        assert_eq!(bounded.tilt_radians, MAX_STYLUS_TILT_RADIANS);
        assert!(bounded.orientation_radians >= -std::f32::consts::PI);
        assert!(bounded.orientation_radians < std::f32::consts::PI);
    }

    #[test]
    fn orientation_interpolation_uses_the_shortest_arc_across_pi() {
        let halfway = StylusInput {
            tilt_radians: 0.0,
            orientation_radians: std::f32::consts::PI - 0.1,
        }
        .interpolate(
            StylusInput {
                tilt_radians: MAX_STYLUS_TILT_RADIANS,
                orientation_radians: -std::f32::consts::PI + 0.1,
            },
            0.5,
        );
        assert!((halfway.tilt_radians - MAX_STYLUS_TILT_RADIANS * 0.5).abs() < 1e-6);
        assert!((halfway.orientation_radians.abs() - std::f32::consts::PI).abs() < 1e-5);
    }

    #[test]
    fn tilt_dynamics_default_is_disabled_and_valid() {
        let settings = TiltDynamics::default();
        assert!(!settings.enabled);
        assert!(settings.is_valid());
    }
}

#[cfg(test)]
mod preset_tests {
    use super::*;

    #[test]
    fn built_in_library_has_104_named_presets_in_eight_categories() {
        assert_eq!(BUILTIN_BRUSH_PRESETS.len(), 104);
        let categories = [
            "Pen",
            "Pencil",
            "Airbrush",
            "Paint & Mix",
            "Marker",
            "Ink",
            "Texture",
            "Special",
        ];
        for category in categories {
            assert_eq!(
                BUILTIN_BRUSH_PRESETS
                    .iter()
                    .filter(|p| p.category == category)
                    .count(),
                13
            );
        }
        for preset in BUILTIN_BRUSH_PRESETS {
            assert!(!preset.name.is_empty());
            assert!((0.0..=1.0).contains(&preset.hardness));
            assert!((0.0..=1.0).contains(&preset.flow));
            assert!((0.0..=1.0).contains(&preset.opacity));
            assert!(preset.angle_degrees.is_finite());
        }
    }

    #[test]
    fn preset_names_are_unique() {
        for (index, preset) in BUILTIN_BRUSH_PRESETS.iter().enumerate() {
            assert!(
                !BUILTIN_BRUSH_PRESETS[..index]
                    .iter()
                    .any(|other| other.name == preset.name)
            );
        }
    }
}

#[cfg(test)]
mod pressure_curve_tests {
    use super::PressureCurve;

    #[test]
    fn default_curve_is_exactly_linear() {
        let curve = PressureCurve::default();
        for step in 0..=100 {
            let pressure = step as f32 / 100.0;
            assert!((curve.apply(pressure) - pressure).abs() <= f32::EPSILON);
        }
    }

    #[test]
    fn custom_curve_maps_light_medium_and_firm_pressure_anchors() {
        let curve = PressureCurve {
            low: 0.08,
            mid: 0.42,
            high: 1.0,
        };
        assert!(curve.is_valid());
        assert!((curve.apply(0.0) - 0.08).abs() < 0.0001);
        assert!((curve.apply(0.5) - 0.42).abs() < 0.0001);
        assert!((curve.apply(1.0) - 1.0).abs() < 0.0001);
        assert!(curve.apply(0.25) < curve.apply(0.5));
        assert!(curve.apply(0.75) < curve.apply(1.0));
    }

    #[test]
    fn invalid_curve_falls_back_to_sanitized_identity_input() {
        let invalid = PressureCurve {
            low: 0.8,
            mid: 0.2,
            high: 1.2,
        };
        assert!(!invalid.is_valid());
        assert_eq!(invalid.apply(0.35), 0.35);
        assert_eq!(invalid.apply(f32::NAN), 0.0);
        assert_eq!(PressureCurve::default().apply(-1.0), 0.0);
        assert_eq!(PressureCurve::default().apply(2.0), 1.0);
    }
}
