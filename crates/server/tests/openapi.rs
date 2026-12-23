use std::process::Command;

use serde_json::Value;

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
        "get /api/v1/items",
        "post /api/v1/items",
        "get /api/v1/items/{id}",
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
        "get /api/v1/tags",
        "post /api/v1/tags",
        "get /api/v1/tags/{id}",
        "patch /api/v1/tags/{id}",
        "delete /api/v1/tags/{id}",
    ];
    expected.sort_unstable();
    routes.sort_unstable();
    assert_eq!(routes, expected);
    assert_references_resolve(&document, &document);
    // Sent as `null` when empty, never left out.
    let required = &document["components"]["schemas"]["Item"]["required"];
    assert!(required.as_array().unwrap().contains(&"location_id".into()));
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
