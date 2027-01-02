use prince_inventory_core::{
    Item, ItemDraft, ItemFilter, ItemId, ItemPatch, Page, PageRequest, QuantityAdjustment, Tag,
    TagCount, TagDraft, TagId, TagMode,
};
use serde_json::{Value, json};

use crate::{ClientError, InventoryClient};

impl InventoryClient {
    pub async fn list_items(
        &self,
        filter: &ItemFilter,
        page: PageRequest,
    ) -> Result<Page<Item>, ClientError> {
        let request = self.page("items", page).query(&filter_query(filter));
        self.json(request).await
    }

    /// Items with every word of `query`, each matching from the start of a word, best match first.
    pub async fn search_items(
        &self,
        query: &str,
        filter: &ItemFilter,
        page: PageRequest,
    ) -> Result<Page<Item>, ClientError> {
        let request = self
            .page("search", page)
            .query(&[("q", query)])
            .query(&filter_query(filter));
        self.json(request).await
    }

    pub async fn create_item(&self, draft: &ItemDraft) -> Result<Item, ClientError> {
        let request = self.http.post(self.url("items")).json(draft);
        self.json(request).await
    }

    pub async fn get_item(&self, id: ItemId) -> Result<Item, ClientError> {
        let request = self.http.get(self.url(&format!("items/{}", id.0)));
        self.json(request).await
    }

    pub async fn patch_item(&self, id: ItemId, patch: &ItemPatch) -> Result<Item, ClientError> {
        let url = self.url(&format!("items/{}", id.0));
        self.json(self.http.patch(url).json(patch)).await
    }

    pub async fn delete_item(&self, id: ItemId) -> Result<(), ClientError> {
        let request = self.http.delete(self.url(&format!("items/{}", id.0)));
        self.send(request).await?;
        Ok(())
    }

    /// Adds `delta`, which may be negative, to the quantity.
    pub async fn adjust_quantity(&self, id: ItemId, delta: i64) -> Result<Item, ClientError> {
        let url = self.url(&format!("items/{}/adjust", id.0));
        let request = self.http.post(url).json(&QuantityAdjustment { delta });
        self.json(request).await
    }

    pub async fn list_tags(&self, page: PageRequest) -> Result<Page<Tag>, ClientError> {
        self.json(self.page("tags", page)).await
    }

    /// Tags used by matching items with their item counts, most used first.
    pub async fn list_tag_counts(
        &self,
        filter: Option<&ItemFilter>,
        query: Option<&str>,
    ) -> Result<Vec<TagCount>, ClientError> {
        let mut request = self.http.get(self.url("tags/counts"));
        if let Some(filter) = filter {
            request = request.query(&filter_query(filter));
        }
        if let Some(query) = query {
            request = request.query(&[("q", query)]);
        }
        self.json(request).await
    }

    pub async fn create_tag(&self, draft: &TagDraft) -> Result<Tag, ClientError> {
        let request = self.http.post(self.url("tags")).json(draft);
        self.json(request).await
    }

    pub async fn get_tag(&self, id: TagId) -> Result<Tag, ClientError> {
        let request = self.http.get(self.url(&format!("tags/{}", id.0)));
        self.json(request).await
    }

    pub async fn rename_tag(&self, id: TagId, draft: &TagDraft) -> Result<Tag, ClientError> {
        let url = self.url(&format!("tags/{}", id.0));
        self.json(self.http.patch(url).json(draft)).await
    }

    pub async fn delete_tag(&self, id: TagId) -> Result<(), ClientError> {
        let request = self.http.delete(self.url(&format!("tags/{}", id.0)));
        self.send(request).await?;
        Ok(())
    }

    pub async fn item_tags(&self, id: ItemId) -> Result<Vec<Tag>, ClientError> {
        let url = self.url(&format!("items/{}/tags", id.0));
        self.json(self.http.get(url)).await
    }

    pub async fn add_item_tag(&self, id: ItemId, tag: TagId) -> Result<(), ClientError> {
        let url = self.url(&format!("items/{}/tags/{}", id.0, tag.0));
        self.send(self.http.put(url)).await?;
        Ok(())
    }

    pub async fn remove_item_tag(&self, id: ItemId, tag: TagId) -> Result<(), ClientError> {
        let url = self.url(&format!("items/{}/tags/{}", id.0, tag.0));
        self.send(self.http.delete(url)).await?;
        Ok(())
    }
}

pub(crate) fn filter_query(filter: &ItemFilter) -> Vec<(&'static str, Value)> {
    let mut query = vec![("archived", json!(filter.archived))];
    if let Some(location) = filter.location {
        query.push(("location", json!(location.id)));
        query.push(("nested", json!(location.nested)));
    }
    query.extend(filter.tags.iter().map(|tag| ("tag", json!(tag))));
    if filter.tag_mode != TagMode::All {
        query.push(("tag_mode", json!(filter.tag_mode)));
    }
    for (name, fields) in [
        ("field", &filter.fields),
        ("field_min", &filter.field_min),
        ("field_max", &filter.field_max),
    ] {
        query.extend(fields.iter().map(|field| {
            let text = format!("{}={}", field.key.as_str(), field.value);
            (name, json!(text))
        }));
    }
    for (name, quantity) in [
        ("quantity_min", filter.quantity_min),
        ("quantity_max", filter.quantity_max),
    ] {
        query.extend(quantity.map(|quantity| (name, json!(quantity))));
    }
    for (name, text) in [
        ("name", &filter.name),
        ("created_from", &filter.created_from),
        ("created_before", &filter.created_before),
        ("updated_from", &filter.updated_from),
        ("updated_before", &filter.updated_before),
    ] {
        query.extend(text.as_ref().map(|text| (name, json!(text))));
    }
    query
}
