use prince_inventory_core::{Item, MAX_SEARCH_QUERY_LEN, ValidationError};

use super::items::{item_from_row, select_items};
use super::{Service, ServiceResult};

impl Service {
    /// Items containing every word of `query` in name, description, tags or custom-field text
    /// and number values, archived ones included, best match first. The last word also matches as
    /// a prefix. No words, no matches. A query longer than [`MAX_SEARCH_QUERY_LEN`] characters is
    /// refused.
    pub async fn search_items(&self, query: &str) -> ServiceResult<Vec<Item>> {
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
            return Ok(Vec::new());
        };
        let rows = sqlx::query(select_items!(
            "JOIN (SELECT rowid AS match_id, rank FROM item_search WHERE item_search MATCH ?) \
             ON match_id = id ORDER BY rank, id"
        ))
        .bind(expression)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.iter().map(item_from_row).collect::<Result<_, _>>()?)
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
