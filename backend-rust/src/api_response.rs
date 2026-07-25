use serde::Serialize;

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Pagination {
    pub page: i64,
    pub size: i64,
    pub page_size: i64,
    pub total: i64,
    pub total_pages: i64,
}

impl Pagination {
    pub fn new(page: i64, page_size: i64, total: i64) -> Self {
        let page = page.max(1);
        let page_size = page_size.max(1);
        let total = total.max(0);
        Self {
            page,
            size: page_size,
            page_size,
            total,
            total_pages: (total + page_size - 1) / page_size,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Pagination;

    #[test]
    fn pagination_keeps_legacy_and_canonical_size_fields_equal() {
        let value = serde_json::to_value(Pagination::new(2, 20, 41)).unwrap();
        assert_eq!(value["size"], 20);
        assert_eq!(value["page_size"], 20);
        assert_eq!(value["total_pages"], 3);
    }
}
