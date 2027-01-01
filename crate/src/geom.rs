use crate::path::{Loop, Mat2, P2, parse_numbers, parse_path_d, parse_transform};
use crate::xml::Element;

#[derive(Debug, Clone)]
pub struct PolyGroup {
    pub outer: Vec<P2>,
    pub holes: Vec<Vec<P2>>,
}

#[derive(Debug, Clone)]
pub struct SvgScene {
    pub groups: Vec<PolyGroup>,
    pub bounds: Option<(P2, P2)>,
    pub skipped_elements: usize,
}

pub fn parse_length_mm(raw: Option<&str>, dpi: f64) -> Option<f64> {
    let s = raw?.trim();
    if s.is_empty() || s.ends_with('%') {
        return None;
    }
    let (num_str, unit) = if let Some(u) = s.strip_suffix("mm") {
        (u, "mm")
    } else if let Some(u) = s.strip_suffix("cm") {
        (u, "cm")
    } else if let Some(u) = s.strip_suffix("in") {
        (u, "in")
    } else if let Some(u) = s.strip_suffix("pt") {
        (u, "pt")
    } else if let Some(u) = s.strip_suffix("pc") {
        (u, "pc")
    } else if let Some(u) = s.strip_suffix("px") {
        (u, "px")
    } else {
        (s, "px")
    };
    let val = num_str.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0)?;
    let px_to_mm = 25.4 / dpi.max(1.0);
    Some(match unit {
        "mm" => val,
        "cm" => val * 10.0,
        "in" => val * 25.4,
        "pt" => val * (25.4 / 72.0),
        "pc" => val * (25.4 / 6.0),
        _ => val * px_to_mm,
    })
}

pub fn extract_scene(
    root: &Element,
    dpi: f64,
    scale_factor: f64,
    curve_segments: usize,
    flip_y: bool,
) -> SvgScene {
    let view_box = root.attr("viewbox").and_then(|vb| {
        let nums = parse_numbers(vb);
        if nums.len() >= 4 && nums[2] > 0.0 && nums[3] > 0.0 {
            Some([nums[0], nums[1], nums[2], nums[3]])
        } else {
            None
        }
    });

    let w_mm = parse_length_mm(root.attr("width"), dpi);
    let h_mm = parse_length_mm(root.attr("height"), dpi);
    let px_to_mm = 25.4 / dpi.max(1.0);

    let (base_mat, ref_h_mm) = match (view_box, w_mm, h_mm) {
        (Some([vx, vy, vw, vh]), Some(wm), Some(hm)) => {
            let sx = wm / vw;
            let sy = hm / vh;
            (Mat2([sx, 0.0, 0.0, sy, -vx * sx, -vy * sy]), hm)
        }
        (Some([vx, vy, vw, vh]), Some(wm), None) => {
            let s = wm / vw;
            (Mat2([s, 0.0, 0.0, s, -vx * s, -vy * s]), vh * s)
        }
        (Some([vx, vy, _vw, vh]), None, Some(hm)) => {
            let s = hm / vh;
            (Mat2([s, 0.0, 0.0, s, -vx * s, -vy * s]), hm)
        }
        (Some([vx, vy, _vw, vh]), None, None) => {
            let s = px_to_mm;
            (Mat2([s, 0.0, 0.0, s, -vx * s, -vy * s]), vh * s)
        }
        (None, _, Some(hm)) => (Mat2([px_to_mm, 0.0, 0.0, px_to_mm, 0.0, 0.0]), hm),
        (None, _, None) => (Mat2([px_to_mm, 0.0, 0.0, px_to_mm, 0.0, 0.0]), 0.0),
    };

    let mut raw_loops = Vec::new();
    let mut skipped = 0_usize;
    collect_element(root, &base_mat, curve_segments, &mut raw_loops, &mut skipped);

    // Clean, scale, and optionally flip Y
    let mut min_pt = [f64::INFINITY, f64::INFINITY];
    let mut max_pt = [f64::NEG_INFINITY, f64::NEG_INFINITY];

    let mut cleaned: Vec<Vec<P2>> = Vec::new();
    for l in raw_loops {
        let mut pts: Vec<P2> = l
            .points
            .into_iter()
            .map(|p| {
                let x = p[0] * scale_factor;
                let y = if flip_y {
                    if ref_h_mm > 0.0 {
                        (ref_h_mm - p[1]) * scale_factor
                    } else {
                        -p[1] * scale_factor
                    }
                } else {
                    p[1] * scale_factor
                };
                [x, y]
            })
            .collect();
        dedup_loop(&mut pts);
        if pts.len() >= 3 && signed_area(&pts).abs() > 1e-4 {
            for p in &pts {
                min_pt[0] = min_pt[0].min(p[0]);
                min_pt[1] = min_pt[1].min(p[1]);
                max_pt[0] = max_pt[0].max(p[0]);
                max_pt[1] = max_pt[1].max(p[1]);
            }
            cleaned.push(pts);
        }
    }

    let bounds = if cleaned.is_empty() {
        None
    } else {
        Some((min_pt, max_pt))
    };

    let groups = nest_loops(cleaned);
    SvgScene {
        groups,
        bounds,
        skipped_elements: skipped,
    }
}

