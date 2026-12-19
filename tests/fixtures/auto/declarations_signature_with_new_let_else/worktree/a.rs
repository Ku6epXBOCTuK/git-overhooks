async fn delete_attachment(
    mut sql: impl Sql,
    caller: &crate::Caller,
    id: &AttachmentId,
) -> Result<Attachment> {
    let mut conn = sql.conn().await?;
    let Some(project) = crate::access::resolve::project_of_attachment(&mut conn, id).await? else {
        return Err(DomainError::AttachmentNotFound(id.to_string()).into());
    };
    let _write = caller.write(&project)?;
    let row = row_by_id(&mut *conn, id).await?;
    Ok(row)
}
