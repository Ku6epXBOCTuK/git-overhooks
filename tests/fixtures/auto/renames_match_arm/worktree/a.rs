fn choose(group: &Group, old: &str, new: &str) -> Decision {
    match group.rules {
        SourceRules::Rust | SourceRules::Script | SourceRules::Markup => {
            decide_heuristics(group, old, new)
        }
    }
}
