//! Parse common flowchart.js and js-sequence-diagrams fences into a temporary
//! Mermaid representation. The editor and saved document retain the old syntax.
use std::collections::HashMap;
use std::fmt::Write;

fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines().map(str::trim).filter(|l| {
        !l.is_empty() && !l.starts_with('#') && !l.starts_with("//") && !l.starts_with("%%")
    })
}

pub fn sequence(text: &str) -> Result<String, String> {
    if header(text, &["sequenceDiagram"]) {
        return Ok(text.to_owned());
    }
    let mut out = String::from("sequenceDiagram\n");
    let mut messages = 0;
    for line in lines(text) {
        if let Some((kind, rest)) = line.split_once(char::is_whitespace)
            && matches!(
                kind.to_ascii_lowercase().as_str(),
                "participant" | "actor" | "database" | "activate" | "deactivate"
            )
            && !rest.contains("->")
            && !rest.contains("<-")
        {
            writeln!(out, "{} {}", kind.to_ascii_lowercase(), rest.trim()).unwrap();
            continue;
        }
        let (left, content) = line.split_once([':', '：']).ok_or("时序图缺少冒号")?;
        let left = left.trim();
        let lower = left.to_ascii_lowercase();
        if lower == "title" {
            writeln!(out, "title {}", content.trim()).unwrap();
        } else if ["note over ", "note left of ", "note right of "]
            .iter()
            .any(|prefix| lower.starts_with(prefix))
        {
            writeln!(out, "Note {}: {}", &left[5..], content.trim()).unwrap();
        } else {
            let (from, arrow, to) = [
                "-->>", "->>", "-->", "->", "<<--", "<<-", "<--", "<-", "⇢", "→", "←",
            ]
            .into_iter()
            .find_map(|arrow| {
                left.split_once(arrow)
                    .map(|(a, b)| (a.trim(), arrow, b.trim()))
            })
            .ok_or("不支持的时序图箭头")?;
            let (from, arrow, to) = match arrow {
                "<<--" => (to, "-->>", from),
                "<<-" => (to, "->>", from),
                "<--" => (to, "-->", from),
                "<-" | "←" => (to, "->", from),
                "→" => (from, "->", to),
                "⇢" => (from, "-->", to),
                _ => (from, arrow, to),
            };
            if from.is_empty() || to.is_empty() {
                return Err("时序图缺少参与者".into());
            }
            writeln!(out, "{from}{arrow}{to}: {}", content.trim()).unwrap();
            messages += 1;
        }
    }
    if messages == 0 {
        return Err("时序图没有消息".into());
    }
    Ok(out)
}

fn header(text: &str, names: &[&str]) -> bool {
    lines(text)
        .next()
        .and_then(|s| s.split([' ', '\t', ';']).next())
        .is_some_and(|word| names.iter().any(|n| word.eq_ignore_ascii_case(n)))
}

// flowchart.js accepts e.g. cond(yes@通过,right), p(path1,bottom).
// Mermaid chooses the route, but the branch identity must survive conversion.
fn branch(args: &str) -> Result<String, String> {
    let (first, dir) = args
        .split_once(',')
        .map_or((args, None), |(a, b)| (a, Some(b.trim())));
    let direction = |s: &str| {
        matches!(
            s.to_ascii_lowercase().as_str(),
            "top" | "bottom" | "left" | "right"
        )
    };
    if dir.is_some_and(|d| !direction(d)) {
        return Err("流程图分支方向无效".into());
    }
    let (key, name) = first
        .split_once('@')
        .map_or((first, None), |(a, b)| (a, Some(b.trim())));
    let key = key.trim().to_ascii_lowercase();
    if direction(&key) && name.is_none() {
        return Ok(String::new());
    }
    if !matches!(key.as_str(), "yes" | "no" | "path1" | "path2" | "path3") {
        return Err("不支持的流程图分支".into());
    }
    let label = name.unwrap_or(&key);
    if label.is_empty() || label.contains(['|', ';', '<', '>', '"']) {
        return Err("无效的流程图分支标签".into());
    }
    Ok(format!("|{label}|"))
}

