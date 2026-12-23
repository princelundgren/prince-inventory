use prince_inventory_core::{
    ArchivedFilter, Item, MAX_SEARCH_QUERY_LEN, Page, PageRequest, ValidationError,
};

use super::items::{archived_range, item_from_row, select_items};
use super::{Service, ServiceResult};

impl Service {
    /// Items the filter lets through that contain every word of `query` in name, description,
    /// tags or custom-field text and number values, best match first. The last word also matches
    /// as a prefix. No words, no matches. A query longer than [`MAX_SEARCH_QUERY_LEN`] characters
    /// is refused.
    pub async fn search_items(
        &self,
        query: &str,
        archived: ArchivedFilter,
        page: PageRequest,
    ) -> ServiceResult<Page<Item>> {
        // Ranking cost grows with the square of a repeated word's count.
        let actual = query.chars().count();
        if actual > MAX_SEARCH_QUERY_LEN {
            return Err(ValidationError::SearchQueryTooLong {
                max: MAX_SEARCH_QUERY_LEN,
                actual,
            }
            .into());
        }
        let Some(expression) = match_expression(query) else {
            return Ok(page.answer(Vec::new(), 0));
        };
        let (lowest, highest) = archived_range(archived);
        // One snapshot for both reads, so the total agrees with the rows.
        let mut tx = self.pool.begin().await?;
        let total = sqlx::query_scalar(
            "SELECT COUNT(*) FROM item_search JOIN items ON items.id = item_search.rowid \
             WHERE item_search MATCH ? AND items.archived BETWEEN ? AND ?",
        )
        .bind(&expression)
        .bind(lowest)
        .bind(highest)
        .fetch_one(&mut *tx)
        .await?;
        let rows = sqlx::query(select_items!(
            "JOIN (SELECT rowid AS match_id, rank FROM item_search WHERE item_search MATCH ?) \
             ON match_id = id WHERE archived BETWEEN ? AND ? \
             ORDER BY rank, id LIMIT ? OFFSET ?"
        ))
        .bind(&expression)
        .bind(lowest)
        .bind(highest)
        .bind(page.limit())
        .bind(page.offset())
        .fetch_all(&mut *tx)
        .await?;
        let items = rows.iter().map(item_from_row).collect::<Result<_, _>>()?;
        Ok(page.answer(items, total))
    }
}

/// Quotes every word, so none of the input is read as FTS5 query syntax.
fn match_expression(query: &str) -> Option<String> {
    let words: Vec<String> = query
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|word| word.chars().any(char::is_alphanumeric))
        .map(|word| format!("\"{}\"", word.replace('"', "\"\"")))
        .collect();
    (!words.is_empty()).then(|| words.join(" ") + "*")
}
