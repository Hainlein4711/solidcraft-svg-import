use std::f64::consts::{PI, TAU};

pub type P2 = [f64; 2];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mat2(pub [f64; 6]); // [a, b, c, d, e, f]: x' = a*x + c*y + e, y' = b*x + d*y + f

impl Mat2 {
    pub const IDENTITY: Self = Self([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    pub fn mul(&self, rhs: &Self) -> Self {
        let [a1, b1, c1, d1, e1, f1] = self.0;
        let [a2, b2, c2, d2, e2, f2] = rhs.0;
        Self([
            a1 * a2 + c1 * b2,
            b1 * a2 + d1 * b2,
            a1 * c2 + c1 * d2,
            b1 * c2 + d1 * d2,
            a1 * e2 + c1 * f2 + e1,
            b1 * e2 + d1 * f2 + f1,
        ])
    }

    pub fn apply(&self, p: P2) -> P2 {
        let [a, b, c, d, e, f] = self.0;
        [a * p[0] + c * p[1] + e, b * p[0] + d * p[1] + f]
    }
}

pub fn parse_transform(s: &str) -> Mat2 {
    let mut m = Mat2::IDENTITY;
    let mut rest = s.trim();
    while !rest.is_empty() {
        let Some(open) = rest.find('(') else { break };
        let Some(close) = rest[open..].find(')') else { break };
        let fn_name = rest[..open].trim().to_ascii_lowercase();
        let args_str = &rest[open + 1..open + close];
        let args = parse_numbers(args_str);
        let step = match fn_name.as_str() {
            "translate" => {
                let tx = args.first().copied().unwrap_or(0.0);
                let ty = args.get(1).copied().unwrap_or(0.0);
                Mat2([1.0, 0.0, 0.0, 1.0, tx, ty])
            }
            "scale" => {
                let sx = args.first().copied().unwrap_or(1.0);
                let sy = args.get(1).copied().unwrap_or(sx);
                Mat2([sx, 0.0, 0.0, sy, 0.0, 0.0])
            }
            "rotate" => {
                let deg = args.first().copied().unwrap_or(0.0);
                let (s, c) = deg.to_radians().sin_cos();
                let rot = Mat2([c, s, -s, c, 0.0, 0.0]);
                if args.len() >= 3 {
                    let (cx, cy) = (args[1], args[2]);
                    Mat2([1.0, 0.0, 0.0, 1.0, cx, cy])
                        .mul(&rot)
                        .mul(&Mat2([1.0, 0.0, 0.0, 1.0, -cx, -cy]))
                } else {
                    rot
                }
            }
            "skewx" => {
                let t = args.first().copied().unwrap_or(0.0).to_radians().tan();
                Mat2([1.0, 0.0, t, 1.0, 0.0, 0.0])
            }
            "skewy" => {
                let t = args.first().copied().unwrap_or(0.0).to_radians().tan();
                Mat2([1.0, t, 0.0, 1.0, 0.0, 0.0])
            }
            "matrix" if args.len() >= 6 => {
                Mat2([args[0], args[1], args[2], args[3], args[4], args[5]])
            }
            _ => Mat2::IDENTITY,
        };
        m = m.mul(&step);
        rest = rest[open + close + 1..].trim_start_matches(|ch: char| ch.is_whitespace() || ch == ',');
    }
    m
}

pub fn parse_numbers(s: &str) -> Vec<f64> {
    let mut out = Vec::new();
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b',') {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let start = i;
        if bytes[i] == b'+' || bytes[i] == b'-' {
            i += 1;
        }
        let mut seen_dot = false;
        while i < bytes.len() {
            if bytes[i].is_ascii_digit() {
                i += 1;
            } else if bytes[i] == b'.' && !seen_dot {
                seen_dot = true;
                i += 1;
            } else if (bytes[i] == b'e' || bytes[i] == b'E') && i > start {
                i += 1;
                if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
                    i += 1;
                }
            } else {
                break;
            }
        }
        if i > start
            && let Ok(v) = s[start..i].parse::<f64>()
            && v.is_finite()
        {
            out.push(v);
        } else if i == start {
            i += 1;
        }
    }
    out
}

#[derive(Debug, Clone)]
pub struct Loop {
    pub points: Vec<P2>,
    #[allow(dead_code)]
    pub closed: bool,
}

