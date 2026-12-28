use prince_inventory_core::{Comment, CommentDraft, CommentId, CommentTarget, Page, PageRequest};

use crate::{ClientError, InventoryClient};

impl InventoryClient {
    pub async fn list_comments(
        &self,
        target: CommentTarget,
        page: PageRequest,
    ) -> Result<Page<Comment>, ClientError> {
        self.json(self.page(&comments_of(target), page)).await
    }

    pub async fn create_comment(
        &self,
        target: CommentTarget,
        draft: &CommentDraft,
    ) -> Result<Comment, ClientError> {
        let url = self.url(&comments_of(target));
        self.json(self.http.post(url).json(draft)).await
    }

    pub async fn get_comment(&self, id: CommentId) -> Result<Comment, ClientError> {
        let url = self.url(&format!("comments/{}", id.0));
        self.json(self.http.get(url)).await
    }

    pub async fn edit_comment(
        &self,
        id: CommentId,
        draft: &CommentDraft,
    ) -> Result<Comment, ClientError> {
        let url = self.url(&format!("comments/{}", id.0));
        self.json(self.http.patch(url).json(draft)).await
    }

    pub async fn delete_comment(&self, id: CommentId) -> Result<(), ClientError> {
        let url = self.url(&format!("comments/{}", id.0));
        self.send(self.http.delete(url)).await?;
        Ok(())
    }
}

fn comments_of(target: CommentTarget) -> String {
    let collection = match target {
        CommentTarget::Item(_) => "items",
        CommentTarget::Location(_) => "locations",
    };
    format!("{collection}/{}/comments", target.entity_id())
}
