struct Entity {
    old_field: u32,
}

fn old_function(old_param: Entity) -> u32 {
    let old_local = old_param.old_field;
    old_local + 1
}