pub fn flowchart(text: &str) -> Result<String, String> {
    if header(text, &["flowchart", "graph"]) {
        return Ok(text.to_owned());
    }
    let mut out = String::from("flowchart TD\n");
    let mut nodes = HashMap::new();
    let mut edges = Vec::new();
    for line in lines(text) {
        let Some((id, definition)) = line.split_once("=>") else {
            edges.push(line);
            continue;
        };
        let id = id.trim();
        let (kind, label) = definition
            .split_once([':', '：'])
            .ok_or("流程图缺少节点标题")?;
        if id.is_empty() || nodes.contains_key(id) {
            return Err("流程图节点编号为空或重复".into());
        }
        let index = nodes.len();
        nodes.insert(id, index);
        let label = label
            .split('|')
            .next()
            .unwrap_or_default()
            .split(":>")
            .next()
            .unwrap_or_default()
            .trim()
            .replace('"', "#quot;");
        let (open, close) = match kind.trim().to_ascii_lowercase().as_str() {
            "start" | "end" => ("([", "])"),
            "operation" | "parallel" | "process" => ("[", "]"),
            "subroutine" => ("[[", "]]"),
            "inputoutput" | "input" | "output" => ("[/", "/]"),
            "condition" | "decision" => ("{", "}"),
            _ => return Err(format!("不支持的流程图节点类型 {kind}")),
        };
        writeln!(out, "N{index}{open}\"{label}\"{close}").unwrap();
    }
    if nodes.is_empty() || edges.is_empty() {
        return Err("流程图缺少节点或连线".into());
    }
    for line in edges {
        let mut previous = None;
        let mut count = 0;
        for item in line.split("->").map(str::trim) {
            let (name, branch) = match item.split_once('(') {
                Some((name, args)) => {
                    let args = args.strip_suffix(')').ok_or("流程图分支缺少右括号")?;
                    (name.trim(), branch(args)?)
                }
                None => (item, String::new()),
            };
            let target = nodes
                .get(name)
                .ok_or_else(|| format!("未定义的流程图节点 {name}"))?;
            if let Some((start, label)) = previous {
                writeln!(out, "N{start} -->{label} N{target}").unwrap();
            }
            previous = Some((target, branch));
            count += 1;
        }
        if count < 2 {
            return Err("流程图连线缺少终点".into());
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn aliases_and_reverse_messages() {
        let s = sequence("Participant A as 用户\nActor B as 编辑器\nA<<--B：完成: OK\nA→B: 保存")
            .unwrap();
        assert!(
            s.contains("participant A as 用户")
                && s.contains("B-->>A: 完成: OK")
                && s.contains("A->B: 保存")
        );
        let native = "sequenceDiagram\nA->>B: hi";
        assert_eq!(sequence(native).unwrap(), native);
    }
    #[test]
    fn named_paths() {
        let src = "a=>Parallel: 分发\nb=>condition: 到达？\nc=>end: 完成\na(path1,right)->b(yes@已到达)->c\na(path2)->c";
        let s = flowchart(src).unwrap();
        assert!(s.contains("N0 -->|path1| N1") && s.contains("N1 -->|已到达| N2"));
        assert!(branch("no@a|b").is_err());
        assert!(branch("yes,wrong").is_err());
        let native = "graph LR\nA --> B";
        assert_eq!(flowchart(native).unwrap(), native);
    }
    #[test]
    fn branches_and_missing_nodes() {
        let s = flowchart(
            "a=>condition: 通过？\nb=>end: 完成\nc=>operation: 改写\na(yes)->b\na(no,right)->c->a",
        )
        .unwrap();
        assert!(
            s.contains("N0 -->|yes| N1") && s.contains("N0 -->|no| N2") && s.contains("N2 --> N0")
        );
        assert!(flowchart("a=>start: 开始\na->b").is_err());
        assert!(
            sequence("A->B: 结果: 好\nB-->A: 收到")
                .unwrap()
                .contains("结果: 好")
        );
    }
}
