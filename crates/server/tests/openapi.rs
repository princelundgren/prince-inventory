use std::process::Command;

use serde_json::Value;

#[test]
fn the_web_client_is_generated_from_the_current_document() {
    let committed = include_str!("../../../web/openapi.json").replace("\r\n", "\n");

    let current = prince_inventory_server::openapi_document()
        .to_pretty_json()
        .unwrap();

    assert!(
        committed.trim_end() == current,
        "web/openapi.json is out of date; run \
         `cargo run -p prince-inventory-server -- openapi > web/openapi.json`"
    );
}

#[test]
fn openapi_prints_every_route_and_creates_no_files() {
    let dir = tempfile::tempdir().unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_prince-inventory"))
        .arg("openapi")
        .current_dir(dir.path())
        .env_clear()
        .output()
        .unwrap();

    assert!(output.status.success());
    assert_eq!(dir.path().read_dir().unwrap().count(), 0);
    let document: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(document["openapi"].as_str().unwrap().starts_with("3.1"));
    let mut routes: Vec<String> = document["paths"]
        .as_object()
        .unwrap()
        .iter()
        .flat_map(|(path, operations)| {
            let methods = operations.as_object().unwrap().keys();
            methods.map(move |method| format!("{method} {path}"))
        })
        .collect();
    let mut expected = [
        "get /api/v1/health",
        "get /api/v1/auth/session",
        "post /api/v1/auth/setup",
        "post /api/v1/auth/login",
        "post /api/v1/auth/join",
        "post /api/v1/auth/join/name",
        "post /api/v1/auth/login/passkey/start",
        "post /api/v1/auth/login/passkey",
        "post /api/v1/auth/logout",
        "post /api/v1/auth/password",
        "patch /api/v1/auth/me",
        "get /api/v1/auth/me/filter-buttons",
        "put /api/v1/auth/me/filter-buttons",
        "get /api/v1/people",
        "post /api/v1/people",
        "post /api/v1/people/{id}/join-link",
        "post /api/v1/people/{id}/remove",
        "get /api/v1/api-keys",
        "post /api/v1/api-keys",
        "delete /api/v1/api-keys/{id}",
        "get /api/v1/auth/codes",
        "post /api/v1/auth/codes",
        "post /api/v1/auth/codes/start",
        "post /api/v1/auth/codes/recovery",
        "post /api/v1/auth/codes/off",
        "get /api/v1/auth/passkeys",
        "post /api/v1/auth/passkeys",
        "post /api/v1/auth/passkeys/start",
        "delete /api/v1/auth/passkeys/{id}",
        "get /api/v1/items",
        "get /api/v1/items/ranges",
        "post /api/v1/items",
        "get /api/v1/items/{id}",
        "get /api/v1/items/by-code/{code}",
        "patch /api/v1/items/{id}",
        "delete /api/v1/items/{id}",
        "post /api/v1/items/{id}/adjust",
        "get /api/v1/items/{id}/tags",
        "put /api/v1/items/{id}/tags/{tag_id}",
        "delete /api/v1/items/{id}/tags/{tag_id}",
        "get /api/v1/locations",
        "post /api/v1/locations",
        "get /api/v1/locations/tree",
        "get /api/v1/locations/{id}",
        "patch /api/v1/locations/{id}",
        "delete /api/v1/locations/{id}",
        "get /api/v1/fields/{entity_type}",
        "put /api/v1/fields/{entity_type}",
        "post /api/v1/fields/presets",
        "get /api/v1/fields/{entity_type}/{key}",
        "get /api/v1/fields/{entity_type}/{key}/values",
        "post /api/v1/fields/{entity_type}/{key}",
        "put /api/v1/fields/{entity_type}/{key}",
        "delete /api/v1/fields/{entity_type}/{key}",
        "get /api/v1/search",
        "get /api/v1/items/{id}/attachments",
        "post /api/v1/items/{id}/attachments",
        "get /api/v1/locations/{id}/attachments",
        "post /api/v1/locations/{id}/attachments",
        "get /api/v1/attachments/{id}",
        "delete /api/v1/attachments/{id}",
        "get /api/v1/attachments/{id}/content",
        "get /api/v1/attachments/{id}/thumbnail",
        "get /api/v1/items/{id}/comments",
        "post /api/v1/items/{id}/comments",
        "get /api/v1/locations/{id}/comments",
        "post /api/v1/locations/{id}/comments",
        "get /api/v1/comments/{id}",
        "patch /api/v1/comments/{id}",
        "delete /api/v1/comments/{id}",
        "get /api/v1/tags",
        "get /api/v1/tags/counts",
        "post /api/v1/tags",
        "get /api/v1/tags/{id}",
        "patch /api/v1/tags/{id}",
        "delete /api/v1/tags/{id}",
        "post /api/v1/export",
        "put /api/v1/import/archive",
        "post /api/v1/import/homebox",
        "get /api/v1/pictures",
    ];
    expected.sort_unstable();
    routes.sort_unstable();
    assert_eq!(routes, expected);
    assert_references_resolve(&document, &document);
    let field = &document["components"]["schemas"]["FieldDefinition"];
    for member in ["entity_type", "key", "name"] {
        assert!(field["properties"][member].is_object(), "{member}");
    }
    // Sent as `null` or `[]` when empty, never left out.
    for (schema, member) in [
        ("Item", "location_id"),
        ("Item", "image_ids"),
        ("Item", "primary_image_id"),
        ("Location", "parent_id"),
        ("Location", "primary_image_id"),
        ("FieldDefinition", "unit"),
        ("FieldDefinition", "default_value"),
    ] {
        let required = &document["components"]["schemas"][schema]["required"];
        let required = required.as_array().unwrap();
        assert!(required.contains(&member.into()), "{schema}.{member}");
    }
    let put = &document["paths"]["/api/v1/fields/{entity_type}/{key}"]["put"];
    let description = put["description"].as_str().unwrap();
    assert!(description.contains("without `entity_type` and `key`"));
}

fn assert_references_resolve(document: &Value, part: &Value) {
    match part {
        Value::Object(members) => {
            if let Some(reference) = members.get("$ref").and_then(Value::as_str) {
                let pointer = reference
                    .strip_prefix('#')
                    .unwrap_or_else(|| panic!("{reference} points outside the document"));
                assert!(document.pointer(pointer).is_some(), "{reference}");
            }
            for member in members.values() {
                assert_references_resolve(document, member);
            }
        }
        Value::Array(elements) => {
            for element in elements {
                assert_references_resolve(document, element);
            }
        }
        _ => {}
    }
}
