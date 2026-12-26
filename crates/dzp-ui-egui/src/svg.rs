//! Stream committed geometry directly, without viewport coordinates or decimal truncation.
use core_vector::{
    Color, FillRule, NodeKind, PathCommand, StrokeCap, StrokeJoin, VectorDocument, VectorNode,
    scene_io::{decode_scene, encode_scene},
    transform_session::VectorTransformSession,
};
use std::{
    io::{self, BufWriter, Write},
    path::Path,
};

pub(crate) struct Svg {
    scene: Vec<u8>,
    pub(crate) filename: String,
}
impl Svg {
    pub(crate) fn capture(session: &VectorTransformSession) -> Result<Self, String> {
        let doc = session.committed_document().map_err(|e| e.to_string())?;
        Ok(Self {
            scene: encode_scene(doc).map_err(|e| e.to_string())?,
            filename: format!(
                "{}.svg",
                crate::project_paths::safe_project_stem(doc.name())
            ),
        })
    }
    pub(crate) fn write(self, path: &Path) -> Result<(), String> {
        let doc = decode_scene(&self.scene).map_err(|e| e.to_string())?;
        let mut out = BufWriter::new(std::fs::File::create(path).map_err(|e| e.to_string())?);
        document(&mut out, &doc)
            .and_then(|_| out.flush())
            .map_err(|e| e.to_string())
    }
}
fn document(out: &mut impl Write, doc: &VectorDocument) -> io::Result<()> {
    let (w, h) = (doc.canvas().width(), doc.canvas().height());
    writeln!(
        out,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">"#
    )?;
    for layer in doc.layers() {
        write!(
            out,
            r#"<g opacity="{}"{}>"#,
            f64::from(layer.opacity()) / 255.,
            if layer.visible() {
                ""
            } else {
                r#" display="none""#
            }
        )?;
        nodes(out, layer.nodes())?;
        writeln!(out, "</g>")?;
    }
    writeln!(out, "</svg>")
}
fn paint(out: &mut impl Write, key: &str, c: Color) -> io::Result<()> {
    write!(
        out,
        " {key}=\"#{:02x}{:02x}{:02x}\" {key}-opacity=\"{}\"",
        c.red,
        c.green,
        c.blue,
        f64::from(c.alpha) / 255.
    )
}
fn nodes(out: &mut impl Write, list: &[VectorNode]) -> io::Result<()> {
    for node in list {
        use NodeKind::*;
        let m = node.transform();
        let matrix = format!("matrix({} {} {} {} {} {})", m.a, m.b, m.c, m.d, m.e, m.f);
        match node.kind() {
            Group { children } => {
                write!(out, r#"<g transform="{matrix}">"#)?;
                nodes(out, children)?;
                writeln!(out, "</g>")?;
                continue;
            }
            Rect(r) => write!(
                out,
                r#"<rect x="{}" y="{}" width="{}" height="{}" rx="{}" ry="{}""#,
                r.x, r.y, r.width, r.height, r.radius_x, r.radius_y
            )?,
            Line(l) => write!(
                out,
                r#"<line x1="{}" y1="{}" x2="{}" y2="{}""#,
                l.start.x, l.start.y, l.end.x, l.end.y
            )?,
            Ellipse(e) => write!(
                out,
                r#"<ellipse cx="{}" cy="{}" rx="{}" ry="{}""#,
                e.center.x, e.center.y, e.radius_x, e.radius_y
            )?,
            Circle(c) => write!(
                out,
                r#"<circle cx="{}" cy="{}" r="{}""#,
                c.center.x, c.center.y, c.radius
            )?,
            Polyline { points } | Polygon { points } => {
                let tag = if matches!(node.kind(), Polygon { .. }) {
                    "polygon"
                } else {
                    "polyline"
                };
                write!(out, "<{tag} points=\"")?;
                for p in points {
                    write!(out, "{},{} ", p.x, p.y)?;
                }
                write!(out, "\"")?;
            }
            Path(p) => {
                write!(out, "<path d=\"")?;
                for cmd in &p.commands {
                    use PathCommand::*;
                    match cmd {
                        MoveTo(p) => write!(out, "M{} {}", p.x, p.y)?,
                        LineTo(p) => write!(out, "L{} {}", p.x, p.y)?,
                        QuadTo { control, to } => {
                            write!(out, "Q{} {} {} {}", control.x, control.y, to.x, to.y)?
                        }
                        CubicTo {
                            control1,
                            control2,
                            to,
                        } => write!(
                            out,
                            "C{} {} {} {} {} {}",
                            control1.x, control1.y, control2.x, control2.y, to.x, to.y
                        )?,
                        ArcTo {
                            radius_x,
                            radius_y,
                            rotation_degrees,
                            large_arc,
                            sweep,
                            to,
                        } => write!(
                            out,
                            "A{radius_x} {radius_y} {rotation_degrees} {} {} {} {}",
                            u8::from(*large_arc),
                            u8::from(*sweep),
                            to.x,
                            to.y
                        )?,
                        Close => write!(out, "Z")?,
                    }
                }
                write!(out, "\"")?;
            }
            Text(_) | OpaqueSvg(_) => {
                return Err(io::Error::other(
                    "Unsupported text or embedded SVG. Save as DZV to preserve the scene.",
                ));
            }
        }
        write!(out, r#" transform="{matrix}""#)?;
        let s = node.style();
        if let Some(c) = s.fill {
            paint(out, "fill", c)?;
        } else {
            write!(out, r#" fill="none""#)?;
        }
        if s.fill_rule == FillRule::EvenOdd {
            write!(out, r#" fill-rule="evenodd""#)?;
        }
        if let Some(st) = &s.stroke {
            paint(out, "stroke", st.color)?;
            let cap = match st.cap {
                StrokeCap::Butt => "butt",
                StrokeCap::Round => "round",
                StrokeCap::Square => "square",
            };
            let join = match st.join {
                StrokeJoin::Miter => "miter",
                StrokeJoin::Round => "round",
                StrokeJoin::Bevel => "bevel",
            };
            write!(
                out,
                r#" stroke-width="{}" stroke-linecap="{cap}" stroke-linejoin="{join}" stroke-miterlimit="{}""#,
                st.width, st.miter_limit
            )?;
            if !st.dash_array.is_empty() {
                write!(out, " stroke-dasharray=\"")?;
                for d in &st.dash_array {
                    write!(out, "{d} ")?;
                }
                write!(out, "\"")?;
            }
        }
        writeln!(out, "/>")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vector_workspace::{Tool, VectorWorkspace};
    use core_vector::Point;
    #[test]
    fn svg_preserves_geometry_and_ignores_subsequent_edits() {
        let mut w = VectorWorkspace::new("Sticker", core_model::CanvasSize::new(401, 301).unwrap())
            .unwrap();
        let a = Point::new(12.123_456_789_012_344, 3.5);
        let b = Point::new(200.25, 99.);
        for t in [Tool::Rectangle, Tool::Ellipse, Tool::Line, Tool::Pen] {
            w.add(t, a, b, vec![a, b], Color::rgba(22, 22, 24, 128), 2.125)
                .unwrap();
        }
        w.begin_move().unwrap();
        assert!(Svg::capture(&w.session).is_err());
        w.preview_move(Point::new(5.25, -2.)).unwrap();
        w.finish_move().unwrap();
        let snap = Svg::capture(&w.session).unwrap();
        assert!(snap.filename.ends_with(".svg"));
        w.undo().unwrap();
        let path = std::env::temp_dir().join(format!("dzp-vector-{}.svg", std::process::id()));
        snap.write(&path).unwrap();
        let s = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        for part in [
            "viewBox=\"0 0 401 301\"",
            "<rect ",
            "<ellipse ",
            "<line ",
            "<polyline ",
            "matrix(1 0 0 1 5.25 -2)",
            "#161618",
            "stroke-opacity=\"0.5019607843137255\"",
            "stroke-width=\"2.125\"",
            "</svg>",
        ] {
            assert!(s.contains(part), "{part}: {s}");
        }
        let x = s
            .split_once("points=\"")
            .unwrap()
            .1
            .split_once(',')
            .unwrap()
            .0;
        assert_eq!(x.parse::<f64>().unwrap().to_bits(), a.x.to_bits());
        assert!(!s.contains("<image"));
    }

    #[test]
    fn rotate_scale_and_undo_preserve_original_scene() {
        let mut w =
            VectorWorkspace::new("Shape", core_model::CanvasSize::new(240, 320).unwrap()).unwrap();
        w.add(
            Tool::Rectangle,
            Point::new(10., 15.),
            Point::new(110., 65.),
            vec![],
            Color::BLACK,
            1.,
        )
        .unwrap();
        let before = encode_scene(w.doc()).unwrap();
        assert!(w.transform_selection(1.1, 15_f64.to_radians()).unwrap());
        let changed = encode_scene(w.doc()).unwrap();
        assert_ne!(changed, before);
        assert!(w.undo().unwrap());
        assert_eq!(encode_scene(w.doc()).unwrap(), before);
        assert!(w.redo().unwrap());
        assert_eq!(encode_scene(w.doc()).unwrap(), changed);
    }
}
