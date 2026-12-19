async fn delete_attachment(
    mut sql: impl Sql,
    caller: &crate::Caller,
    id: &AttachmentId,
) -> Result<Attachment> {
    let mut conn = sql.conn().await?;
    let row = row_by_id(&mut *conn, id).await?;
    Ok(row)
}
