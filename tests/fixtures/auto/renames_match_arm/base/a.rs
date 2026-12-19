fn choose(group: &Group, old: &str, new: &str) -> Decision {
    match group.rules {
        LineRules::Rust | LineRules::Script | LineRules::Markup => {
            decide_heuristics(group, old, new)
        }
    }
}
