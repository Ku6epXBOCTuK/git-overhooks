fn build() {
    let mut query = QueryBuilder::<Sqlite>::new(
        "SELECT created_at, source, client, op, entity FROM activity WHERE 1 = 1",
    );
}
