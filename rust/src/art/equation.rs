//! Compatibility at the math boundary. Leave input used by the editor intact.
use latex_rust::{Color, Dim, MathFont, SvgOptions, latex_to_svg};
use regex::{Captures, Regex};
use std::fmt::Write;
use std::sync::LazyLock;

pub(super) fn svg(source: &str, inline: bool, dark: bool) -> Result<String, String> {
    if source.len() > 8192 || source.matches('{').count() > 384 {
        return Err("公式过于复杂".into());
    }
    let source = source.trim_start_matches('\u{feff}').trim();
    let font = MathFont::stix_two_math().map_err(|e| e.to_string())?;
    let options = SvgOptions {
        display: !inline,
        font_size_pt: Dim::from_i64(if inline { 12 } else { 15 }),
        color: if dark {
            Color::rgb(228, 232, 241)
        } else {
            Color::rgb(38, 47, 68)
        },
    };
    // Keep the native parser authoritative for commands, spacing and colours.
    let error = match latex_to_svg(source, &font, &options) {
        Ok(svg) => return Ok(svg),
        Err(e) => e.to_string(),
    };
    let normalized = normalize(source, inline);
    let (tex, labels) = reserve_labels(&normalized)?;
    if tex == source {
        return Err(error);
    }
    let rendered = latex_to_svg(&tex, &font, &options).map_err(|_| error)?;
    restore_labels(rendered, &labels, font.units_per_em())
}

fn normalize(source: &str, inline: bool) -> String {
    static COMMAND: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"\\\\|\\(?:text|mbox)\s*\{[^{}]*\}|\\(begin|end)\s*\{(align|equation|gather|multline)\*\}|\\[a-zA-Z]+|\\."
    ).unwrap()
    });
    let mut out = COMMAND
        .replace_all(source, |c: &Captures<'_>| {
            if let Some(env) = c.get(2) {
                let name = match env.as_str() {
                    "align" => "aligned",
                    "gather" => "gathered",
                    name => name,
                };
                return format!(r"\{}{{{name}}}", &c[1]);
            }
            match &c[0] {
                r"\bm" => r"\boldsymbol",
                r"\Bbb" => r"\mathbb",
                r"\R" | r"\RR" => r"\mathbb{R}",
                r"\N" | r"\NN" => r"\mathbb{N}",
                r"\Z" | r"\ZZ" => r"\mathbb{Z}",
                r"\Q" | r"\QQ" => r"\mathbb{Q}",
                r"\C" | r"\CC" => r"\mathbb{C}",
                r"\differentialD" => r"\mathrm{d}",
                r"\lt" => "<",
                r"\gt" => ">",
                r"\lvert" | r"\rvert" => r"\vert",
                r"\lVert" | r"\rVert" => r"\Vert",
                r"\le" => r"\leq",
                r"\ge" => r"\geq",
                r"\ne" => r"\neq",
                r"\cr" => r"\\",
                other => other,
            }
            .to_owned()
        })
        .into_owned();
    if !inline && !out.contains(r"\begin") && (out.contains(r"\\") || out.contains("&=")) {
        let env = if out.contains('&') {
            "aligned"
        } else {
            "gathered"
        };
        out = format!(r"\begin{{{env}}}{out}\end{{{env}}}");
    }
    out
}

