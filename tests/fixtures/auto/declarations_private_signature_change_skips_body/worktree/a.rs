async fn first() {
    let tail = 2;
}

async fn second(
    mut sql: impl Sql,
    caller: &crate::Caller,
) -> Result<()> {
    let mut conn = sql.conn().await?;
    let Some(project) = resolve().await else {
        return Err(Error::NotFound);
    };
    let tail = 1;
    Ok(())
}
