async fn run() {
    let outcome = restore_snapshot_offline(&source, &db_path, &dir.join("backups"), at(4))
            .await
            .unwrap();
    let tail = 1;
}