pub fn parse_path_d(d: &str, curve_segments: usize) -> Vec<Loop> {
    let mut loops = Vec::new();
    let mut cur_pts: Vec<P2> = Vec::new();
    let mut cur = [0.0, 0.0];
    let mut sub_start = [0.0, 0.0];
    let mut last_ctrl: Option<P2> = None;
    let mut last_cmd = ' ';

    let bytes = d.as_bytes();
    let mut i = 0;

    let read_num = |idx: &mut usize| -> Option<f64> {
        while *idx < bytes.len() && (bytes[*idx].is_ascii_whitespace() || bytes[*idx] == b',') {
            *idx += 1;
        }
        if *idx >= bytes.len() || bytes[*idx].is_ascii_alphabetic() {
            return None;
        }
        let start = *idx;
        if bytes[*idx] == b'+' || bytes[*idx] == b'-' {
            *idx += 1;
        }
        let mut seen_dot = false;
        while *idx < bytes.len() {
            if bytes[*idx].is_ascii_digit() {
                *idx += 1;
            } else if bytes[*idx] == b'.' && !seen_dot {
                seen_dot = true;
                *idx += 1;
            } else if (bytes[*idx] == b'e' || bytes[*idx] == b'E') && *idx > start {
                *idx += 1;
                if *idx < bytes.len() && (bytes[*idx] == b'+' || bytes[*idx] == b'-') {
                    *idx += 1;
                }
            } else {
                break;
            }
        }
        if *idx > start {
            d[start..*idx].parse::<f64>().ok().filter(|v| v.is_finite())
        } else {
            None
        }
    };

    let read_flag = |idx: &mut usize| -> Option<bool> {
        while *idx < bytes.len() && (bytes[*idx].is_ascii_whitespace() || bytes[*idx] == b',') {
            *idx += 1;
        }
        match bytes.get(*idx).copied() {
            Some(b'0') => {
                *idx += 1;
                Some(false)
            }
            Some(b'1') => {
                *idx += 1;
                Some(true)
            }
            _ => None,
        }
    };

    let mut cmd = ' ';
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b',') {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        if bytes[i].is_ascii_alphabetic() {
            cmd = bytes[i] as char;
            i += 1;
            if cmd == 'Z' || cmd == 'z' {
                if !cur_pts.is_empty() {
                    loops.push(Loop {
                        points: std::mem::take(&mut cur_pts),
                        closed: true,
                    });
                }
                cur = sub_start;
                last_ctrl = None;
                last_cmd = cmd;
                continue;
            }
        } else if cmd == 'M' {
            cmd = 'L';
        } else if cmd == 'm' {
            cmd = 'l';
        } else if cmd == ' ' {
            break;
        }

        let rel = cmd.is_ascii_lowercase();
        let pt = |x: f64, y: f64, cur: P2| -> P2 {
            if rel { [cur[0] + x, cur[1] + y] } else { [x, y] }
        };

        match cmd.to_ascii_uppercase() {
            'M' => {
                let (Some(x), Some(y)) = (read_num(&mut i), read_num(&mut i)) else { break };
                if !cur_pts.is_empty() {
                    loops.push(Loop {
                        points: std::mem::take(&mut cur_pts),
                        closed: false,
                    });
                }
                cur = pt(x, y, cur);
                sub_start = cur;
                cur_pts.push(cur);
                last_ctrl = None;
                cmd = if rel { 'l' } else { 'L' };
            }
            'L' => {
                let (Some(x), Some(y)) = (read_num(&mut i), read_num(&mut i)) else { break };
                cur = pt(x, y, cur);
                cur_pts.push(cur);
                last_ctrl = None;
            }
            'H' => {
                let Some(x) = read_num(&mut i) else { break };
                cur = [if rel { cur[0] + x } else { x }, cur[1]];
                cur_pts.push(cur);
                last_ctrl = None;
            }
            'V' => {
                let Some(y) = read_num(&mut i) else { break };
                cur = [cur[0], if rel { cur[1] + y } else { y }];
                cur_pts.push(cur);
                last_ctrl = None;
            }
            'C' => {
                let (Some(x1), Some(y1), Some(x2), Some(y2), Some(x), Some(y)) = (
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                ) else {
                    break;
                };
                let c1 = pt(x1, y1, cur);
                let c2 = pt(x2, y2, cur);
                let end = pt(x, y, cur);
                sample_cubic(cur, c1, c2, end, curve_segments, &mut cur_pts);
                last_ctrl = Some(c2);
                cur = end;
            }
            'S' => {
                let (Some(x2), Some(y2), Some(x), Some(y)) = (
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                ) else {
                    break;
                };
                let c1 = match (last_cmd.to_ascii_uppercase(), last_ctrl) {
                    ('C' | 'S', Some(lc)) => [2.0 * cur[0] - lc[0], 2.0 * cur[1] - lc[1]],
                    _ => cur,
                };
                let c2 = pt(x2, y2, cur);
                let end = pt(x, y, cur);
                sample_cubic(cur, c1, c2, end, curve_segments, &mut cur_pts);
                last_ctrl = Some(c2);
                cur = end;
            }
            'Q' => {
                let (Some(x1), Some(y1), Some(x), Some(y)) = (
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                ) else {
                    break;
                };
                let c1 = pt(x1, y1, cur);
                let end = pt(x, y, cur);
                sample_quad(cur, c1, end, curve_segments, &mut cur_pts);
                last_ctrl = Some(c1);
                cur = end;
            }
            'T' => {
                let (Some(x), Some(y)) = (read_num(&mut i), read_num(&mut i)) else { break };
                let c1 = match (last_cmd.to_ascii_uppercase(), last_ctrl) {
                    ('Q' | 'T', Some(lc)) => [2.0 * cur[0] - lc[0], 2.0 * cur[1] - lc[1]],
                    _ => cur,
                };
                let end = pt(x, y, cur);
                sample_quad(cur, c1, end, curve_segments, &mut cur_pts);
                last_ctrl = Some(c1);
                cur = end;
            }
            'A' => {
                let (Some(rx), Some(ry), Some(rot), Some(large), Some(sweep), Some(x), Some(y)) = (
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                    read_flag(&mut i),
                    read_flag(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                ) else {
                    break;
                };
                let end = pt(x, y, cur);
                sample_arc(cur, rx, ry, rot, large, sweep, end, curve_segments, &mut cur_pts);
                last_ctrl = None;
                cur = end;
            }
            _ => break,
        }
        last_cmd = cmd;
    }
    if !cur_pts.is_empty() {
        loops.push(Loop {
            points: cur_pts,
            closed: false,
        });
    }
    loops
}

