pub async fn require_document(
    mut sql: impl Sql + Send,
    scope: &crate::ReadScope,
    id: &DocumentId,
) -> Result<Document> {
    let mut conn = sql.conn().await?;
    get_document(&mut *conn, id)
        .await?
        .ok_or_else(|| AppError::not_found(format!("document {id} not found")))
}