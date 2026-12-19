//! What the document model reads of the golden DXF files, field for field against ezdxf.
//!
//! `VECSCRIBE_DXF_DOCS` names the dump of ezdxf (made by `dump_doc.py`) and `VECSCRIBE_DXF_INPUTS` the folder of
//! the files; without them the test has nothing to compare and passes.

use serde_json::{Value, json};
use vecscribe_dxf::doc::{BoundaryPath, Data, Edge, Entity, load};
use vecscribe_dxf::math::Vec3;

fn b(x: f64) -> Value {
    json!(x.to_bits() as i64)
}

fn v(p: Vec3) -> Value {
    json!([b(p.x), b(p.y), b(p.z)])
}

fn v2(p: Vec3) -> Value {
    json!([b(p.x), b(p.y)])
}

fn ov(p: Option<Vec3>) -> Value {
    p.map_or(Value::Null, v)
}

fn ov2(p: Option<Vec3>) -> Value {
    p.map_or(Value::Null, v2)
}

fn ob(x: Option<f64>) -> Value {
    x.map_or(Value::Null, b)
}

fn edge(e: &Edge) -> Value {
    match e {
        Edge::Line { start, end } => json!(["L", v2(*start), v2(*end)]),
        Edge::Arc { center, radius, start_angle, end_angle, ccw } => {
            json!(["A", v2(*center), b(*radius), b(*start_angle), b(*end_angle), ccw])
        }
        Edge::Ellipse { center, major_axis, ratio, start_angle, end_angle, ccw } => {
            json!(["E", v2(*center), v2(*major_axis), b(*ratio), b(*start_angle), b(*end_angle), ccw])
        }
        Edge::Spline { degree, rational, periodic, knots, control_points, fit_points, weights, start_tangent, end_tangent } => {
            json!([
                "S",
                degree,
                rational,
                periodic,
                knots.iter().map(|x| b(*x)).collect::<Vec<_>>(),
                control_points.iter().map(|p| v2(*p)).collect::<Vec<_>>(),
                fit_points.iter().map(|p| v2(*p)).collect::<Vec<_>>(),
                weights.iter().map(|x| b(*x)).collect::<Vec<_>>(),
                ov2(*start_tangent),
                ov2(*end_tangent)
            ])
        }
    }
}

