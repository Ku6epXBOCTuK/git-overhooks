use sqlx::{FromRow, QueryBuilder};

pub async fn get_document(
    mut sql: impl Sql,
    scope: &crate::ReadScope,
    id: &DocumentId,
) -> Result<Option<Document>> {
    let mut conn = sql.conn().await?;
    fetch_by_id(sql, scope, id, &mut *conn).await
}

pub async fn require_document(
    mut sql: impl Sql + Send,
    scope: &crate::ReadScope,
    id: &DocumentId,
) -> Result<Document> {
    let document = get_document(&mut *sql, scope, id).await?;
    Ok(document)
}