fn main() {
    record_request(
        &db,
        &record(
            "attachments_add",
            json!({"title": "visible"}),
        ),
    )
}
