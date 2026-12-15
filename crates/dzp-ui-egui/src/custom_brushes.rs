//! Bounded, app-private storage for named brush settings.
use crate::runtime::BrushSettings;
use core_brush::{BrushTip, PressureCurve, TiltDynamics};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;

const HEADER: &str = "DZP_CUSTOM_BRUSHES_V1";
const MAX_BYTES: u64 = 64 * 1024;
pub(crate) const MAX_BRUSHES: usize = 64;

const TIPS: [BrushTip; 9] = [
    BrushTip::Round,
    BrushTip::Chisel,
    BrushTip::Pencil,
    BrushTip::Airbrush,
    BrushTip::Watercolor,
    BrushTip::Smudge,
    BrushTip::Spray,
    BrushTip::DryBrush,
    BrushTip::Marker,
];

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CustomBrush {
    pub(crate) name: String,
    pub(crate) settings: BrushSettings,
    pub(crate) stabilization: u8,
}

impl CustomBrush {
    pub(crate) fn new(
        name: &str,
        mut settings: BrushSettings,
        stabilization: u8,
    ) -> Option<Self> {
        let name = name.trim();
        if name.is_empty()
            || name.chars().count() > 40
            || name.chars().any(char::is_control)
            || !(core_brush::MIN_BRUSH_SIZE..=core_brush::MAX_BRUSH_SIZE).contains(&settings.size)
            || !(0.0..=1.0).contains(&settings.hardness)
            || !(0.0..=1.0).contains(&settings.opacity)
            || !(0.0..=1.0).contains(&settings.flow)
            || !(-180.0..=180.0).contains(&settings.angle_degrees)
            || !settings.pressure_curve.is_valid()
            || !settings.tilt_dynamics.is_valid()
            || stabilization > 10
        {
            return None;
        }
        // A brush recipe does not own the painter's current colour.
        settings.color = [0, 0, 0, 255];
        Some(Self {
            name: name.to_owned(),
            settings,
            stabilization,
        })
    }

    fn encode(&self) -> String {
        let s = self.settings;
        let tip = TIPS.iter().position(|tip| *tip == s.tip).unwrap_or(0);
        format!(
            "{}\t{} {} {} {} {} {} {} {} {} {} {} {} {}\n",
            self.name,
            tip,
            s.size,
            s.hardness,
            s.opacity,
            s.flow,
            s.angle_degrees,
            s.pressure_curve.low,
            s.pressure_curve.mid,
            s.pressure_curve.high,
            u8::from(s.tilt_dynamics.enabled),
            s.tilt_dynamics.minimum_minor_axis_ratio,
            u8::from(s.eraser),
            self.stabilization,
        )
    }

    fn decode(line: &str) -> Option<Self> {
        let (name, values) = line.split_once('\t')?;
        let mut fields = values.split_whitespace();
        let tip = *TIPS.get(fields.next()?.parse::<usize>().ok()?)?;
        let size = fields.next()?.parse().ok()?;
        let hardness = fields.next()?.parse().ok()?;
        let opacity = fields.next()?.parse().ok()?;
        let flow = fields.next()?.parse().ok()?;
        let angle_degrees = fields.next()?.parse().ok()?;
        let pressure_curve = PressureCurve {
            low: fields.next()?.parse().ok()?,
            mid: fields.next()?.parse().ok()?,
            high: fields.next()?.parse().ok()?,
        };
        let tilt_dynamics = TiltDynamics {
            enabled: parse_bool(fields.next()?)?,
            minimum_minor_axis_ratio: fields.next()?.parse().ok()?,
        };
        let eraser = parse_bool(fields.next()?)?;
        let stabilization = fields.next()?.parse().ok()?;
        if fields.next().is_some() {
            return None;
        }
        Self::new(
            name,
            BrushSettings {
                size,
                hardness,
                opacity,
                flow,
                color: [0, 0, 0, 255],
                tip,
                angle_degrees,
                pressure_curve,
                tilt_dynamics,
                eraser,
            },
            stabilization,
        )
    }
}