fn data(e: &Entity) -> Value {
    match &e.data {
        Data::Line { start, end, extrusion } => json!([v(*start), v(*end), v(*extrusion)]),
        Data::Circle { center, radius, extrusion } => json!([v(*center), b(*radius), v(*extrusion)]),
        Data::Arc { center, radius, start_angle, end_angle, extrusion } => {
            json!([v(*center), b(*radius), b(*start_angle), b(*end_angle), v(*extrusion)])
        }
        Data::Ellipse { center, major_axis, ratio, start_param, end_param, extrusion } => {
            json!([v(*center), v(*major_axis), b(*ratio), b(*start_param), b(*end_param), v(*extrusion)])
        }
        Data::Point { location, angle, extrusion } => json!([v(*location), b(*angle), v(*extrusion)]),
        Data::Solid { vtx, extrusion, invisible_edges, .. } => {
            let vtx: Vec<Value> = vtx.iter().map(|p| v(*p)).collect();
            if e.kind == "3DFACE" { json!([vtx, invisible_edges]) } else { json!([vtx, v(*extrusion)]) }
        }
        Data::Text(t) => json!([
            v(t.insert),
            b(t.height),
            t.text,
            b(t.rotation),
            b(t.oblique),
            t.style,
            b(t.width),
            t.text_generation_flag,
            t.halign,
            t.valign,
            ov(t.align_point),
            b(t.thickness),
            v(t.extrusion),
            t.flags,
            t.tag,
            t.embedded_mtext.is_some()
        ]),
        Data::MText(m) => json!([
            m.text,
            v(m.insert),
            b(m.char_height),
            ob(m.width),
            ob(m.defined_height),
            m.attachment_point,
            m.flow_direction,
            m.style,
            v(m.extrusion),
            ov(m.text_direction),
            ob(m.rotation),
            m.line_spacing_style,
            b(m.line_spacing_factor),
            m.columns.is_some()
        ]),
        Data::LwPolyline { points, flags, const_width, elevation, extrusion } => json!([
            points.iter().map(|p| p.iter().map(|x| b(*x)).collect::<Vec<_>>()).collect::<Vec<_>>(),
            flags,
            b(const_width.unwrap_or(0.0)),
            b(*elevation),
            v(*extrusion)
        ]),
        Data::Polyline { flags, elevation, start_width, end_width, extrusion, vertices, .. } => json!([
            flags,
            v(elevation.unwrap_or(vecscribe_dxf::math::NULLVEC)),
            b(*start_width),
            b(*end_width),
            v(*extrusion),
            vertices
                .iter()
                .map(|x| json!([v(x.location), b(x.start_width), b(x.end_width), b(x.bulge), x.flags]))
                .collect::<Vec<_>>()
        ]),
        Data::Spline(s) => json!([
            s.flags,
            s.degree,
            s.knots.iter().map(|x| b(*x)).collect::<Vec<_>>(),
            s.weights.iter().map(|x| b(*x)).collect::<Vec<_>>(),
            s.control_points.iter().map(|p| v(*p)).collect::<Vec<_>>(),
            s.fit_points.iter().map(|p| v(*p)).collect::<Vec<_>>(),
            ov(s.start_tangent),
            ov(s.end_tangent),
            v(s.extrusion)
        ]),
        Data::Hatch(h) => {
            let paths: Vec<Value> = h
                .paths
                .iter()
                .map(|p| match p {
                    BoundaryPath::Polyline { flags, closed, vertices } => json!([
                        "P",
                        flags,
                        closed,
                        vertices.iter().map(|(x, y, z)| json!([b(*x), b(*y), b(*z)])).collect::<Vec<_>>()
                    ]),
                    BoundaryPath::Edges { flags, edges } => {
                        json!(["E", flags, edges.iter().map(edge).collect::<Vec<_>>()])
                    }
                })
                .collect();
            let pattern = h.pattern.as_ref().map(|lines| {
                lines
                    .iter()
                    .map(|l| {
                        json!([
                            b(l.angle),
                            [b(l.base_point.0), b(l.base_point.1)],
                            [b(l.offset.0), b(l.offset.1)],
                            l.dashes.iter().map(|x| b(*x)).collect::<Vec<_>>()
                        ])
                    })
                    .collect::<Vec<_>>()
            });
            json!([
                v(h.elevation),
                v(h.extrusion),
                h.pattern_name,
                h.solid_fill,
                h.hatch_style,
                h.pattern_type,
                b(h.pattern_angle),
                b(h.pattern_scale),
                h.pattern_double,
                paths,
                pattern,
                h.gradient
            ])
        }
        Data::Insert(i) => json!([
            i.name,
            v(i.insert),
            b(i.xscale),
            b(i.yscale),
            b(i.zscale),
            b(i.rotation),
            i.column_count,
            i.row_count,
            b(i.column_spacing),
            b(i.row_spacing),
            v(i.extrusion),
            i.attribs.iter().map(entity).collect::<Vec<_>>()
        ]),
        Data::Dimension(d) => json!([d.geometry, ov(d.insert), ov(d.text_midpoint), v(d.extrusion)]),
        Data::Leader(l) => json!([
            l.vertices.iter().map(|p| v(*p)).collect::<Vec<_>>(),
            l.dimstyle,
            l.has_arrowhead,
            l.path_type,
            l.annotation_type,
            l.hookline_direction,
            l.has_hookline,
            b(l.text_width),
            l.block_color,
            v(l.horizontal_direction),
            v(l.extrusion)
        ]),
        Data::Wipeout(w) => json!([
            w.insert.map(v),
            w.u_pixel.map(v),
            w.v_pixel.map(v),
            w.image_size.map(v),
            w.clipping_boundary_type,
            w.boundary_path.iter().flatten().map(|p| v2(*p)).collect::<Vec<_>>()
        ]),
        _ => Value::Null,
    }
}

