use serde_json::{Map, Value, json};

use crate::geom::{PolyGroup, SvgScene};
use crate::path::P2;

#[derive(Debug, Clone)]
pub struct ImportOptions {
    pub extrude_height_mm: f64,
    pub mode: String,
    pub base_plate_mm: f64,
    pub base_margin_mm: f64,
    pub scale_factor: f64,
    pub dpi: f64,
    pub curve_segments: usize,
    pub flip_y: bool,
}

impl Default for ImportOptions {
    fn default() -> Self {
        Self {
            extrude_height_mm: 4.0,
            mode: "extrude".to_string(),
            base_plate_mm: 2.0,
            base_margin_mm: 5.0,
            scale_factor: 1.0,
            dpi: 96.0,
            curve_segments: 16,
            flip_y: true,
        }
    }
}

impl ImportOptions {
    pub fn from_json(v: &Value) -> Self {
        let mut o = Self::default();
        if let Some(n) = v.get("extrude_height_mm").and_then(Value::as_f64) {
            o.extrude_height_mm = n.clamp(0.2, 200.0);
        }
        if let Some(s) = v.get("mode").and_then(Value::as_str)
            && matches!(s, "extrude" | "relief-plate" | "sketch-only")
        {
            o.mode = s.to_string();
        }
        if let Some(n) = v.get("base_plate_mm").and_then(Value::as_f64) {
            o.base_plate_mm = n.clamp(0.5, 50.0);
        }
        if let Some(n) = v.get("base_margin_mm").and_then(Value::as_f64) {
            o.base_margin_mm = n.clamp(1.0, 50.0);
        }
        if let Some(n) = v.get("scale_factor").and_then(Value::as_f64) {
            o.scale_factor = n.clamp(0.01, 100.0);
        }
        if let Some(n) = v.get("dpi").and_then(Value::as_f64) {
            o.dpi = n.clamp(72.0, 300.0);
        }
        if let Some(n) = v.get("curve_segments").and_then(Value::as_u64) {
            o.curve_segments = (n as usize).clamp(4, 64);
        }
        if let Some(b) = v.get("flip_y").and_then(Value::as_bool) {
            o.flip_y = b;
        }
        o
    }
}

fn round6(v: f64) -> f64 {
    let r = (v * 1_000_000.0).round() / 1_000_000.0;
    if r == 0.0 { 0.0 } else { r }
}

fn fmt(v: f64) -> String {
    format!("{}", round6(v))
}

fn sketch_json(group: &PolyGroup) -> Value {
    let mut points = vec![json!({"id": "origin", "pos": [0.0, 0.0], "fixed": true})];
    let mut curves = Vec::new();
    let mut line_count = 0_usize;

    let mut add_point = |p: P2| -> usize {
        let id = points.len();
        points.push(json!({
            "id": format!("p{id}"),
            "pos": [round6(p[0]), round6(p[1])],
            "fixed": false
        }));
        id
    };

    for poly in std::iter::once(&group.outer).chain(&group.holes) {
        let ids: Vec<usize> = poly.iter().map(|&p| add_point(p)).collect();
        for i in 0..ids.len() {
            line_count += 1;
            let a = ids[i];
            let b = ids[(i + 1) % ids.len()];
            curves.push(json!({
                "id": format!("l{line_count}"),
                "type": "line",
                "a": a,
                "b": b,
                "construction": false
            }));
        }
    }

    json!({
        "points": points,
        "curves": curves,
        "constraints": [],
        "counters": {"line": line_count, "arc": 0, "circle": 0}
    })
}

pub fn build_design(scene: &SvgScene, opts: &ImportOptions) -> Result<(String, Value), String> {
    if scene.groups.is_empty() {
        return Err("SVG file contains no closed vector shapes to import".to_string());
    }

    let mut features = Vec::new();
    let mut next_id = 1_u64;
    let mut body_names = Vec::new();
    let mut sketches_generated = 0_usize;
    let mut loops_imported = 0_usize;

    if opts.mode == "relief-plate"
        && let Some((min_pt, max_pt)) = scene.bounds
    {
        let m = opts.base_margin_mm;
        let len = (max_pt[0] - min_pt[0]) + 2.0 * m;
        let wid = (max_pt[1] - min_pt[1]) + 2.0 * m;
        let id = next_id;
        next_id += 1;
        let plate_name = "svg_base_plate".to_string();
        features.push(json!({
            "id": id,
            "name": format!("Box{id}"),
            "suppressed": false,
            "type": "box",
            "corner": [round6(min_pt[0] - m), round6(min_pt[1] - m), round6(-opts.base_plate_mm)],
            "length": fmt(len),
            "width": fmt(wid),
            "height": fmt(opts.base_plate_mm),
            "operation": "new_body",
            "body_names": [plate_name],
        }));
        body_names.push(plate_name);
    }

    for (idx, grp) in scene.groups.iter().enumerate() {
        loops_imported += 1 + grp.holes.len();
        let sketch_id = next_id;
        next_id += 1;
        sketches_generated += 1;
        features.push(json!({
            "id": sketch_id,
            "name": format!("Sketch{sketch_id}"),
            "suppressed": false,
            "type": "sketch",
            "plane": {"type": "origin", "name": "XY"},
            "sketch": sketch_json(grp),
        }));

        if opts.mode != "sketch-only" {
            let ext_id = next_id;
            next_id += 1;
            let bname = format!("svg_{}", idx + 1);
            features.push(json!({
                "id": ext_id,
                "name": format!("Extrude{ext_id}"),
                "suppressed": false,
                "type": "extrude",
                "sketch": sketch_id,
                "profiles": {"type": "drawn_material"},
                "operation": "new_body",
                "body_names": [bname],
                "extent": {
                    "distance": fmt(opts.extrude_height_mm),
                    "convention": "total_distance",
                    "direction": "positive"
                }
            }));
            body_names.push(bname);
        }
    }

    let mut bodies_appearances = Map::new();
    for b in &body_names {
        bodies_appearances.insert(
            b.clone(),
            json!({"name": "Custom", "color": [70, 145, 220], "opacity": 1.0}),
        );
    }

    let doc = json!({
        "format": "solidcraft/96",
        "name": "",
        "units": "mm",
        "params": [],
        "features": features,
        "next_id": next_id,
        "next_component_color_index": 0,
        "appearances": {
            "bodies": bodies_appearances
        }
    });

    let report = json!({
        "summary": format!(
            "Imported SVG ({} body/bodies, {} sketch(es), {} loop(s))",
            body_names.len(),
            sketches_generated,
            loops_imported
        ),
        "items": [],
        "details": {
            "bodies_imported": body_names.len(),
            "sketches_generated": sketches_generated,
            "loops_imported": loops_imported,
            "skipped_elements": scene.skipped_elements
        }
    });

    Ok((doc.to_string(), report))
}
