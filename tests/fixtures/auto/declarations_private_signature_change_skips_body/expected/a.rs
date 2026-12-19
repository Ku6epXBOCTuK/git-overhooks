async fn first() {
    let tail = 1;
}

async fn second(
    mut sql: impl Sql,
    caller: &crate::Caller,
) -> Result<()> {
    let mut conn = sql.conn().await?;
    let tail = 1;
    Ok(())
}
