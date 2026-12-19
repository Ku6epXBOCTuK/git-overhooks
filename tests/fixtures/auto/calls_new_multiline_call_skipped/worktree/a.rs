fn run() {
    restore_snapshot_offline(
        &source,
        &db_path,
        at(4),
    );
    let tail = 1;
}
