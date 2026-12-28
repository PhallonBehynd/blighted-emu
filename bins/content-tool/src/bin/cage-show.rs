// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: the tags, triggers and clip windows of attack scripts.
//! Args: <content root> <action name part>...
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let data = nw_ai::data::AiData::load(&nw_content::layout::ContentLayout::new(
        &args[0], "25810808",
    ))?;
    for cage in &data.cage_actions {
        // Tasks (not started by the engine) with a tag or trigger that waits for a marker.
        if cage.activation.is_some() {
            continue;
        }
        for tag in &cage.tags {
            if format!("{:?}", tag.condition).contains("Marker(") {
                println!(
                    "WAITS {} {} tag {} enter {:?} exit {:?}",
                    data.name(cage.list),
                    data.name(cage.action),
                    data.name(tag.tag),
                    tag.on_enter,
                    tag.on_exit
                );
            }
        }
        for trigger in &cage.triggers {
            if format!("{:?}", trigger.condition).contains("Marker(") {
                println!(
                    "TRIGGER {} {} {}",
                    data.name(cage.list),
                    data.name(cage.action),
                    data.name(trigger.trigger)
                );
            }
        }
    }
    for part in &args[1..] {
        for (index, cage) in data.cage_actions.iter().enumerate() {
            if !data.name(cage.action).contains(part.as_str()) {
                continue;
            }
            println!("== {index} {}", data.name(cage.action));
            for tag in &cage.tags {
                println!("  tag {} ({}) {tag:?}", data.name(tag.tag), tag.tag);
            }
            for trigger in &cage.triggers {
                println!("  trigger {trigger:?}");
            }
            for variant in &cage.variants {
                println!("  variant");
                for window in &variant.windows {
                    let params: Vec<_> = window
                        .params
                        .iter()
                        .map(|(k, v)| format!("{}={}", data.name(*k), data.name(*v)))
                        .collect();
                    println!(
                        "    {} {:.2}..{:?} {params:?}",
                        data.name(window.kind),
                        window.start_s,
                        window.end_s
                    );
                }
            }
        }
    }
    Ok(())
}