fn sample_cubic(p0: P2, p1: P2, p2: P2, p3: P2, segs: usize, out: &mut Vec<P2>) {
    let n = segs.max(2);
    for s in 1..=n {
        let t = s as f64 / n as f64;
        let u = 1.0 - t;
        let x = u * u * u * p0[0] + 3.0 * u * u * t * p1[0] + 3.0 * u * t * t * p2[0] + t * t * t * p3[0];
        let y = u * u * u * p0[1] + 3.0 * u * u * t * p1[1] + 3.0 * u * t * t * p2[1] + t * t * t * p3[1];
        out.push([x, y]);
    }
}

fn sample_quad(p0: P2, p1: P2, p2: P2, segs: usize, out: &mut Vec<P2>) {
    let n = segs.max(2);
    for s in 1..=n {
        let t = s as f64 / n as f64;
        let u = 1.0 - t;
        let x = u * u * p0[0] + 2.0 * u * t * p1[0] + t * t * p2[0];
        let y = u * u * p0[1] + 2.0 * u * t * p1[1] + t * t * p2[1];
        out.push([x, y]);
    }
}

#[allow(clippy::too_many_arguments)]
fn sample_arc(
    p0: P2,
    rx_in: f64,
    ry_in: f64,
    x_rot_deg: f64,
    large_arc: bool,
    sweep: bool,
    p1: P2,
    segs: usize,
    out: &mut Vec<P2>,
) {
    if (p0[0] - p1[0]).hypot(p0[1] - p1[1]) < 1e-9 {
        return;
    }
    let mut rx = rx_in.abs();
    let mut ry = ry_in.abs();
    if rx < 1e-9 || ry < 1e-9 {
        out.push(p1);
        return;
    }
    let phi = x_rot_deg.to_radians();
    let (sin_p, cos_p) = phi.sin_cos();
    let dx = (p0[0] - p1[0]) * 0.5;
    let dy = (p0[1] - p1[1]) * 0.5;
    let x1p = cos_p * dx + sin_p * dy;
    let y1p = -sin_p * dx + cos_p * dy;

    let lam = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
    if lam > 1.0 {
        let s = lam.sqrt();
        rx *= s;
        ry *= s;
    }

    let rx2 = rx * rx;
    let ry2 = ry * ry;
    let x1p2 = x1p * x1p;
    let y1p2 = y1p * y1p;
    let denom = rx2 * y1p2 + ry2 * x1p2;
    let num = (rx2 * ry2 - denom).max(0.0);
    let fac = if denom > 1e-12 { (num / denom).sqrt() } else { 0.0 };
    let sign = if large_arc == sweep { -1.0 } else { 1.0 };
    let cxp = sign * fac * (rx * y1p / ry);
    let cyp = sign * fac * (-ry * x1p / rx);

    let cx = cos_p * cxp - sin_p * cyp + (p0[0] + p1[0]) * 0.5;
    let cy = sin_p * cxp + cos_p * cyp + (p0[1] + p1[1]) * 0.5;

    let vec_ang = |ux: f64, uy: f64, vx: f64, vy: f64| -> f64 {
        let dot = ux * vx + uy * vy;
        let det = ux * vy - uy * vx;
        det.atan2(dot)
    };
    let theta1 = vec_ang(1.0, 0.0, (x1p - cxp) / rx, (y1p - cyp) / ry);
    let mut dtheta = vec_ang(
        (x1p - cxp) / rx,
        (y1p - cyp) / ry,
        (-x1p - cxp) / rx,
        (-y1p - cyp) / ry,
    );
    if !sweep && dtheta > 0.0 {
        dtheta -= TAU;
    } else if sweep && dtheta < 0.0 {
        dtheta += TAU;
    }

    let n = ((dtheta.abs() / (PI * 0.5)) * (segs as f64 / 2.0)).ceil().max(2.0) as usize;
    for s in 1..=n {
        let t = theta1 + dtheta * (s as f64 / n as f64);
        let (st, ct) = t.sin_cos();
        let x = cos_p * (rx * ct) - sin_p * (ry * st) + cx;
        let y = sin_p * (rx * ct) + cos_p * (ry * st) + cy;
        out.push([x, y]);
    }
}
