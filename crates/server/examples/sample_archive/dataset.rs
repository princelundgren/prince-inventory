use std::collections::{BTreeMap, HashMap};
use std::error::Error;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use flate2::Compression;
use flate2::write::GzEncoder;
use prince_inventory_core::{
    ARCHIVE_FORMAT, ARCHIVE_VERSION, ArchiveChecker, ArchivedAttachment, ArchivedItem,
    ArchivedPerson, Attachment, AttachmentId, AttachmentTarget, Comment, CommentId, CommentTarget,
    FieldDefinition, Filename, Item, ItemId, LabelCode, LastIds, Location, LocationId, MimeType,
    PictureId, Quantity, Sha256Digest, Tag, TagId, ValidationError,
};
use prince_inventory_server::db;
use prince_inventory_server::service::Service;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use tokio::io::AsyncReadExt;

/// Summary counts of the generated sample dataset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SampleStats {
    pub items: usize,
    pub active_items: usize,
    pub archived_items: usize,
    pub locations: usize,
    pub tags: usize,
    pub fields: usize,
    pub attachments: usize,
    pub unique_files: usize,
    pub comments: usize,
    pub edited_comments: usize,
}

/// Top-level JSON shape of `web/src/demo/seed-data.json`.
/// Intentionally omits `deny_unknown_fields` because `api_keys` is browser-demo only.
#[derive(Deserialize)]
struct RawSeedData {
    fields: Vec<FieldDefinition>,
    locations: Vec<RawLocation>,
    tags: Vec<String>,
    assets: HashMap<String, RawAssetMeta>,
    base_items: Vec<RawBaseItem>,
    catalog: Vec<RawCatalogItem>,
    item_attachments: Vec<RawItemAttachment>,
    location_attachments: Vec<RawLocationAttachment>,
    comments: Vec<RawComment>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAssetMeta {
    mime_type: String,
    sha256: String,
    size_bytes: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLocation {
    id: i64,
    name: String,
    parent_id: Option<i64>,
    description: String,
    extra: Map<String, Value>,
    created_at: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawBaseItem {
    #[serde(default)]
    picture: Option<PictureId>,
    id: i64,
    name: String,
    description: String,
    quantity: i64,
    location_id: Option<i64>,
    extra: Map<String, Value>,
    #[serde(default)]
    archived: bool,
    created_at: String,
    updated_at: Option<String>,
    tag_ids: Vec<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCatalogItem {
    #[serde(default)]
    picture: Option<PictureId>,
    name: String,
    desc: String,
    at: String,
    upd: Option<String>,
    loc: Option<i64>,
    qty: Option<i64>,
    brand: Option<String>,
    cond: Option<String>,
    pwr: Option<Vec<String>>,
    bought: Option<String>,
    warr: Option<i64>,
    model: Option<String>,
    price: Option<f64>,
    ins: Option<bool>,
    url: Option<String>,
    tags: Vec<i64>,
    #[serde(default)]
    arch: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawItemAttachment {
    item: i64,
    asset: String,
    at: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLocationAttachment {
    loc: i64,
    asset: String,
    at: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawComment {
    #[serde(rename = "type")]
    entity_type: String,
    id: i64,
    body: String,
    at: String,
    upd: Option<String>,
}

#[derive(Serialize)]
struct InventoryDocument {
    format: &'static str,
    version: u32,
    last_ids: LastIds,
    people: Vec<ArchivedPerson>,
    fields: Vec<FieldDefinition>,
    locations: Vec<Location>,
    tags: Vec<Tag>,
    items: Vec<ArchivedItem>,
    attachments: Vec<ArchivedAttachment>,
    comments: Vec<Comment>,
}

impl SampleStats {
    fn of(doc: &InventoryDocument, unique_files: usize) -> Self {
        Self {
            items: doc.items.len(),
            active_items: doc.items.iter().filter(|i| !i.item.archived).count(),
            archived_items: doc.items.iter().filter(|i| i.item.archived).count(),
            locations: doc.locations.len(),
            tags: doc.tags.len(),
            fields: doc.fields.len(),
            attachments: doc.attachments.len(),
            unique_files,
            comments: doc.comments.len(),
            edited_comments: doc
                .comments
                .iter()
                .filter(|c| c.updated_at != c.created_at)
                .count(),
        }
    }
}

/// Default location of `web/src/demo` relative to this crate.
pub fn default_demo_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/src/demo")
}

/// Builds a canonical, reproducible archive v4 `.tar.gz` for the sample dataset by assembling the
/// records from `demo_dir/seed-data.json` and `demo_dir/assets/`, restoring them into a fresh
/// in-memory SQLite [`Service`], and exporting through [`Service::export_archive`].
pub async fn build_sample_archive(
    demo_dir: &Path,
) -> Result<(Vec<u8>, SampleStats), Box<dyn Error>> {
    let raw_bytes = fs::read(demo_dir.join("seed-data.json"))?;
    let raw: RawSeedData = serde_json::from_slice(&raw_bytes)?;

    let assets = load_assets(demo_dir, &raw.assets)?;
    let doc = expand_seed(raw)?;
    check_records(&doc)?;
    let files = files_by_digest(&doc.attachments, &assets)?;
    let stats = SampleStats::of(&doc, files.len());
    let archive = round_trip(&pack_tar_gz(&serde_json::to_vec(&doc)?, &files)?).await?;

    Ok((archive, stats))
}

fn load_assets(
    demo_dir: &Path,
    expected: &HashMap<String, RawAssetMeta>,
) -> Result<HashMap<String, Vec<u8>>, Box<dyn Error>> {
    let assets_dir = demo_dir.join("assets");
    let mut asset_bytes = HashMap::with_capacity(expected.len());
    for (filename, meta) in expected {
        let bytes = fs::read(assets_dir.join(filename))?;
        if bytes.len() as i64 != meta.size_bytes {
            return Err(format!(
                "asset '{filename}' size mismatch: file has {} bytes, seed-data.json says {}",
                bytes.len(),
                meta.size_bytes
            )
            .into());
        }
        let digest = sha256_hex(&bytes);
        if digest != meta.sha256 {
            return Err(format!(
                "asset '{filename}' digest mismatch: file is {digest}, seed-data.json says {}",
                meta.sha256
            )
            .into());
        }
        asset_bytes.insert(filename.clone(), bytes);
    }
    Ok(asset_bytes)
}

fn expand_seed(raw: RawSeedData) -> Result<InventoryDocument, Box<dyn Error>> {
    let fields = raw.fields;
    let locations: Vec<Location> = raw
        .locations
        .into_iter()
        .map(|loc| Location {
            id: LocationId(loc.id),
            name: loc.name,
            parent_id: loc.parent_id.map(LocationId),
            description: loc.description,
            extra: loc.extra,
            primary_image_id: None,
            created_at: loc.created_at.clone(),
            updated_at: loc.created_at,
        })
        .collect();

    let tags: Vec<Tag> = raw
        .tags
        .into_iter()
        .enumerate()
        .map(|(index, name)| Tag {
            id: TagId((index + 1) as i64),
            name,
        })
        .collect();

    let mut items = Vec::with_capacity(raw.base_items.len() + raw.catalog.len());
    let mut attachments = Vec::new();
    let mut next_attachment_id: i64 = 1;

    let mut push_attachment = |target: AttachmentTarget,
                               asset_name: &str,
                               created_at: &str|
     -> Result<(), Box<dyn Error>> {
        let meta = raw
            .assets
            .get(asset_name)
            .ok_or_else(|| format!("unknown sample asset '{asset_name}'"))?;
        let id = AttachmentId(next_attachment_id);
        next_attachment_id += 1;
        attachments.push(ArchivedAttachment {
            position: None,
            attachment: Attachment {
                id,
                target,
                filename: Filename::parse(asset_name)?,
                mime_type: MimeType::parse(&meta.mime_type)?,
                sha256: Sha256Digest::parse(&meta.sha256)?,
                size_bytes: meta.size_bytes,
                created_at: created_at.to_owned(),
            },
        });
        Ok(())
    };

    // Items' files come first, as in web/src/demo/seed.ts, so that both give the same IDs.
    for item_att in &raw.item_attachments {
        push_attachment(
            AttachmentTarget::Item(ItemId(item_att.item)),
            &item_att.asset,
            &item_att.at,
        )?;
    }
    for loc_att in &raw.location_attachments {
        push_attachment(
            AttachmentTarget::Location(LocationId(loc_att.loc)),
            &loc_att.asset,
            &loc_att.at,
        )?;
    }

    let base_count = raw.base_items.len() as i64;
    for base in raw.base_items {
        let updated_at = base.updated_at.unwrap_or_else(|| base.created_at.clone());
        let item_id = ItemId(base.id);
        items.push(ArchivedItem {
            item: Item {
                id: item_id,
                code: Some(sample_code(item_id)?),
                name: base.name,
                description: base.description,
                quantity: Quantity::new(base.quantity)?,
                location_id: base.location_id.map(LocationId),
                extra: base.extra,
                archived: base.archived,
                picture: base.picture,
                image_ids: Vec::new(),
                primary_image_id: None,
                created_at: base.created_at,
                updated_at,
            },
            tag_ids: base.tag_ids.into_iter().map(TagId).collect(),
        });
    }

    for (index, entry) in raw.catalog.into_iter().enumerate() {
        let item_id = ItemId(base_count + index as i64 + 1);
        items.push(expand_catalog_item(item_id, entry)?);
    }

    let comments: Vec<Comment> = raw
        .comments
        .into_iter()
        .enumerate()
        .map(|(index, comment)| {
            let target = match comment.entity_type.as_str() {
                "item" => Ok(CommentTarget::Item(ItemId(comment.id))),
                "location" => Ok(CommentTarget::Location(LocationId(comment.id))),
                other => Err(format!("unknown comment entity type '{other}'")),
            }?;
            let updated_at = comment.upd.unwrap_or_else(|| comment.at.clone());
            Ok(Comment {
                id: CommentId((index + 1) as i64),
                target,
                body: comment.body,
                created_at: comment.at,
                updated_at,
                author: None,
            })
        })
        .collect::<Result<_, Box<dyn Error>>>()?;

    let last_ids = LastIds {
        item: items.iter().map(|i| i.item.id.0).max().unwrap_or(0),
        location: locations.iter().map(|l| l.id.0).max().unwrap_or(0),
        tag: tags.iter().map(|t| t.id.0).max().unwrap_or(0),
        attachment: attachments
            .iter()
            .map(|a| a.attachment.id.0)
            .max()
            .unwrap_or(0),
        comment: comments.iter().map(|c| c.id.0).max().unwrap_or(0),
    };

    Ok(InventoryDocument {
        format: ARCHIVE_FORMAT,
        version: ARCHIVE_VERSION,
        last_ids,
        people: Vec::new(),
        fields,
        locations,
        tags,
        items,
        attachments,
        comments,
    })
}

/// The ID with leading zeros, as in web/src/demo/seed.ts, so that the sample is the same each time.
fn sample_code(id: ItemId) -> Result<LabelCode, ValidationError> {
    LabelCode::parse(&format!("{:010}", id.0))
}

fn expand_catalog_item(
    item_id: ItemId,
    entry: RawCatalogItem,
) -> Result<ArchivedItem, Box<dyn Error>> {
    let mut extra = Map::new();
    extra.insert(
        "condition".to_owned(),
        Value::String(entry.cond.unwrap_or_else(|| "Good".to_owned())),
    );
    if let Some(brand) = entry.brand {
        extra.insert("brand".to_owned(), Value::String(brand));
    }
    if let Some(pwr) = entry.pwr
        && !pwr.is_empty()
    {
        extra.insert(
            "power_source".to_owned(),
            Value::Array(pwr.into_iter().map(Value::String).collect()),
        );
    }
    if let Some(bought) = entry.bought {
        extra.insert("purchased_on".to_owned(), Value::String(bought));
    }
    if let Some(warr) = entry.warr {
        extra.insert("warranty_months".to_owned(), Value::from(warr));
    }
    if let Some(model) = entry.model {
        extra.insert("model_number".to_owned(), Value::String(model));
    }
    if let Some(price) = entry.price {
        extra.insert("price".to_owned(), Value::from(price));
    }
    if let Some(insured) = entry.ins {
        extra.insert("insured".to_owned(), Value::Bool(insured));
    }
    if let Some(url) = entry.url {
        extra.insert("reference_url".to_owned(), Value::String(url));
    }
    let updated_at = entry.upd.unwrap_or_else(|| entry.at.clone());
    Ok(ArchivedItem {
        item: Item {
            id: item_id,
            code: Some(sample_code(item_id)?),
            name: entry.name,
            description: entry.desc,
            quantity: Quantity::new(entry.qty.unwrap_or(1))?,
            location_id: entry.loc.map(LocationId),
            extra,
            archived: entry.arch,
            picture: entry.picture,
            image_ids: Vec::new(),
            primary_image_id: None,
            created_at: entry.at,
            updated_at,
        },
        tag_ids: entry.tags.into_iter().map(TagId).collect(),
    })
}

fn check_records(doc: &InventoryDocument) -> Result<(), Box<dyn Error>> {
    let mut checker = ArchiveChecker::for_restore(doc.version, doc.last_ids)?;
    for field in &doc.fields {
        checker.field(field)?;
    }
    for location in &doc.locations {
        checker.location(location)?;
    }
    for tag in &doc.tags {
        checker.tag(tag)?;
    }
    for item in &doc.items {
        checker.item(item)?;
    }
    for attachment in &doc.attachments {
        checker.attachment(attachment)?;
    }
    for comment in &doc.comments {
        checker.comment(comment)?;
    }
    checker.finish()?;
    Ok(())
}

fn files_by_digest<'a>(
    attachments: &[ArchivedAttachment],
    assets: &'a HashMap<String, Vec<u8>>,
) -> Result<BTreeMap<String, &'a [u8]>, Box<dyn Error>> {
    let mut files = BTreeMap::new();
    for ArchivedAttachment { attachment, .. } in attachments {
        let filename = attachment.filename.as_str();
        let bytes = assets
            .get(filename)
            .ok_or_else(|| format!("missing bytes for '{filename}'"))?;
        files
            .entry(attachment.sha256.as_str().to_owned())
            .or_insert(bytes.as_slice());
    }
    Ok(files)
}

async fn round_trip(initial_archive: &[u8]) -> Result<Vec<u8>, Box<dyn Error>> {
    // Round-trip through a fresh SQLite Service so the exported bytes match `Service::export_archive`
    // verbatim and pass every database, FTS5, and archive invariant.
    let temp_dir = tempfile::tempdir()?;
    let pool = db::connect_sqlite("sqlite::memory:").await?;
    db::migrate(&pool).await?;
    let service = Service::open(pool.clone(), temp_dir.path())?;
    let mut incoming = service.receive_archive(64 * 1024 * 1024)?;
    incoming.write(initial_archive).await?;
    service.restore_archive(incoming).await?;

    let mut export = service.export_archive().await?;
    let mut canonical = Vec::with_capacity(export.size_bytes() as usize);
    export.read_to_end(&mut canonical).await?;
    drop(export);
    pool.close().await;

    Ok(canonical)
}

fn pack_tar_gz(
    inventory_json: &[u8],
    files_by_digest: &BTreeMap<String, &[u8]>,
) -> Result<Vec<u8>, Box<dyn Error>> {
    let mut tar = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::default()));
    append_file(&mut tar, "inventory.json", inventory_json)?;
    for (digest, content) in files_by_digest {
        append_file(&mut tar, &format!("attachments/{digest}"), content)?;
    }
    let encoder = tar.into_inner()?;
    Ok(encoder.finish()?)
}

fn append_file(
    tar: &mut tar::Builder<impl std::io::Write>,
    name: &str,
    content: &[u8],
) -> std::io::Result<()> {
    let mut header = tar::Header::new_gnu();
    header.set_entry_type(tar::EntryType::Regular);
    header.set_mode(0o600);
    header.set_uid(0);
    header.set_gid(0);
    header.set_mtime(0);
    header.set_size(content.len() as u64);
    tar.append_data(&mut header, name, content)
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for byte in digest {
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}
