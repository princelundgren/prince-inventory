use prince_inventory_core::{
    Item, ItemFilter, MAX_SEARCH_QUERY_LEN, Page, PageRequest, ValidationError,
};
use sqlx::Row;

use super::item_filter::{Conditions, meets_filter};
use super::items::{item_from_row, select_items};
use super::{Service, ServiceResult};

impl Service {
    /// Items that meet the filter and contain every word of `query` in name, description,
    /// tags or custom-field text and number values, best match first. The last word also matches
    /// as a prefix. No words, no matches. A query longer than [`MAX_SEARCH_QUERY_LEN`] characters
    /// is refused.
    pub async fn search_items(
        &self,
        query: &str,
        filter: &ItemFilter,
        page: PageRequest,
    ) -> ServiceResult<Page<Item>> {
        // Ranking cost grows with the square of a repeated word's count.
        check_query_len(query)?;
        // One snapshot for every read, so the total agrees with the rows.
        let mut tx = self.pool.begin().await?;
        let conditions = Conditions::look_up(&mut tx, filter).await?;
        let Some(expression) = match_expression(query) else {
            return Ok(page.answer(Vec::new(), 0));
        };
        let count = concat!(
            "SELECT COUNT(*) FROM item_search JOIN items ON items.id = item_search.rowid \
             WHERE item_search MATCH ?6 AND ",
            meets_filter!()
        );
        let total = conditions
            .bind(sqlx::query(count))
            .bind(&expression)
            .fetch_one(&mut *tx)
            .await?
            .try_get(0)?;
        let select = select_items!(
            "JOIN (SELECT rowid AS match_id, rank FROM item_search WHERE item_search MATCH ?6) \
             ON match_id = items.id WHERE ",
            meets_filter!(),
            " ORDER BY rank, items.id LIMIT ?7 OFFSET ?8"
        );
        let rows = conditions
            .bind(sqlx::query(select))
            .bind(&expression)
            .bind(page.limit())
            .bind(page.offset())
            .fetch_all(&mut *tx)
            .await?;
        let items = rows.iter().map(item_from_row).collect::<Result<_, _>>()?;
        Ok(page.answer(items, total))
    }
}

/// Refuses a search query longer than [`MAX_SEARCH_QUERY_LEN`] characters.
pub(super) fn check_query_len(query: &str) -> Result<(), ValidationError> {
    let actual = query.chars().count();
    if actual > MAX_SEARCH_QUERY_LEN {
        return Err(ValidationError::SearchQueryTooLong {
            max: MAX_SEARCH_QUERY_LEN,
            actual,
        });
    }
    Ok(())
}

/// Quotes every word, so none of the input is read as FTS5 query syntax.
pub(super) fn match_expression(query: &str) -> Option<String> {
    let words: Vec<String> = query
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|word| word.chars().any(char::is_alphanumeric))
        .map(|word| format!("\"{}\"", word.replace('"', "\"\"")))
        .collect();
    (!words.is_empty()).then(|| words.join(" ") + "*")
}
