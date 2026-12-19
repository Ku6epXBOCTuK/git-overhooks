fn run() -> u32 {
    let point = Point { old_name };
    sql!(SELECT old_name);
    point.x
}
