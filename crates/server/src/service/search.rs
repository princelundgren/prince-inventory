use std::collections::HashSet;

use prince_inventory_core::{
    Item, ItemFilter, MAX_SEARCH_QUERY_LEN, Page, PageRequest, ValidationError,
};
use sqlx::Row;

use super::item_filter::{Conditions, meets_filter};
use super::items::{item_from_row, select_items};
use super::{Service, ServiceResult};

impl Service {
    /// Items that meet the filter and contain every word of `query` in name, description,
    /// tags, custom-field text and number values, or comments, best match first. Words match from
    /// their start. No words, no matches. A query longer than
    /// [`MAX_SEARCH_QUERY_LEN`] characters is refused.
    pub async fn search_items(
        &self,
        query: &str,
        filter: &ItemFilter,
        page: PageRequest,
    ) -> ServiceResult<Page<Item>> {
        check_query_len(query)?;
        // One snapshot for every read, so the total agrees with the rows.
        let mut tx = self.pool.begin().await?;
        let conditions = Conditions::look_up(&mut tx, filter).await?;
        let Some(expression) = match_expression(query) else {
            return Ok(page.answer(Vec::new(), 0));
        };
        let count = concat!(
            "SELECT COUNT(*) FROM item_search JOIN items ON items.id = item_search.rowid \
             WHERE item_search MATCH ?12 AND ",
            meets_filter!()
        );
        let total = conditions
            .bind(sqlx::query(count))
            .bind(&expression)
            .fetch_one(&mut *tx)
            .await?
            .try_get(0)?;
        // Name matches stay ahead of tag/field matches, and both ahead of description/comment
        // matches, even when an item has a long comment log.
        let select = select_items!(
            "JOIN (SELECT rowid AS match_id, \
             (bm25(item_search, 1.0, 0.0, 0.0, 0.0, 0.0) = 0) AS non_name, \
             (bm25(item_search, 0.0, 0.0, 1.0, 1.0, 0.0) = 0) AS non_label, rank \
             FROM item_search WHERE item_search MATCH ?12) \
             ON match_id = items.id WHERE ",
            meets_filter!(),
            " ORDER BY non_name, non_label, rank, items.id LIMIT ?13 OFFSET ?14"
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
/// That bounds the number of words a query can rank by.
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

/// Prefix matches cost far more than whole words, so a long query gets only these and one for its
/// last word.
const MAX_LEADING_PREFIXES: usize = 10;

/// Quotes every word, so none of the input is read as FTS5 query syntax, and drops repeats. Each
/// word is a prefix, past the first [`MAX_LEADING_PREFIXES`] only the last one.
pub(super) fn match_expression(query: &str) -> Option<String> {
    let mut seen = HashSet::new();
    let words: Vec<&str> = query
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|word| word.chars().any(char::is_alphanumeric))
        .filter(|word| {
            let bare = word.trim_matches(|c: char| !c.is_alphanumeric());
            seen.insert(bare.to_lowercase())
        })
        .collect();
    let last = words.len().checked_sub(1)?;
    let terms = words.iter().enumerate().map(|(index, word)| {
        let star = if index < MAX_LEADING_PREFIXES || index == last {
            "*"
        } else {
            ""
        };
        format!("\"{}\"{star}", word.replace('"', "\"\""))
    });
    Some(terms.collect::<Vec<_>>().join(" "))
}

#[cfg(test)]
mod tests {
    use super::match_expression;

    #[test]
    fn every_word_is_a_prefix() {
        assert_eq!(match_expression("cord dri").unwrap(), r#""cord"* "dri"*"#);
    }

    #[test]
    fn a_repeated_word_is_dropped() {
        assert_eq!(match_expression("a A a, a!").unwrap(), r#""a"*"#);
    }

    #[test]
    fn past_ten_words_only_the_first_ten_and_the_last_are_prefixes() {
        let query = (1..=12).map(|n| format!("w{n}")).collect::<Vec<_>>();

        let expression = match_expression(&query.join(" ")).unwrap();

        let prefixes = expression.split(' ').map(|word| word.ends_with('*'));
        assert_eq!(
            prefixes.collect::<Vec<_>>(),
            [[true; 10].as_slice(), &[false, true]].concat()
        );
    }
}
