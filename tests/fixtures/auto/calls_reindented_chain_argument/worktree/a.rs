async fn run() {
    let outcome = restore_snapshot_offline(
            &source,
            &db_path,
            &dir.join("backups"),
            at(4),
            &crate::test_support::admin_grant(),
        )
        .await
        .unwrap();
    let tail = 2;
}
