use anyhow::{Context, Result};
use serde_json::{Value, json};
use uiautomation::UIAutomation;
use uiautomation::controls::ControlType;

pub fn inspect_window(title_substr: &str, max_nodes: usize) -> Result<Value> {
    let auto = UIAutomation::new().context("failed to initialize UIAutomation")?;
    let root = auto.get_root_element().context("failed to get UIA root")?;
    let matcher = auto.create_matcher().from(root).depth(2).contains_name(title_substr);
    let win = matcher
        .find_first()
        .context("target window not found via UIAutomation")?;
    let walker = auto
        .get_control_view_walker()
        .context("failed to get control view walker")?;

    let mut nodes = Vec::new();
    let mut stack = vec![win.clone()];
    while let Some(el) = stack.pop() {
        if nodes.len() >= max_nodes {
            break;
        }
        let name = el.get_name().unwrap_or_default();
        let ctrl = el
            .get_control_type()
            .unwrap_or(ControlType::Custom);
        let enabled = el.is_enabled().unwrap_or(true);
        let rect = el.get_bounding_rectangle().ok().map(|r| {
            json!([r.get_left(), r.get_top(), r.get_width(), r.get_height()])
        });
        nodes.push(json!({
            "type": format!("{ctrl:?}"),
            "name": name,
            "enabled": enabled,
            "rect": rect
        }));
        if let Ok(mut child) = walker.get_first_child(&el) {
            let mut children = Vec::new();
            children.push(child.clone());
            while let Ok(next) = walker.get_next_sibling(&child) {
                children.push(next.clone());
                child = next;
                if children.len() > 200 {
                    break;
                }
            }
            for c in children.into_iter().rev() {
                stack.push(c);
            }
        }
    }

    Ok(json!({
        "window_name": win.get_name().unwrap_or_default(),
        "node_count": nodes.len(),
        "nodes": nodes
    }))
}