// STIX has no Han outlines. Reserve one wide glyph per ideograph and let
// latex-rust position the group (also inside fractions, scripts and cases).
// Unique local colours locate the groups even if TeX reorders the boxes.
fn reserve_labels(source: &str) -> Result<(String, Vec<String>), String> {
    static TEXT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\\\\|\\(text|mbox|mathrm|textrm|textnormal)\s*\{([^{}\\$]*)\}").unwrap()
    });
    static CJK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"[\u{3000}-\u{30ff}\u{3400}-\u{9fff}\u{ac00}-\u{d7af}\u{ff01}-\u{ff60}]+")
            .unwrap()
    });
    let mut labels = Vec::new();
    let mut tex = String::new();
    let mut start = 0;
    for c in TEXT.captures_iter(source) {
        let Some(body) = c.get(2).map(|m| m.as_str()) else {
            continue;
        };
        if !CJK.is_match(body) {
            continue;
        }
        let m = c.get(0).unwrap();
        tex.push_str(&source[start..m.start()]);
        tex.push('{');
        let mut offset = 0;
        for run in CJK.find_iter(body) {
            if labels.len() >= 64 {
                return Err("公式中文片段过多".into());
            }
            if offset < run.start() {
                write!(tex, r"\text{{{}}}", &body[offset..run.start()]).unwrap();
            }
            let id = 0xa7f000 + labels.len();
            let wide = "W".repeat(run.as_str().chars().count());
            write!(
                tex,
                r"\textcolor[HTML]{{{id:06x}}}{{\text{{{wide}}}}}\vphantom{{g}}"
            )
            .unwrap();
            labels.push(run.as_str().to_owned());
            offset = run.end();
        }
        if offset < body.len() {
            write!(tex, r"\text{{{}}}", &body[offset..]).unwrap();
        }
        tex.push('}');
        start = m.end();
    }
    tex.push_str(&source[start..]);
    if tex.len() > 16384 {
        return Err("公式过于复杂".into());
    }
    Ok((tex, labels))
}

fn restore_labels(mut svg: String, labels: &[String], units: u16) -> Result<String, String> {
    // Only inspect SVG produced here by latex-rust 3.0.3. Fail closed on
    // unexpected group structure instead of displaying stand-in letters.
    let issue = "无法定位公式中文标注";
    let em = f64::from(units);
    for (i, label) in labels.iter().enumerate() {
        let id = 0xa7f000 + i;
        let tag = format!(r##"<g fill="#{id:06x}" stroke="#{id:06x}">"##);
        let begin = svg.find(&tag).ok_or(issue)?;
        let rest = &svg[begin + tag.len()..];
        if rest.contains(&tag) {
            return Err(issue.into());
        }
        let (group, _) = rest.split_once("</g>").ok_or(issue)?;
        if group.matches("<path ").count() != label.chars().count() || group.contains("<g ") {
            return Err(issue.into());
        }
        let transform = group
            .split_once("transform=\"")
            .and_then(|(_, s)| s.split_once('"'))
            .ok_or(issue)?
            .0;
        let text = format!(
            r#"<text transform="{transform} scale(1 -1)" y="{}" font-family="Microsoft YaHei" font-size="{}" stroke="none">{}</text>"#,
            em * 0.095,
            em * 0.88,
            super::xml(label)
        );
        let end = begin + tag.len() + group.len() + 4;
        svg.replace_range(begin..end, &text);
    }
    Ok(svg)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn aligned_and_inline() {
        for (src, inline) in [
            (r"\omega_m = \frac{2\pi n}{60}", true),
            (
                r"\begin{align*}u_d &= Ri_d \\ u_q &= Ri_q\end{align*}",
                false,
            ),
            (r"a &= b \\ c &= d", false),
            (r"\bm{x}\in\RR^2", true),
        ] {
            for dark in [false, true] {
                let doc = svg(src, inline, dark).unwrap();
                assert!(doc.contains("<path"));
                super::super::raster(&doc).unwrap();
            }
        }
        assert_eq!(
            normalize(r"\Rho+\text{a}+\RR", true),
            r"\Rho+\text{a}+\mathbb{R}"
        );
        assert!(svg(r"\frac{1}{", false, false).is_err());
    }

    #[test]
    fn chinese_labels_keep_math_layout() {
        for dark in [false, true] {
            let doc = svg(r"\text{转速}=\frac{n_{\text{电机}}}{i}", false, dark).unwrap();
            assert!(doc.contains("转速") && doc.contains("电机") && doc.contains("<path"));
            assert!(!doc.contains("#a7f000"));
            super::super::raster(&doc).unwrap();
        }
    }
}
