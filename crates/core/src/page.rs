use serde::{Deserialize, Serialize};

use crate::ValidationError;

/// The page size when none is asked for.
pub const DEFAULT_PAGE_LIMIT: i64 = 50;
/// The most records one page can hold.
pub const MAX_PAGE_LIMIT: i64 = 200;

/// Which part of a list to return.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageRequest {
    limit: i64,
    offset: i64,
}

impl PageRequest {
    /// A `limit` left out is [`DEFAULT_PAGE_LIMIT`] and an `offset` left out is zero. A `limit`
    /// outside 1 to [`MAX_PAGE_LIMIT`] or a negative `offset` is refused.
    pub fn new(limit: Option<i64>, offset: Option<i64>) -> Result<Self, ValidationError> {
        let limit = limit.unwrap_or(DEFAULT_PAGE_LIMIT);
        let offset = offset.unwrap_or(0);
        if !(1..=MAX_PAGE_LIMIT).contains(&limit) {
            return Err(ValidationError::PageLimit(limit));
        }
        if offset < 0 {
            return Err(ValidationError::NegativeOffset(offset));
        }
        Ok(Self { limit, offset })
    }

    pub fn limit(self) -> i64 {
        self.limit
    }

    pub fn offset(self) -> i64 {
        self.offset
    }

    /// The answer to this request: `items` out of `total` records in the whole list.
    pub fn answer<T>(self, items: Vec<T>, total: i64) -> Page<T> {
        Page {
            items,
            total,
            limit: self.limit,
            offset: self.offset,
        }
    }
}

impl Default for PageRequest {
    fn default() -> Self {
        Self {
            limit: DEFAULT_PAGE_LIMIT,
            offset: 0,
        }
    }
}

/// Part of a list, with how many records the whole list has.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
}

/// Whether a list or a search looks at archived items.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArchivedFilter {
    /// Only items that are not archived.
    #[default]
    Exclude,
    /// Every item.
    Include,
    /// Only archived items.
    Only,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_request_refuses_values_out_of_range_instead_of_clamping() {
        let left_out = PageRequest::new(None, None).unwrap();
        assert_eq!(left_out, PageRequest::default());
        assert_eq!((left_out.limit(), left_out.offset()), (50, 0));
        for limit in [1, MAX_PAGE_LIMIT] {
            assert_eq!(PageRequest::new(Some(limit), None).unwrap().limit(), limit);
        }
        for limit in [-1, 0, MAX_PAGE_LIMIT + 1] {
            assert_eq!(
                PageRequest::new(Some(limit), None),
                Err(ValidationError::PageLimit(limit))
            );
        }
        assert_eq!(
            PageRequest::new(None, Some(-1)),
            Err(ValidationError::NegativeOffset(-1))
        );
    }
}
