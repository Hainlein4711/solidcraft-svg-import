#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

mod design_gen;
mod geom;
mod path;
mod xml;

#[cfg(target_arch = "wasm32")]
mod component {
    wit_bindgen::generate!({ path: "wit", world: "importer-dialog-plugin" });

    use craft::plugin::types::{FieldFailure, PluginError};
    use craft::plugin::{design, source};
    use exports::craft::plugin::dialog_provider;
    use exports::craft::plugin::importer::Guest;
    use serde_json::{Value, json};

    use crate::design_gen::{ImportOptions, build_design};
    use crate::geom::extract_scene;
    use crate::inspect_svg_prefix;
    use crate::xml::parse_xml;

    struct SvgImporter;

    fn invalid(field: &str, reason: impl Into<String>) -> PluginError {
        PluginError::InvalidInput(FieldFailure {
            field: field.into(),
            reason: reason.into(),
        })
    }

    impl Guest for SvgImporter {
        fn import_file(
            entry: String,
            file: source::FileInfo,
            options_json: String,
        ) -> Result<String, PluginError> {
            if entry != "import" {
                return Err(PluginError::Unsupported(format!(
                    "unknown importer entry '{entry}'"
                )));
            }

            let raw_opts: Value = if options_json.trim().is_empty() {
                Value::Object(Default::default())
            } else {
                serde_json::from_str(&options_json)
                    .map_err(|e| invalid("options", format!("invalid options JSON: {e}")))?
            };
            let opts = ImportOptions::from_json(&raw_opts);

            let mut bytes = Vec::with_capacity(file.size.min(8 * 1024 * 1024) as usize);
            while (bytes.len() as u64) < file.size {
                let chunk = source::read("", bytes.len() as u64, 1 << 20)?;
                if chunk.is_empty() {
                    break;
                }
                bytes.extend_from_slice(&chunk);
                if bytes.len() > 8 * 1024 * 1024 {
                    return Err(invalid("file", "SVG file exceeds 8 MiB limit"));
                }
            }

            let text = String::from_utf8(bytes)
                .map_err(|e| invalid("file", format!("SVG file is not valid UTF-8: {e}")))?;
            let root = parse_xml(&text).map_err(|e| invalid("file", e))?;
            let scene = extract_scene(
                &root,
                opts.dpi,
                opts.scale_factor,
                opts.curve_segments,
                opts.flip_y,
            );
            let (design_str, report) =
                build_design(&scene, &opts).map_err(PluginError::Unsupported)?;

            for slice in design_str.as_bytes().chunks(512 * 1024) {
                design::write(slice)?;
            }
            Ok(report.to_string())
        }
    }

    impl dialog_provider::Guest for SvgImporter {
        fn update_fields(_entry: String, context_json: String) -> Result<String, PluginError> {
            let ctx: Value = serde_json::from_str(&context_json)
                .map_err(|e| invalid("context", format!("invalid context JSON: {e}")))?;
            let dpi = ctx
                .get("values")
                .and_then(|v| v.get("dpi"))
                .and_then(Value::as_f64)
                .unwrap_or(96.0);
            let Ok(prefix) = source::read("", 0, 65_536) else {
                return Ok(json!({ "fields": {} }).to_string());
            };
            let text = String::from_utf8_lossy(&prefix);
            Ok(inspect_svg_prefix(&text, dpi).to_string())
        }
    }

    export!(SvgImporter);
}

