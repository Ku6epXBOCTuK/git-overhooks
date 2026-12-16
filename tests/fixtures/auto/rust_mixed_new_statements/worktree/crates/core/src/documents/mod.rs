pub async fn require_document(
    mut sql: impl Sql + Send,
    scope: &crate::ReadScope,
    id: &DocumentId,
) -> Result<Document> {
    let document = get_document(&mut sql, scope, id)
        .await?
        .ok_or_else(|| DomainError::DocumentNotFound(id.to_string()))?;
    Ok(document)
}