fn entity(e: &Entity) -> Value {
    let g = &e.graphic;
    json!([e.kind, [g.layer, g.linetype, g.color, g.lineweight, ob(g.ltscale), g.invisible, g.paperspace], data(e)])
}

/// The first place two values differ, as a path.
fn first_difference(path: &str, a: &Value, b: &Value) -> Option<String> {
    match (a, b) {
        (Value::Array(x), Value::Array(y)) => {
            for (i, (p, q)) in x.iter().zip(y).enumerate() {
                if let Some(d) = first_difference(&format!("{path}[{i}]"), p, q) {
                    return Some(d);
                }
            }
            (x.len() != y.len()).then(|| format!("{path}: {} items against {}", x.len(), y.len()))
        }
        (Value::Object(x), Value::Object(y)) => {
            for (k, p) in x {
                if let Some(d) = first_difference(&format!("{path}.{k}"), p, y.get(k).unwrap_or(&Value::Null)) {
                    return Some(d);
                }
            }
            None
        }
        _ => (a != b).then(|| format!("{path}: {a} against {b}")),
    }
}

#[test]
fn the_document_is_read_as_ezdxf_reads_it() {
    let (Ok(dump), Ok(inputs)) = (std::env::var("VECSCRIBE_DXF_DOCS"), std::env::var("VECSCRIBE_DXF_INPUTS")) else {
        return;
    };
    let expected: Value = serde_json::from_slice(&std::fs::read(dump).expect("the dump")).expect("JSON");
    let mut failures = Vec::new();
    for (name, want) in expected.as_object().expect("files") {
        let bytes = std::fs::read(format!("{inputs}/{name}")).expect("the file");
        let doc = load(vecscribe_dxf::loader::load(&bytes).expect("tags")).expect("the document");
        let mut blocks: Vec<Value> = doc
            .blocks
            .iter()
            .filter(|b| {
                let k = b.name.to_lowercase();
                !k.starts_with("*model_space") && !k.starts_with("*paper_space")
            })
            .map(|bl| json!([bl.name, v(bl.base_point), bl.entities.iter().map(entity).collect::<Vec<_>>()]))
            .collect();
        blocks.sort_by_key(|x| x[0].as_str().unwrap_or_default().to_owned());
        let mut linetypes: Vec<Value> = doc
            .linetypes
            .iter()
            .map(|l| json!([l.name.to_uppercase(), l.pattern.iter().map(|x| b(*x)).collect::<Vec<_>>()]))
            .collect();
        linetypes.sort_by_key(|x| x[0].as_str().unwrap_or_default().to_owned());
        let mut styles: Vec<Value> = doc.styles.iter().map(|s| json!([s.name, b(s.width), b(s.oblique)])).collect();
        styles.sort_by_key(|x| x[0].as_str().unwrap_or_default().to_owned());
        let got = json!({
            "version": doc.version,
            "header": [
                doc.units(),
                b(doc.header_float("$LTSCALE", 1.0)),
                b(doc.header_float("$PDSIZE", 1.0)),
                doc.header_int("$PDMODE", 0),
                doc.header_int("$MEASUREMENT", 0)
            ],
            "layers": doc.layers.iter().map(|l| json!([l.name, l.flags, l.color, l.linetype, l.lineweight])).collect::<Vec<_>>(),
            "linetypes": linetypes,
            "styles": styles,
            "blocks": blocks,
            "msp": doc.modelspace.iter().map(entity).collect::<Vec<_>>(),
            "psp": if doc.layouts.is_empty() { Vec::new() } else { doc.paperspace.iter().map(entity).collect::<Vec<_>>() },
        });
        for key in ["version", "header", "layers", "linetypes", "styles", "blocks", "msp", "psp"] {
            if let Some(d) = first_difference(&format!("{name}.{key}"), &got[key], &want[key]) {
                failures.push(d);
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