fn parse_bool(value: &str) -> Option<bool> {
    match value {
        "0" => Some(false),
        "1" => Some(true),
        _ => None,
    }
}

pub(crate) fn load(path: &Path) -> Vec<CustomBrush> {
    let Ok(file) = File::open(path) else {
        return Vec::new();
    };
    let mut contents = String::new();
    if file
        .take(MAX_BYTES + 1)
        .read_to_string(&mut contents)
        .is_err()
        || contents.len() as u64 > MAX_BYTES
    {
        return Vec::new();
    }
    decode(&contents)
}

fn decode(contents: &str) -> Vec<CustomBrush> {
    let mut lines = contents.lines();
    if lines.next() != Some(HEADER) {
        return Vec::new();
    }
    let mut brushes: Vec<CustomBrush> = Vec::new();
    for brush in lines.filter_map(CustomBrush::decode) {
        if brushes.len() == MAX_BRUSHES {
            break;
        }
        if !brushes.iter().any(|saved| saved.name == brush.name) {
            brushes.push(brush);
        }
    }
    brushes
}

pub(crate) fn save(path: &Path, brushes: &[CustomBrush]) -> io::Result<()> {
    if brushes.len() > MAX_BRUSHES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "too many brushes",
        ));
    }
    let mut contents = format!("{HEADER}\n");
    for brush in brushes {
        contents.push_str(&brush.encode());
    }
    if contents.len() as u64 > MAX_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "library too large",
        ));
    }
    let temporary = path.with_extension("tmp");
    let result = (|| {
        let mut file = File::create(&temporary)?;
        file.write_all(contents.as_bytes())?;
        file.sync_all()?;
        fs::rename(&temporary, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> BrushSettings {
        BrushSettings {
            size: 18.5,
            hardness: 0.8,
            opacity: 0.6,
            flow: 0.9,
            color: [255, 0, 0, 255],
            tip: BrushTip::Chisel,
            angle_degrees: 32.0,
            pressure_curve: PressureCurve::default(),
            tilt_dynamics: TiltDynamics::default(),
            eraser: false,
        }
    }

    #[test]
    fn named_recipe_round_trip_preserves_dynamics_but_not_color() {
        let brush = CustomBrush::new("  Кисть  ", sample(), 7).unwrap();
        assert_eq!(brush.name, "Кисть");
        assert_eq!(brush.settings.color, [0, 0, 0, 255]);
        assert_eq!(CustomBrush::decode(brush.encode().trim_end()), Some(brush));
    }

    #[test]
    fn rejects_bad_names_and_nonfinite_settings() {
        assert!(CustomBrush::new("bad\tname", sample(), 0).is_none());
        assert!(CustomBrush::new("", sample(), 0).is_none());
        assert!(CustomBrush::new("brush", sample(), 11).is_none());
        let mut invalid = sample();
        invalid.size = f32::NAN;
        assert!(CustomBrush::new("brush", invalid, 0).is_none());
    }

    #[test]
    fn skips_invalid_records_and_bounds_count() {
        let mut contents = format!("{HEADER}\ninvalid\n");
        for index in 0..MAX_BRUSHES + 5 {
            let brush = CustomBrush::new(&format!("Brush {index}"), sample(), 0).unwrap();
            contents.push_str(&brush.encode());
            contents.push_str(&brush.encode());
        }
        assert_eq!(decode(&contents).len(), MAX_BRUSHES);
        assert!(decode("invalid header").is_empty());
    }

    #[test]
    fn saves_and_loads_private_snapshot() {
        let path = std::env::temp_dir().join(format!(
            "dzp-custom-brushes-{}-{}.txt",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let brushes = vec![CustomBrush::new("My pen", sample(), 4).unwrap()];
        save(&path, &brushes).unwrap();
        assert_eq!(load(&path), brushes);
        fs::write(&path, "x".repeat(MAX_BYTES as usize + 1)).unwrap();
        assert!(load(&path).is_empty());
        fs::remove_file(path).unwrap();
    }
}
