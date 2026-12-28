use prince_inventory_core::{
    EntityType, FieldDefinition, FieldDeleteMode, FieldDeletion, FieldDraft, FieldKey, FieldPreset,
    FieldValueCount, ItemFilter, PresetRequest,
};

use crate::items::filter_query;
use crate::{ClientError, InventoryClient};

impl InventoryClient {
    pub async fn list_fields(
        &self,
        entity: EntityType,
    ) -> Result<Vec<FieldDefinition>, ClientError> {
        let url = self.url(&format!("fields/{}", entity.as_str()));
        self.json(self.http.get(url)).await
    }

    pub async fn get_field(
        &self,
        entity: EntityType,
        key: &FieldKey,
    ) -> Result<FieldDefinition, ClientError> {
        let request = self.http.get(self.field_url(entity, key));
        self.json(request).await
    }

    /// Distinct non-empty values stored for a field with their record counts, most used first.
    pub async fn list_field_values(
        &self,
        entity: EntityType,
        key: &FieldKey,
        filter: Option<&ItemFilter>,
        query: Option<&str>,
    ) -> Result<Vec<FieldValueCount>, ClientError> {
        let url = format!("{}/values", self.field_url(entity, key));
        let mut request = self.http.get(url);
        if let Some(filter) = filter {
            request = request.query(&filter_query(filter));
        }
        if let Some(query) = query {
            request = request.query(&[("q", query)]);
        }
        self.json(request).await
    }

    pub async fn create_field(
        &self,
        entity: EntityType,
        key: &FieldKey,
        draft: &FieldDraft,
    ) -> Result<FieldDefinition, ClientError> {
        let request = self.http.post(self.field_url(entity, key)).json(draft);
        self.json(request).await
    }

    /// Replaces every writable part of the field.
    pub async fn update_field(
        &self,
        entity: EntityType,
        key: &FieldKey,
        draft: &FieldDraft,
    ) -> Result<FieldDefinition, ClientError> {
        let request = self.http.put(self.field_url(entity, key)).json(draft);
        self.json(request).await
    }

    /// Returns how many records lost a value.
    pub async fn delete_field(
        &self,
        entity: EntityType,
        key: &FieldKey,
        mode: FieldDeleteMode,
    ) -> Result<u64, ClientError> {
        let url = self.field_url(entity, key);
        let request = self.http.delete(url).query(&[("mode", mode)]);
        let deletion: FieldDeletion = self.json(request).await?;
        Ok(deletion.discarded)
    }

    /// Adds the preset's item fields and returns them.
    pub async fn apply_field_preset(
        &self,
        preset: FieldPreset,
    ) -> Result<Vec<FieldDefinition>, ClientError> {
        let url = self.url("fields/presets");
        let request = self.http.post(url).json(&PresetRequest { preset });
        self.json(request).await
    }

    fn field_url(&self, entity: EntityType, key: &FieldKey) -> String {
        self.url(&format!("fields/{}/{}", entity.as_str(), key.as_str()))
    }
}
