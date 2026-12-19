fn run() {
    restore_snapshot_offline(
        &source,
        &db_path,
        at(4),
        &crate::test_support::admin_grant(),
    );
}