fn collect_element(
    el: &Element,
    parent_mat: &Mat2,
    curve_segments: usize,
    out: &mut Vec<Loop>,
    skipped: &mut usize,
) {
    if matches!(
        el.tag.as_str(),
        "defs" | "clippath" | "mask" | "title" | "desc" | "style" | "metadata" | "lineargradient" | "radialgradient"
    ) {
        return;
    }

    let mat = match el.attr("transform") {
        Some(t) => parent_mat.mul(&parse_transform(t)),
        None => *parent_mat,
    };

    match el.tag.as_str() {
        "svg" | "g" | "a" | "switch" => {
            for ch in &el.children {
                collect_element(ch, &mat, curve_segments, out, skipped);
            }
        }
        "path" => {
            if let Some(d) = el.attr("d") {
                for mut l in parse_path_d(d, curve_segments) {
                    for p in &mut l.points {
                        *p = mat.apply(*p);
                    }
                    out.push(l);
                }
            }
        }
        "rect" => {
            let x = num_attr(el, "x", 0.0);
            let y = num_attr(el, "y", 0.0);
            let w = num_attr(el, "width", 0.0);
            let h = num_attr(el, "height", 0.0);
            if w > 0.0 && h > 0.0 {
                let mut rx = el.attr("rx").and_then(|v| parse_numbers(v).into_iter().next());
                let mut ry = el.attr("ry").and_then(|v| parse_numbers(v).into_iter().next());
                if rx.is_none() {
                    rx = ry;
                }
                if ry.is_none() {
                    ry = rx;
                }
                let rx = rx.unwrap_or(0.0).clamp(0.0, w * 0.5);
                let ry = ry.unwrap_or(0.0).clamp(0.0, h * 0.5);
                let pts = if rx > 1e-6 && ry > 1e-6 {
                    rounded_rect_pts(x, y, w, h, rx, ry, (curve_segments / 2).max(4))
                } else {
                    vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]]
                };
                out.push(Loop {
                    points: pts.into_iter().map(|p| mat.apply(p)).collect(),
                    closed: true,
                });
            }
        }
        "circle" => {
            let cx = num_attr(el, "cx", 0.0);
            let cy = num_attr(el, "cy", 0.0);
            let r = num_attr(el, "r", 0.0);
            if r > 0.0 {
                let n = (curve_segments * 2).max(16);
                let pts = ellipse_pts(cx, cy, r, r, n);
                out.push(Loop {
                    points: pts.into_iter().map(|p| mat.apply(p)).collect(),
                    closed: true,
                });
            }
        }
        "ellipse" => {
            let cx = num_attr(el, "cx", 0.0);
            let cy = num_attr(el, "cy", 0.0);
            let rx = num_attr(el, "rx", 0.0);
            let ry = num_attr(el, "ry", 0.0);
            if rx > 0.0 && ry > 0.0 {
                let n = (curve_segments * 2).max(16);
                let pts = ellipse_pts(cx, cy, rx, ry, n);
                out.push(Loop {
                    points: pts.into_iter().map(|p| mat.apply(p)).collect(),
                    closed: true,
                });
            }
        }
        "polygon" | "polyline" => {
            if let Some(pts_str) = el.attr("points") {
                let nums = parse_numbers(pts_str);
                let pts: Vec<P2> = nums.as_chunks::<2>().0.iter().map(|c| mat.apply([c[0], c[1]])).collect();
                if pts.len() >= 3 {
                    out.push(Loop {
                        points: pts,
                        closed: el.tag == "polygon",
                    });
                }
            }
        }
        "text" | "image" | "use" => {
            *skipped += 1;
        }
        _ => {
            for ch in &el.children {
                collect_element(ch, &mat, curve_segments, out, skipped);
            }
        }
    }
}

