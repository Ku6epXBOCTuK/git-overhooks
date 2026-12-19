async fn run() {
    assert!(
        search_request_log(&db, &RequestLogFilter::default(), limit, offset)
            .await
            .is_err()
    );
    let tail = 1;
}
