use prince_inventory_core::Picture;

use crate::{ClientError, InventoryClient};

impl InventoryClient {
    /// Every name of the server's picture library, in the order of their ids.
    pub async fn pictures(&self) -> Result<Vec<Picture>, ClientError> {
        self.json(self.http.get(self.url("pictures"))).await
    }
}
