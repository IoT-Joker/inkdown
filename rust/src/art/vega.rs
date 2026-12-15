//! Offline Vega-Lite subset. All data and styles come from the local spec.
use super::xml;
use serde_json::Value;
use std::fmt::Write;

const UNSUPPORTED: &str = "仅支持内嵌数据的柱形、折线、面积和散点图";
const COLORS: [&str; 10] = [
    "#5281d6", "#349b91", "#e29d4c", "#906fd8", "#d85c79", "#69a94b", "#448bb4", "#bc8152",
    "#c36dba", "#7a899d",
];

fn scalar(v: &Value) -> Result<String, String> {
    match v {
        Value::Number(n) => Ok(n.to_string()),
        Value::String(s) => Ok(s.clone()),
        Value::Bool(b) => Ok(b.to_string()),
        _ => Err("分类字段缺失或类型无效".into()),
    }
}
fn number(v: &Value) -> Result<f64, String> {
    v.as_f64()
        .filter(|n| n.is_finite() && n.abs() < 1e12)
        .ok_or_else(|| "坐标应为有效数值".into())
}
fn name(v: &Value) -> Option<&str> {
    v.as_str().or_else(|| v["text"].as_str())
}
fn title(c: &Value, field: &str) -> String {
    if c.get("axis").is_some_and(Value::is_null) {
        return String::new();
    }
    xml(c["axis"]
        .get("title")
        .or_else(|| c.get("title"))
        .map_or(field, |v| name(v).unwrap_or("")))
}
fn label(n: f64) -> String {
    if n == 0. {
        return "0".into();
    }
    if n.abs() >= 1e6 || n.abs() < 1e-3 {
        return format!("{n:.2e}");
    }
    format!("{n:.5}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_owned()
}
fn color(v: &Value) -> Option<&str> {
    let s = v.as_str()?;
    if let Some(hex) = s.strip_prefix('#') {
        return (matches!(hex.len(), 3 | 6) && hex.bytes().all(|b| b.is_ascii_hexdigit()))
            .then_some(s);
    }
    (!s.is_empty() && s.len() <= 24 && s.bytes().all(|b| b.is_ascii_alphabetic())).then_some(s)
}
fn index(values: &mut Vec<String>, key: String) -> usize {
    if let Some(i) = values.iter().position(|v| v == &key) {
        i
    } else {
        values.push(key);
        values.len() - 1
    }
}

struct Datum {
    x: f64,
    y: f64,
    series: usize,
    count: usize,
}

fn domain(values: impl Iterator<Item = f64>, zero: bool) -> (f64, f64) {
    let mut lo = if zero { 0. } else { f64::INFINITY };
    let mut hi = if zero { 0. } else { f64::NEG_INFINITY };
    for v in values {
        lo = lo.min(v);
        hi = hi.max(v);
    }
    if lo == hi {
        let pad = (lo.abs() * 0.05).max(1.);
        return if zero {
            (0., pad)
        } else {
            (lo - pad, hi + pad)
        };
    }
    (lo, hi)
}

pub(super) fn svg(s: &str, dark: bool) -> Result<String, String> {
    let spec: Value =
        serde_json::from_str(s.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
    let enc = &spec["encoding"];
    let (xc, yc, cc) = (&enc["x"], &enc["y"], &enc["color"]);
    let data = spec["data"]["values"].as_array().ok_or(UNSUPPORTED)?;
    let mark = &spec["mark"];
    let kind = mark
        .as_str()
        .or_else(|| mark["type"].as_str())
        .ok_or(UNSUPPORTED)?;
    if data.is_empty()
        || data.len() > 512
        || spec.get("transform").is_some()
        || spec["data"].get("url").is_some()
        || !matches!(
            kind,
            "bar" | "line" | "area" | "circle" | "point" | "square"
        )
        || [xc, yc, cc]
            .iter()
            .any(|c| c.get("bin").is_some() || c.get("timeUnit").is_some())
        || xc.get("aggregate").is_some()
        || cc.get("aggregate").is_some()
    {
        return Err(UNSUPPORTED.into());
    }
    let agg = match yc.get("aggregate") {
        None => "",
        Some(v) => v.as_str().ok_or(UNSUPPORTED)?,
    };
    if !matches!(
        agg,
        "" | "sum" | "mean" | "average" | "min" | "max" | "count"
    ) {
        return Err("不支持此聚合方式".into());
    }
    let x = xc["field"].as_str().ok_or(UNSUPPORTED)?;
    let y = if agg == "count" {
        "count"
    } else {
        yc["field"].as_str().ok_or(UNSUPPORTED)?
    };
    let field = cc["field"].as_str();
    let quantitative = xc["type"] == "quantitative";
    let mut categories = Vec::new();
    let mut series = Vec::new();
    let mut rows: Vec<Datum> = Vec::new();
    for d in data {
        let cat = index(&mut categories, scalar(&d[x])?);
        let xv = if quantitative {
            number(&d[x])?
        } else {
            cat as f64
        };
        let value = if agg == "count" { 1. } else { number(&d[y])? };
        let group = if let Some(f) = field {
            index(&mut series, scalar(&d[f])?)
        } else {
            0
        };
        if !agg.is_empty()
            && let Some(row) = rows.iter_mut().find(|r| r.x == xv && r.series == group)
        {
            row.y = match agg {
                "min" => row.y.min(value),
                "max" => row.y.max(value),
                _ => row.y + value,
            };
            row.count += 1;
        } else {
            rows.push(Datum {
                x: xv,
                y: value,
                series: group,
                count: 1,
            });
        }
    }
    if matches!(agg, "mean" | "average") {
        for row in &mut rows {
            row.y /= row.count as f64;
        }
    }
    let w = spec["width"].as_f64().unwrap_or(420.).clamp(180., 1100.);
    let h = spec["height"].as_f64().unwrap_or(240.).clamp(110., 650.);
    let (ink, line) = if dark {
        ("#e3e6ef", "#545b73")
    } else {
        ("#3e4558", "#d9dfec")
    };
    let head = name(&spec["title"]).unwrap_or("");
    let top = if head.is_empty() { 32. } else { 58. };
    let legend =
        field.is_some() && field != Some(x) && !cc.get("legend").is_some_and(Value::is_null);
    let right = if legend { 158. } else { 44. };
    let mut out = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{}" height="{}"><g transform="translate(78 {top})" font-family="Microsoft YaHei" font-size="12" fill="{ink}">"#,
        w + 78. + right,
        (h + top + 58.).max(if legend {
            top + series.len().min(20) as f64 * 19. + 45.
        } else {
            0.
        })
    );
    if !head.is_empty() {
        write!(out,r#"<text x="{}" y="-32" text-anchor="middle" font-weight="bold" font-size="16">{}</text>"#,w/2.,xml(head)).unwrap();
    }
    let reverse = xc["sort"] == "descending";
    let (xmin, xmax) = domain(rows.iter().map(|r| r.x), xc["scale"]["zero"] == true);
    let (ymin, ymax) = domain(
        rows.iter().map(|r| r.y),
        matches!(kind, "bar" | "area") || yc["scale"]["zero"] != false,
    );
    let py = |v: f64| h * (ymax - v) / (ymax - ymin);
    let zero = py(0.).clamp(0., h);
    let stride = w / categories.len() as f64;
    let margin = if kind == "bar" { stride * 0.5 } else { 0. };
    let px = |v: f64| {
        let p = if quantitative {
            margin + (w - 2. * margin) * (v - xmin) / (xmax - xmin)
        } else {
            (v + 0.5) * stride
        };
        if reverse { w - p } else { p }
    };
    if !yc.get("axis").is_some_and(Value::is_null) {
        write!(out, r#"<text y="-12">{}</text>"#, title(yc, y)).unwrap();
        for i in 0..=4 {
            let pos = h * i as f64 / 4.;
            let value = ymax - (ymax - ymin) * i as f64 / 4.;
            write!(out,r#"<path d="M0 {pos}H{w}" stroke="{line}"/><text text-anchor="end" x="-8" y="{}">{}</text>"#,pos+4.,label(value)).unwrap();
        }
    }
    if !xc.get("axis").is_some_and(Value::is_null) {
        write!(
            out,
            r#"<text x="{}" y="{}" text-anchor="middle">{}</text>"#,
            w / 2.,
            h + 43.,
            title(xc, x)
        )
        .unwrap();
        let mut tick = |p: f64, text: &str| {
            write!(
                out,
                r#"<text x="{p}" y="{}" text-anchor="middle">{}</text>"#,
                h + 19.,
                xml(text)
            )
            .unwrap();
        };
        if quantitative {
            let n = if w < 300. { 2 } else { 4 };
            for i in 0..=n {
                let v = xmin + (xmax - xmin) * i as f64 / n as f64;
                tick(px(v), &label(v));
            }
        } else {
            let chars = categories
                .iter()
                .map(|s| s.chars().count())
                .max()
                .unwrap_or(0)
                .min(12);
            let step = (((chars * 12 + 9) as f64 / stride).ceil() as usize).max(1);
            for (i, s) in categories.iter().enumerate().step_by(step) {
                tick(px(i as f64), &s.chars().take(12).collect::<String>());
            }
        }
    }
    if ymin < 0. && ymax > 0. {
        write!(
            out,
            r#"<path d="M0 {zero}H{w}" stroke="{ink}" stroke-opacity=".6"/>"#
        )
        .unwrap();
    }
    let palette = |g: usize| {
        if field.is_some() {
            color(&cc["scale"]["range"][g]).unwrap_or(COLORS[g % COLORS.len()])
        } else {
            color(&cc["value"])
                .or_else(|| color(&mark["color"]))
                .or_else(|| color(&mark["fill"]))
                .unwrap_or(COLORS[0])
        }
    };
    if legend {
        for (i, s) in series.iter().take(20).enumerate() {
            let y = i * 19;
            write!(out,r#"<g transform="translate({} {y})"><circle r="4" fill="{}"/><text x="10" y="4">{}</text></g>"#,w+24.,palette(i),xml(&s.chars().take(10).collect::<String>())).unwrap();
        }
    }
    let mut band = stride;
    if quantitative && kind == "bar" {
        rows.sort_by(|a, b| a.x.total_cmp(&b.x));
        for pair in rows.windows(2) {
            let dx = (px(pair[1].x) - px(pair[0].x)).abs();
            if dx > 0. {
                band = band.min(dx);
            }
        }
    }
    let groups = series.len().max(1);
    let opacity = mark["opacity"].as_f64().unwrap_or(1.).clamp(0., 1.);
    write!(out, r#"<g opacity="{opacity}">"#).unwrap();
    for g in 0..groups {
        let col = palette(g);
        let mut group: Vec<_> = rows.iter().filter(|r| r.series == g).collect();
        group.sort_by(|a, b| a.x.total_cmp(&b.x));
        if matches!(kind, "line" | "area") && group.len() > 1 {
            let mut points = String::new();
            for r in &group {
                write!(points, "{},{} ", px(r.x), py(r.y)).unwrap();
            }
            if kind == "area" {
                write!(
                    out,
                    r#"<polygon points="{},{} {points}{},{}" fill="{col}" fill-opacity=".35"/>"#,
                    px(group[0].x),
                    zero,
                    px(group[group.len() - 1].x),
                    zero
                )
                .unwrap();
            }
            write!(
                out,
                r#"<polyline points="{points}" stroke="{col}" stroke-width="2.2" fill="none"/>"#
            )
            .unwrap();
            if kind == "area" || mark["point"] == false {
                continue;
            }
        }
        for r in group {
            let (a, b) = (px(r.x), py(r.y));
            match kind {
                "bar" => {
                    let width = band * 0.76;
                    let same = |other: &&Datum| other.x == r.x;
                    let slots = rows.iter().filter(same).count();
                    let slot = rows
                        .iter()
                        .take_while(|other| !std::ptr::eq(*other, r))
                        .filter(same)
                        .count();
                    let step = width / slots as f64;
                    write!(
                        out,
                        r#"<rect x="{}" y="{}" width="{}" height="{}" fill="{col}"/>"#,
                        a - width / 2. + slot as f64 * step,
                        b.min(zero),
                        step * 0.96,
                        (zero - b).abs()
                    )
                    .unwrap();
                }
                "square" => write!(
                    out,
                    r#"<rect x="{}" y="{}" width="7" height="7" fill="{col}"/>"#,
                    a - 3.5,
                    b - 3.5
                )
                .unwrap(),
                _ => write!(out, r#"<circle cx="{a}" cy="{b}" r="3.5" fill="{col}"/>"#).unwrap(),
            }
        }
    }
    out.push_str("</g></g></svg>");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quantitative_lines_are_sorted_and_separate() {
        let doc=svg(r#"{"width":400,"height":200,"title":"A & B","data":{"values":[{"x":10,"y":5,"c":"X"},{"x":0,"y":0,"c":"X"},{"x":2,"y":10,"c":"X"},{"x":1,"y":5,"c":"Y"},{"x":2,"y":5,"c":"Y"}]},"mark":{"type":"line"},"encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y"},"color":{"field":"c"}}}"#,true).unwrap();
        assert!(doc.contains("A &amp; B") && doc.contains("0,200 80,0 400,100"));
        assert_eq!(doc.matches("<polyline").count(), 2);
        super::super::raster(&doc).unwrap();
    }
    #[test]
    fn aggregate_and_reject_remote() {
        let doc=svg(r#"{"data":{"values":[{"a":"甲","n":2},{"a":"甲","n":4},{"a":"乙","n":-3}]},"mark":"bar","encoding":{"x":{"field":"a"},"y":{"field":"n","aggregate":"mean","title":"平均"}}}"#,false).unwrap();
        assert_eq!(doc.matches("<rect ").count(), 2);
        assert_eq!(doc.matches(r#"height="120""#).count(), 2);
        assert!(doc.contains("平均"));
        assert!(svg(r#"{"mark":"bar","data":{"url":"https://invalid"}}"#, false).is_err());
    }
}
