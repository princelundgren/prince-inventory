use crate::ArchivedFilter;

/// Which items a list or a search looks at: those that meet every part. The default leaves out
/// archived items and nothing else.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemFilter {
    pub archived: ArchivedFilter,
}

impl From<ArchivedFilter> for ItemFilter {
    fn from(archived: ArchivedFilter) -> Self {
        Self { archived }
    }
}