fn num_attr(el: &Element, name: &str, default: f64) -> f64 {
    el.attr(name)
        .and_then(|s| parse_numbers(s).into_iter().next())
        .unwrap_or(default)
}

fn ellipse_pts(cx: f64, cy: f64, rx: f64, ry: f64, n: usize) -> Vec<P2> {
    (0..n)
        .map(|i| {
            let a = std::f64::consts::TAU * (i as f64) / (n as f64);
            [cx + rx * a.cos(), cy + ry * a.sin()]
        })
        .collect()
}

fn rounded_rect_pts(x: f64, y: f64, w: f64, h: f64, rx: f64, ry: f64, arc_segs: usize) -> Vec<P2> {
    let mut pts = Vec::new();
    let corners = [
        (x + w - rx, y + ry, -std::f64::consts::FRAC_PI_2, 0.0),
        (x + w - rx, y + h - ry, 0.0, std::f64::consts::FRAC_PI_2),
        (x + rx, y + h - ry, std::f64::consts::FRAC_PI_2, std::f64::consts::PI),
        (x + rx, y + ry, std::f64::consts::PI, 3.0 * std::f64::consts::FRAC_PI_2),
    ];
    for (cx, cy, a0, a1) in corners {
        for s in 0..=arc_segs {
            let a = a0 + (a1 - a0) * (s as f64 / arc_segs as f64);
            pts.push([cx + rx * a.cos(), cy + ry * a.sin()]);
        }
    }
    pts
}

fn dedup_loop(pts: &mut Vec<P2>) {
    let mut clean: Vec<P2> = Vec::with_capacity(pts.len());
    for &p in pts.iter() {
        if let Some(&prev) = clean.last()
            && (p[0] - prev[0]).hypot(p[1] - prev[1]) < 1e-5
        {
            continue;
        }
        clean.push(p);
    }
    if clean.len() >= 2
        && let (Some(&first), Some(&last)) = (clean.first(), clean.last())
        && (first[0] - last[0]).hypot(first[1] - last[1]) < 1e-5
    {
        clean.pop();
    }
    *pts = clean;
}

pub fn signed_area(pts: &[P2]) -> f64 {
    let n = pts.len();
    let mut a = 0.0;
    for i in 0..n {
        let j = (i + 1) % n;
        a += pts[i][0] * pts[j][1] - pts[j][0] * pts[i][1];
    }
    a * 0.5
}

fn point_in_poly(p: P2, poly: &[P2]) -> bool {
    let mut inside = false;
    let n = poly.len();
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = (poly[i][0], poly[i][1]);
        let (xj, yj) = (poly[j][0], poly[j][1]);
        let intersect = ((yi > p[1]) != (yj > p[1]))
            && (p[0] < (xj - xi) * (p[1] - yi) / (yj - yi + 1e-30) + xi);
        if intersect {
            inside = !inside;
        }
        j = i;
    }
    inside
}

pub fn nest_loops(mut loops: Vec<Vec<P2>>) -> Vec<PolyGroup> {
    // Sort largest absolute area first so parents precede children
    loops.sort_by(|a, b| {
        signed_area(b)
            .abs()
            .partial_cmp(&signed_area(a).abs())
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let n = loops.len();
    let mut parent: Vec<Option<usize>> = vec![None; n];
    let mut depth: Vec<usize> = vec![0; n];

    for i in 0..n {
        let sample = loops[i][0];
        let mut p_idx = None;
        let mut d = 0;
        for j in (0..i).rev() {
            if point_in_poly(sample, &loops[j]) {
                p_idx = Some(j);
                d = depth[j] + 1;
                break;
            }
        }
        parent[i] = p_idx;
        depth[i] = d;
    }

    let mut groups: Vec<(usize, PolyGroup)> = Vec::new();
    for i in 0..n {
        if depth[i].is_multiple_of(2) {
            let mut outer = loops[i].clone();
            if signed_area(&outer) < 0.0 {
                outer.reverse();
            }
            groups.push((
                i,
                PolyGroup {
                    outer,
                    holes: Vec::new(),
                },
            ));
        }
    }

    for i in 0..n {
        if depth[i] % 2 == 1
            && let Some(p_idx) = parent[i]
            && let Some((_, grp)) = groups.iter_mut().find(|(idx, _)| *idx == p_idx)
        {
            let mut hole = loops[i].clone();
            if signed_area(&hole) > 0.0 {
                hole.reverse();
            }
            grp.holes.push(hole);
        }
    }

    groups.into_iter().map(|(_, g)| g).collect()
}
