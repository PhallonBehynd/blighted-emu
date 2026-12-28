// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: the behaviour data of creature slices.
//! Args: <content root> <slice path>...
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let data = nw_ai::data::AiData::load(&nw_content::layout::ContentLayout::new(
        &args[0], "25810808",
    ))?;
    for slice in &args[1..] {
        println!("== {slice}");
        let Some(arch) = data.archetype(slice) else {
            println!("none");
            continue;
        };
        println!(
            "vision {:?} combat {:?} grid {:?} navs {}",
            arch.ambient_vision,
            arch.combat_vision,
            arch.grid,
            arch.nav_configs.len()
        );
        for tree in &arch.trees {
            println!("tree {} {tree:?}", data.name(tree.path));
            if std::env::var("TREE").is_ok()
                && let Some(root) = tree.tree.and_then(|at| data.trees[at as usize].root)
            {
                show(&data, root, 0);
            }
        }
        for nav in &arch.nav_configs {
            println!("nav {} {nav:?}", data.name(nav.kind));
        }
        for (key, value) in &arch.config {
            println!("  {} = {value:?}", data.key_name(*key));
        }
    }
    Ok(())
}

/// Prints node `id` and its children, names and keys in words.
fn show(data: &nw_ai::data::AiData, id: u32, depth: usize) {
    let node = data.node(id);
    let text = format!("{node:?}");
    let mut out = String::new();
    let mut rest = text.as_str();
    while let Some(at) = rest.find("key: Some(") {
        let (head, tail) = rest.split_at(at + 10);
        let end = tail.find(')').unwrap_or(0);
        out.push_str(head);
        match tail[..end].parse::<u16>() {
            Ok(key) => out.push_str(data.key_name(key.into())),
            Err(_) => out.push_str(&tail[..end]),
        }
        rest = &tail[end..];
    }
    out.push_str(rest);
    println!(
        "{}{id} {:?} {out}",
        "  ".repeat(depth),
        data.name(node.name)
    );
    for child in kids(data, node) {
        show(data, child, depth + 1);
    }
}
/// The children of a composite, or the one child of a decorator or sub-tree.
fn kids(data: &nw_ai::data::AiData, node: &nw_ai::node::Node) -> Vec<u32> {
    if let Some(run) = node.kind.children() {
        let first = run.first as usize;
        return data.child_ids[first..first + run.count as usize].to_vec();
    }
    let text = format!("{:?}", node.kind);
    ["child: Some(", "root: Some("]
        .iter()
        .find_map(|key| {
            let tail = &text[text.find(key)? + key.len()..];
            tail[..tail.find(')')?].parse().ok()
        })
        .into_iter()
        .collect()
}
