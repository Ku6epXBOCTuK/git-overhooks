fn main() {
    record_request(
        &db,
        &entry(
            "attachments_add",
            json!({"title": "visible"}),
        ),
        at(4, 1),
    )
}
