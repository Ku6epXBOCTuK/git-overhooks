async fn delete_attachment(mut sql: impl Sql, id: &AttachmentId) -> Result<Attachment> {
    let mut conn = sql.conn().await?;
    let row = row_by_id(&mut *conn, id).await?;
    Ok(row)
}
