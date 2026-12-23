use prince_inventory_core::{EntityType, FieldDraft, FieldKey, FieldType};
use prince_inventory_server::db;
use prince_inventory_server::service::Service;
use tempfile::TempDir;

/// A service on a file database; the directory is removed when dropped.
pub async fn service() -> (Service, TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let url = format!("sqlite://{}", dir.path().join("inventory.db").display());
    let pool = db::connect_sqlite(&url).await.unwrap();
    db::migrate(&pool).await.unwrap();
    let service = Service::open(pool, dir.path().join("attachments")).unwrap();
    (service, dir)
}

/// Adds a field of a type that needs nothing but a name.
#[allow(dead_code)]
pub async fn define(service: &Service, entity: EntityType, key: &str, field_type: FieldType) {
    let draft = FieldDraft::new(key, field_type);
    let key = FieldKey::parse(key).unwrap();
    service.create_field(entity, &key, &draft).await.unwrap();
}
