use prince_inventory_core::{
    DeleteMode, Location, LocationDraft, LocationId, LocationNode, LocationPatch, Page, PageRequest,
};

use crate::{ClientError, InventoryClient};

impl InventoryClient {
    pub async fn list_locations(&self, page: PageRequest) -> Result<Page<Location>, ClientError> {
        self.json(self.page("locations", page)).await
    }

    /// The top-level locations, each with the locations in it.
    pub async fn location_tree(&self) -> Result<Vec<LocationNode>, ClientError> {
        self.json(self.http.get(self.url("locations/tree"))).await
    }

    pub async fn create_location(&self, draft: &LocationDraft) -> Result<Location, ClientError> {
        let request = self.http.post(self.url("locations")).json(draft);
        self.json(request).await
    }

    pub async fn get_location(&self, id: LocationId) -> Result<Location, ClientError> {
        let request = self.http.get(self.url(&format!("locations/{}", id.0)));
        self.json(request).await
    }

    pub async fn patch_location(
        &self,
        id: LocationId,
        patch: &LocationPatch,
    ) -> Result<Location, ClientError> {
        let url = self.url(&format!("locations/{}", id.0));
        self.json(self.http.patch(url).json(patch)).await
    }

    /// Deletes one location; `mode` says what happens to its contents. Items are never deleted.
    pub async fn delete_location(
        &self,
        id: LocationId,
        mode: DeleteMode,
    ) -> Result<(), ClientError> {
        let url = self.url(&format!("locations/{}", id.0));
        let request = self.http.delete(url);
        let request = match mode {
            DeleteMode::RefuseIfNotEmpty => request.query(&[("mode", "refuse_if_not_empty")]),
            DeleteMode::Unlink => request.query(&[("mode", "unlink")]),
            DeleteMode::ReassignTo(target) => request
                .query(&[("mode", "reassign_to")])
                .query(&[("target", target.0)]),
        };
        self.send(request).await?;
        Ok(())
    }
}