pub fn inspect_svg_prefix(prefix: &str, dpi: f64) -> serde_json::Value {
    let shape_count = ["<path", "<rect", "<circle", "<ellipse", "<polygon", "<polyline"]
        .iter()
        .map(|tag| prefix.matches(tag).count())
        .sum::<usize>();
    if let Ok(root) = xml::parse_xml(prefix) {
        let scene = geom::extract_scene(&root, dpi, 1.0, 8, true);
        let (min_x, min_y, max_x, max_y) = scene.groups.iter().fold(
            (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY),
            |acc, g| {
                g.outer.iter().fold(acc, |(ax0, ay0, ax1, ay1), &[x, y]| {
                    (ax0.min(x), ay0.min(y), ax1.max(x), ay1.max(y))
                })
            },
        );
        if min_x.is_finite() && max_x.is_finite() {
            let w = (max_x - min_x).max(0.0);
            let h = (max_y - min_y).max(0.0);
            return serde_json::json!({
                "fields": {
                    "scale_factor": {
                        "description": format!(
                            "Detected SVG: {:.1} × {:.1} mm ({} closed contour(s), {} shape tag(s)). Scale multiplier applied to SVG units.",
                            w, h, scene.groups.len(), shape_count
                        )
                    }
                }
            });
        }
    }
    serde_json::json!({
        "fields": {
            "scale_factor": {
                "description": format!(
                    "Detected SVG prefix (~{} shape tag(s)). Scale multiplier applied to SVG units.",
                    shape_count
                )
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use crate::design_gen::{ImportOptions, build_design};
    use crate::geom::{extract_scene, signed_area};
    use crate::path::{parse_path_d, parse_transform};
    use crate::xml::parse_xml;

    #[test]
    fn xml_parses_nested_groups_and_attributes() {
        let svg = r#"<?xml version="1.0"?><svg width="40mm" height="40mm"><g transform="translate(5,5)"><rect x="0" y="0" width="20" height="10"/></g></svg>"#;
        let root = parse_xml(svg).unwrap();
        assert_eq!(root.tag, "svg");
        assert_eq!(root.children.len(), 1);
    }

    #[test]
    fn path_parses_move_line_and_close() {
        let loops = parse_path_d("M 0 0 L 20 0 L 20 10 L 0 10 Z", 12);
        assert_eq!(loops.len(), 1);
        assert_eq!(loops[0].points.len(), 4);
    }

    #[test]
    fn path_parses_cubic_and_quadratic_beziers() {
        let loops = parse_path_d("M 0 0 C 10 0 20 10 20 20 Q 10 30 0 20 Z", 8);
        assert_eq!(loops.len(), 1);
        assert!(loops[0].points.len() > 10);
    }

    #[test]
    fn path_parses_elliptical_arc_with_compact_flags() {
        let loops = parse_path_d("M 10 0 A 10 10 0 0120 10 L 10 10 Z", 8);
        assert_eq!(loops.len(), 1);
        assert!(loops[0].points.len() >= 4);
    }

    #[test]
    fn transform_parses_translate_scale_rotate() {
        let m = parse_transform("translate(10, 20) scale(2)");
        let p = m.apply([3.0, 4.0]);
        assert!((p[0] - 16.0).abs() < 1e-9);
        assert!((p[1] - 28.0).abs() < 1e-9);
    }

    #[test]
    fn scene_nests_hole_inside_outer_square() {
        let svg = r#"<svg width="100mm" height="100mm" viewBox="0 0 100 100">
            <rect x="0" y="0" width="80" height="80"/>
            <circle cx="40" cy="40" r="15"/>
        </svg>"#;
        let root = parse_xml(svg).unwrap();
        let scene = extract_scene(&root, 96.0, 1.0, 16, true);
        assert_eq!(scene.groups.len(), 1);
        assert_eq!(scene.groups[0].holes.len(), 1);
        assert!(signed_area(&scene.groups[0].outer) > 0.0);
        assert!(signed_area(&scene.groups[0].holes[0]) < 0.0);
    }

    #[test]
    fn design_gen_emits_relief_plate_and_extrude() {
        let svg = r#"<svg width="50mm" height="50mm" viewBox="0 0 50 50"><rect x="10" y="10" width="30" height="30"/></svg>"#;
        let root = parse_xml(svg).unwrap();
        let scene = extract_scene(&root, 96.0, 1.0, 12, true);
        let opts = ImportOptions {
            mode: "relief-plate".to_string(),
            ..Default::default()
        };
        let (_, report) = build_design(&scene, &opts).unwrap();
        assert_eq!(report["details"]["bodies_imported"], 2);
    }

    #[test]
    fn design_gen_sketch_only_emits_zero_bodies() {
        let svg = r#"<svg width="50mm" height="50mm" viewBox="0 0 50 50"><polygon points="0,0 40,0 20,30"/></svg>"#;
        let root = parse_xml(svg).unwrap();
        let scene = extract_scene(&root, 96.0, 1.0, 12, true);
        let opts = ImportOptions {
            mode: "sketch-only".to_string(),
            ..Default::default()
        };
        let (_, report) = build_design(&scene, &opts).unwrap();
        assert_eq!(report["details"]["bodies_imported"], 0);
        assert_eq!(report["details"]["sketches_generated"], 1);
    }

    #[test]
    fn empty_svg_is_rejected() {
        let root = parse_xml("<svg width='10mm' height='10mm'></svg>").unwrap();
        let scene = extract_scene(&root, 96.0, 1.0, 12, true);
        assert!(build_design(&scene, &ImportOptions::default()).is_err());
    }

    #[test]
    fn rounded_rect_and_ellipse_extract_cleanly() {
        let svg = r#"<svg width="80mm" height="40mm" viewBox="0 0 80 40">
            <rect x="2" y="2" width="30" height="20" rx="4"/>
            <ellipse cx="55" cy="20" rx="12" ry="8"/>
        </svg>"#;
        let root = parse_xml(svg).unwrap();
        let scene = extract_scene(&root, 96.0, 1.0, 12, true);
        assert_eq!(scene.groups.len(), 2);
    }

    #[test]
    fn file_aware_prefix_inspector_reports_dimensions() {
        let svg = r#"<svg width="80mm" height="40mm" viewBox="0 0 80 40"><rect x="0" y="0" width="80" height="40"/></svg>"#;
        let out = crate::inspect_svg_prefix(svg, 96.0);
        let desc = out["fields"]["scale_factor"]["description"].as_str().unwrap();
        assert!(desc.contains("80.0 × 40.0 mm"));
    }

    #[test]
    fn file_aware_prefix_inspector_handles_truncated_prefix() {
        let partial = r#"<svg width="100mm" height="50mm"><path d="M0 0 L10 10"/><circle cx="5" cy="5" r="2"/>"#;
        let out = crate::inspect_svg_prefix(partial, 96.0);
        let desc = out["fields"]["scale_factor"]["description"].as_str().unwrap();
        assert!(desc.contains("2 shape tag(s)"));
    }
}
