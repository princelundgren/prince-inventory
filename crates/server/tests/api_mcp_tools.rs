//! What the MCP tools answer, and whom: each call looks the key up again.

mod common;

use common::mcp::{
    CURRENT_VERSION, OLDER_VERSION, ask, call, data, initialize_params, key, outcome, refusal,
    request,
};
use common::{HeldRequest, define, serve};
use prince_inventory_core::{
    AttachmentTarget, EntityType, FieldType, ItemDraft, LocationDraft, Scope,
};
use prince_inventory_server::db;
use reqwest::Client;
use serde_json::{Value, json};

fn tool_names(answer: &Value) -> Vec<&str> {
    let tools = answer["result"]["tools"].as_array();
    let tools = tools.unwrap_or_else(|| panic!("{answer}"));
    tools
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect()
}

/// A request as a current client sends it: the version and the client in each, no `initialize`.
async fn ask_current(base: &str, token: &str, method: &str, tool: Option<(&str, Value)>) -> Value {
    let mut params = json!({"_meta": {
        "io.modelcontextprotocol/protocolVersion": CURRENT_VERSION,
        "io.modelcontextprotocol/clientInfo": {"name": "test", "version": "1"},
        "io.modelcontextprotocol/clientCapabilities": {},
    }});
    if let Some((name, arguments)) = &tool {
        params["name"] = json!(name);
        params["arguments"] = arguments.clone();
    }
    let mut request = request(&Client::new(), base, method, params)
        .bearer_auth(token)
        .header("MCP-Protocol-Version", CURRENT_VERSION)
        .header("Mcp-Method", method);
    if let Some((name, _)) = tool {
        request = request.header("Mcp-Name", name);
    }
    let response = request.send().await.unwrap();
    assert_eq!(response.status(), 200);
    response.json().await.unwrap()
}

#[tokio::test]
async fn an_older_client_and_a_current_one_list_and_call_tools() {
    let (base, service, _dir) = serve().await;
    service.create_tag("tools").await.unwrap();
    let token = key(&service, Scope::Read).await;

    let initialized = ask(&base, "initialize", initialize_params()).await;
    let older = ask(&base, "tools/list", json!({})).await;
    let current = ask_current(&base, &token, "tools/list", None).await;
    let tags = ask_current(&base, &token, "tools/call", Some(("list_tags", json!({})))).await;

    assert_eq!(initialized["result"]["protocolVersion"], OLDER_VERSION);
    assert!(tool_names(&older).contains(&"list_tags"), "{older}");
    assert!(tool_names(&older).contains(&"add_item"), "{older}");
    assert_eq!(tool_names(&current), READ_TOOLS);
    assert_eq!(current["result"]["cacheScope"], "private");
    let (failed, text) = outcome(&tags);
    assert!(!failed && text.contains("\"tools\""), "{text}");
}

const READ_TOOLS: [&str; 7] = [
    "get_item",
    "get_location",
    "list_comments",
    "list_fields",
    "list_locations",
    "list_tags",
    "search_items",
];
const WRITE_TOOLS: [&str; 8] = [
    "add_comment",
    "add_item",
    "add_location",
    "add_tag",
    "edit_comment",
    "edit_item",
    "edit_item_tags",
    "edit_location",
];

#[tokio::test]
async fn a_key_is_shown_the_tools_its_scope_opens() {
    let (base, service, _dir) = serve().await;
    let every: Vec<&str> = READ_TOOLS.iter().chain(&WRITE_TOOLS).copied().collect();

    for (scope, mut expected) in [
        (Scope::Read, READ_TOOLS.to_vec()),
        (Scope::Write, every.clone()),
        (Scope::Manage, every),
    ] {
        let token = key(&service, scope).await;
        let answer = ask_current(&base, &token, "tools/list", None).await;
        let mut names = tool_names(&answer);
        names.sort_unstable();
        expected.sort_unstable();
        assert_eq!(names, expected, "{scope:?}");
    }
}

#[tokio::test]
async fn a_read_key_cannot_use_a_tool_that_writes() {
    let (base, service, _dir) = serve().await;
    let token = key(&service, Scope::Read).await;
    let drill = service.create_item(&ItemDraft::new("drill")).await.unwrap();
    let that_would_write = [
        ("add_item", json!({"name": "saw"})),
        ("edit_item", json!({"id": drill.id.0, "name": "saw"})),
    ];

    let every = WRITE_TOOLS.map(|tool| (tool, json!({})));
    for (tool, arguments) in every.into_iter().chain(that_would_write) {
        let answer = ask_current(&base, &token, "tools/call", Some((tool, arguments))).await;

        let (failed, text) = outcome(&answer);
        assert!(
            failed && text.contains("insufficient_scope"),
            "{tool}: {text}"
        );
    }
    let items = data(&base, "search_items", json!({})).await;
    assert_eq!(names(&items), ["drill"]);
}

#[tokio::test]
async fn a_tool_is_described_on_one_line_and_says_whether_it_only_reads() {
    let (base, _service, _dir) = serve().await;

    let answer = ask(&base, "tools/list", json!({})).await;

    for tool in answer["result"]["tools"].as_array().unwrap() {
        let reads = READ_TOOLS.contains(&tool["name"].as_str().unwrap());
        assert_eq!(tool["annotations"]["readOnlyHint"], reads, "{tool}");
        assert_eq!(tool["annotations"]["openWorldHint"], false, "{tool}");
        assert_eq!(tool["inputSchema"]["additionalProperties"], false, "{tool}");
        let description = tool["description"].as_str().unwrap();
        assert!(!description.contains(['\\', '\n']), "{description:?}");
    }
}

#[tokio::test]
async fn the_lists_of_locations_tags_and_fields_are_answered() {
    let (base, service, _dir) = serve().await;
    let garage = service.create_location(&LocationDraft::new("garage")).await;
    let mut shelf = LocationDraft::new("shelf");
    shelf.parent_id = Some(garage.unwrap().id);
    service.create_location(&shelf).await.unwrap();
    for name in ["b", "a"] {
        service.create_tag(name).await.unwrap();
    }
    define(&service, EntityType::Location, "floor", FieldType::Integer).await;

    let tree = data(&base, "list_locations", json!({})).await;
    let tags = data(&base, "list_tags", json!({"limit": 1, "offset": 1})).await;
    let fields = data(&base, "list_fields", json!({"entity_type": "location"})).await;

    assert_eq!(tree[0]["name"], "garage");
    assert_eq!(tree[0]["children"][0]["name"], "shelf");
    assert_eq!(
        (&tags["items"][0]["name"], &tags["total"]),
        (&json!("b"), &json!(2))
    );
    assert_eq!(fields[0]["key"], "floor");
    assert_eq!(fields[0]["field_type"], "integer");
}

fn names(page: &Value) -> Vec<&str> {
    let items = page["items"].as_array().unwrap();
    items
        .iter()
        .map(|item| item["name"].as_str().unwrap())
        .collect()
}

#[tokio::test]
async fn a_search_takes_words_and_filters_and_leaves_the_long_parts_out() {
    let (base, service, _dir) = serve().await;
    define(&service, EntityType::Item, "color", FieldType::Text).await;
    let room = service.create_location(&LocationDraft::new("room")).await;
    let room = room.unwrap().id;
    let mut box_ = LocationDraft::new("box");
    box_.parent_id = Some(room);
    let box_ = service.create_location(&box_).await.unwrap().id;
    let mut drill = ItemDraft::new("drill");
    drill.location_id = Some(box_);
    drill.description = "cordless".to_owned();
    drill.extra.insert("color".to_owned(), json!("red"));
    define(&service, EntityType::Item, "volts", FieldType::Integer).await;
    drill.extra.insert("volts".to_owned(), json!(18));
    let drill = service.create_item(&drill).await.unwrap().id;
    let tag = service.create_tag("tools").await.unwrap().id;
    service.add_item_tag(drill, tag).await.unwrap();
    service.create_item(&ItemDraft::new("saw")).await.unwrap();
    let mut old = ItemDraft::new("anvil");
    old.archived = true;
    service.create_item(&old).await.unwrap();

    for (arguments, expected) in [
        (json!({}), vec!["saw", "drill"]),
        (json!({"query": "  "}), vec!["saw", "drill"]),
        (json!({"query": "cordl"}), vec!["drill"]),
        (json!({"query": "--"}), vec![]),
        (json!({"query": "drill", "location_id": room.0}), vec![]),
        (json!({"query": "drill", "archived": "only"}), vec![]),
        (json!({"query": "drill", "offset": 1}), vec![]),
        (json!({"location_id": room.0}), vec![]),
        (
            json!({"location_id": room.0, "nested": true}),
            vec!["drill"],
        ),
        (json!({"tag_ids": [tag.0]}), vec!["drill"]),
        (json!({"fields": ["color=red"]}), vec!["drill"]),
        (
            json!({"field_min": ["volts=18"], "field_max": ["volts=18"]}),
            vec!["drill"],
        ),
        (json!({"field_min": ["volts=19"]}), vec![]),
        (json!({"field_max": ["volts=17"]}), vec![]),
        (json!({"name": "DRI"}), vec!["drill"]),
        (
            json!({"quantity_min": 1, "quantity_max": 1}),
            vec!["saw", "drill"],
        ),
        (json!({"quantity_max": 0}), vec![]),
        (json!({"quantity_min": 2}), vec![]),
        (
            json!({"created_from": "2000-01-01T00:00:00Z", "updated_from": "2000-01-01T00:00:00Z"}),
            vec!["saw", "drill"],
        ),
        (json!({"created_from": "2100-01-01T00:00:00Z"}), vec![]),
        (json!({"updated_from": "2100-01-01T00:00:00Z"}), vec![]),
        (json!({"created_before": "2000-01-01T00:00:00Z"}), vec![]),
        (json!({"updated_before": "2000-01-01T00:00:00Z"}), vec![]),
        (json!({"archived": "only"}), vec!["anvil"]),
        (
            json!({"archived": "include"}),
            vec!["anvil", "saw", "drill"],
        ),
    ] {
        let page = data(&base, "search_items", arguments.clone()).await;
        assert_eq!(names(&page), expected, "{arguments}");
    }
    let second = data(&base, "search_items", json!({"limit": 1, "offset": 1})).await;
    assert_eq!(
        (names(&second), &second["total"]),
        (vec!["drill"], &json!(2))
    );
    let found = data(&base, "search_items", json!({"query": "drill"})).await;
    assert_eq!(
        found["items"][0],
        json!({"id": drill.0, "name": "drill", "quantity": 1, "location_id": box_.0,
            "archived": false})
    );
}

#[tokio::test]
async fn a_filter_the_api_refuses_is_refused_as_a_tool_error() {
    let (base, _service, _dir) = serve().await;

    for arguments in [
        json!({"nested": true}),
        json!({"fields": ["color"]}),
        json!({"field_min": ["volts"]}),
        json!({"field_max": ["volts=1"]}),
        json!({"quantity_min": -1}),
        json!({"created_from": "now"}),
        json!({"archived": "yes"}),
    ] {
        let code = refusal(&base, "search_items", arguments.clone()).await;
        assert_eq!(code, "validation", "{arguments}");
    }
}

#[tokio::test]
async fn an_item_and_a_location_say_where_they_are_and_what_belongs_to_them() {
    let (base, service, _dir) = serve().await;
    let garage = service.create_location(&LocationDraft::new("garage")).await;
    let mut shelf = LocationDraft::new("shelf");
    shelf.parent_id = Some(garage.unwrap().id);
    shelf.description = "left wall".to_owned();
    let shelf = service.create_location(&shelf).await.unwrap().id;
    let mut drill = ItemDraft::new("drill");
    drill.location_id = Some(shelf);
    drill.description = "18 V".to_owned();
    let drill = service.create_item(&drill).await.unwrap().id;
    let tag = service.create_tag("tools").await.unwrap().id;
    service.add_item_tag(drill, tag).await.unwrap();
    for (target, name) in [
        (AttachmentTarget::Item(drill), "manual.pdf"),
        (AttachmentTarget::Location(shelf), "photo.jpg"),
    ] {
        let bytes = name.as_bytes().to_vec();
        service
            .attach(target, name, "text/plain", bytes)
            .await
            .unwrap();
    }

    let item = data(&base, "get_item", json!({"id": drill.0})).await;
    let location = data(&base, "get_location", json!({"id": shelf.0})).await;

    assert_eq!(item["description"], "18 V");
    assert_eq!(item["location_path"], json!(["garage", "shelf"]));
    assert_eq!(item["tags"], json!([{"id": tag.0, "name": "tools"}]));
    assert_eq!(item["files"], json!(["manual.pdf"]));
    assert_eq!(location["description"], "left wall");
    assert_eq!(location["path"], json!(["garage", "shelf"]));
    assert_eq!(location["files"], json!(["photo.jpg"]));
}

#[tokio::test]
async fn a_record_that_does_not_exist_is_not_found() {
    let (base, _service, _dir) = serve().await;

    for tool in ["get_item", "get_location"] {
        assert_eq!(refusal(&base, tool, json!({"id": 7})).await, "not_found");
    }
}

#[tokio::test]
async fn arguments_a_tool_does_not_take_are_refused_as_a_tool_error() {
    let (base, _service, _dir) = serve().await;

    for (tool, arguments) in [
        ("list_locations", json!({"depth": 1})),
        ("list_tags", json!({"limit": "ten"})),
        ("list_fields", json!({})),
        ("list_tags", json!({"limit": 0})),
    ] {
        assert_eq!(
            refusal(&base, tool, arguments).await,
            "validation",
            "{tool}"
        );
    }
}

#[tokio::test]
async fn hidden_characters_are_escaped_in_answers_and_errors() {
    let (base, service, _dir) = serve().await;
    service.create_tag("bell\u{7}\u{202e}").await.unwrap();

    let (_, answer) = call(&base, "list_tags", json!({})).await;
    let (failed, error) = call(&base, "list_tags", json!({"\u{202e}\u{e0041}": 1})).await;

    assert!(failed);
    for text in [&answer, &error] {
        assert!(
            !text.contains(['\u{7}', '\u{202e}', '\u{e0041}']),
            "{text:?}"
        );
        assert!(text.contains("\\u202e"), "{text}");
    }
}

#[tokio::test]
async fn an_unknown_tool_is_an_error_of_the_protocol() {
    let (base, _service, _dir) = serve().await;

    let answer = ask(&base, "tools/call", json!({"name": "delete_item"})).await;

    assert_eq!(answer["error"]["code"], -32602, "{answer}");
}

#[tokio::test]
async fn a_key_revoked_while_the_body_is_held_back_gets_no_data() {
    let (base, service, _dir) = serve().await;
    service.create_tag("secret").await.unwrap();

    let call = json!({"name": "list_tags", "arguments": {}});
    for (method, params, expected) in [
        ("tools/call", call, "isError"),
        ("tools/list", json!({}), "error"),
    ] {
        let token = key(&service, Scope::Read).await;
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        let headers = format!(
            "Authorization: Bearer {token}\r\nContent-Type: application/json\r\n\
             Accept: application/json, text/event-stream\r\nConnection: close\r\n"
        );
        let held = HeldRequest::open(&base, "POST", "mcp", &headers, &body.to_string()).await;
        for revoked in service.list_api_keys().await.unwrap() {
            if revoked.name == "read" {
                service.revoke_api_key(revoked.id).await.unwrap();
            }
        }

        let answer = held.send_body_for_answer().await;

        assert!(answer.contains(expected), "{answer}");
        assert!(answer.contains("unauthenticated"), "{answer}");
        assert!(
            !answer.contains("secret") && !answer.contains("list_fields"),
            "{answer}"
        );
    }
}

#[tokio::test]
async fn a_session_beside_a_wrong_key_opens_no_tool() {
    let (base, service, _dir) = serve().await;
    service.set_first_password(common::PASSWORD).await.unwrap();
    let session = service.start_session().await.unwrap();

    let response = request(&Client::new(), &base, "tools/list", json!({}))
        .bearer_auth("pinv_wrong")
        .header("Cookie", format!("pinv_session={session}"))
        .send()
        .await
        .unwrap();

    assert_eq!(response.status(), 401);
}

#[tokio::test]
async fn an_item_is_added_and_edited_as_a_merge_patch() {
    let (base, service, _dir) = serve().await;
    define(&service, EntityType::Item, "color", FieldType::Text).await;
    define(&service, EntityType::Item, "size", FieldType::Text).await;
    let shelf = service.create_location(&LocationDraft::new("shelf")).await;
    let shelf = shelf.unwrap().id;

    let added = data(
        &base,
        "add_item",
        json!({"name": "drill", "location_id": shelf.0,
            "extra": {"color": "red", "size": "big"}}),
    )
    .await;
    let stored = data(
        &base,
        "add_item",
        json!({"name": "bits", "description": "for wood", "quantity": 4, "archived": true}),
    )
    .await;
    assert_eq!(stored["description"], "for wood");
    assert_eq!(
        (&stored["quantity"], &stored["archived"]),
        (&json!(4), &json!(true))
    );
    assert_eq!(
        (&added["quantity"], &added["location_id"]),
        (&json!(1), &json!(shelf.0))
    );
    let id = added["id"].as_i64().unwrap();

    let answer = ask(&base, "tools/list", json!({})).await;
    let tools = answer["result"]["tools"].as_array().unwrap();
    let edit = tools
        .iter()
        .find(|tool| tool["name"] == "edit_item")
        .unwrap();
    let location = &edit["inputSchema"]["properties"]["location_id"];
    assert_eq!(location["type"], json!(["integer", "null"]), "{edit}");
    let name = &edit["inputSchema"]["properties"]["name"];
    assert_eq!(name, &json!({"type": "string"}), "{edit}");

    let edited = data(
        &base,
        "edit_item",
        json!({"id": id, "description": "18 V", "quantity": 3, "location_id": null,
            "extra": {"color": null}, "archived": true}),
    )
    .await;

    assert_eq!(edited["name"], "drill");
    assert_eq!(edited["description"], "18 V");
    assert_eq!(
        (&edited["quantity"], &edited["location_id"]),
        (&json!(3), &json!(null))
    );
    assert_eq!(edited["extra"], json!({"size": "big"}));
    assert_eq!(edited["archived"], true);
    let kept = data(&base, "edit_item", json!({"id": id, "name": "saw"})).await;
    assert_eq!(kept["quantity"], 3);
}

#[tokio::test]
async fn a_new_item_takes_no_null_for_its_quantity() {
    let (base, _service, _dir) = serve().await;

    let arguments = json!({"name": "drill", "quantity": null});

    assert_eq!(refusal(&base, "add_item", arguments).await, "validation");
}

#[tokio::test]
async fn an_item_change_the_api_refuses_changes_nothing() {
    let (base, service, _dir) = serve().await;
    let id = service
        .create_item(&ItemDraft::new("drill"))
        .await
        .unwrap()
        .id
        .0;

    for (arguments, expected) in [
        (json!({"id": id, "name": null}), "validation"),
        (json!({"id": id, "quantity": null}), "validation"),
        (json!({"id": id, "extra": null}), "validation"),
        (json!({"id": id, "quantity": -1}), "validation"),
        (json!({"id": id, "name": " "}), "validation"),
        (json!({"id": id, "delta": 1}), "validation"),
        (
            json!({"id": id, "name": "saw", "location_id": 99}),
            "not_found",
        ),
        (json!({"id": 99, "name": "saw"}), "not_found"),
    ] {
        let code = refusal(&base, "edit_item", arguments.clone()).await;
        assert_eq!(code, expected, "{arguments}");
    }
    let item = data(&base, "get_item", json!({"id": id})).await;
    assert_eq!(item["name"], "drill");
}

#[tokio::test]
async fn a_location_is_added_and_edited_as_a_merge_patch() {
    let (base, service, _dir) = serve().await;
    define(&service, EntityType::Location, "floor", FieldType::Integer).await;
    let house = data(&base, "add_location", json!({"name": "house"})).await;
    let house = house["id"].as_i64().unwrap();

    let room = data(
        &base,
        "add_location",
        json!({"name": "room", "parent_id": house, "description": "damp", "extra": {"floor": 2}}),
    )
    .await;
    let id = room["id"].as_i64().unwrap();
    let edited = data(
        &base,
        "edit_location",
        json!({"id": id, "parent_id": null, "description": "dry", "extra": {"floor": null}}),
    )
    .await;

    assert_eq!(room["parent_id"], house);
    assert_eq!(room["description"], "damp");
    assert_eq!(room["extra"], json!({"floor": 2}));
    assert_eq!(
        (&edited["name"], &edited["parent_id"]),
        (&json!("room"), &json!(null))
    );
    assert_eq!(edited["description"], "dry");
    assert_eq!(edited["extra"], json!({}));
    let moved = json!({"id": id, "name": "loft", "parent_id": house});
    let moved = data(&base, "edit_location", moved).await;
    assert_eq!(
        (&moved["name"], &moved["parent_id"], &moved["description"]),
        (&json!("loft"), &json!(house), &json!("dry"))
    );
    for member in ["name", "description", "extra"] {
        let code = refusal(&base, "edit_location", json!({"id": id, member: null})).await;
        assert_eq!(code, "validation", "{member}");
    }
}

#[tokio::test]
async fn a_location_cannot_be_moved_into_itself() {
    let (base, service, _dir) = serve().await;
    let id = service.create_location(&LocationDraft::new("house")).await;
    let id = id.unwrap().id.0;

    let code = refusal(&base, "edit_location", json!({"id": id, "parent_id": id})).await;

    assert_eq!(code, "cycle");
    let location = data(&base, "get_location", json!({"id": id})).await;
    assert_eq!(location["parent_id"], json!(null));
}

#[tokio::test]
async fn a_tag_is_added_once() {
    let (base, _service, _dir) = serve().await;

    let added = data(&base, "add_tag", json!({"name": "Tools"})).await;
    let again = refusal(&base, "add_tag", json!({"name": "tools"})).await;

    assert_eq!(added["name"], "Tools");
    assert_eq!(again, "conflict");
}

#[tokio::test]
async fn the_tags_of_an_item_are_changed_all_or_none() {
    let (base, service, _dir) = serve().await;
    let item = service
        .create_item(&ItemDraft::new("drill"))
        .await
        .unwrap()
        .id;
    let old = service.create_tag("old").await.unwrap().id;
    let new = service.create_tag("new").await.unwrap().id;
    service.add_item_tag(item, old).await.unwrap();
    let edit = |add: Value, remove: Value| json!({"item_id": item.0, "add": add, "remove": remove});

    for (arguments, expected) in [
        (edit(json!([new.0, 99]), json!([old.0])), "not_found"),
        (edit(json!([new.0]), json!([old.0, 99])), "not_found"),
        (edit(json!([new.0]), json!([new.0])), "validation"),
        (edit(json!(vec![new.0; 101]), json!([])), "validation"),
        (edit(json!([]), json!(vec![old.0; 101])), "validation"),
    ] {
        let code = refusal(&base, "edit_item_tags", arguments.clone()).await;
        assert_eq!(code, expected, "{arguments}");
    }
    let kept = data(&base, "get_item", json!({"id": item.0})).await;
    assert_eq!(kept["tags"], json!([{"id": old.0, "name": "old"}]));

    let changed = edit(json!([new.0]), json!([old.0]));
    let tags = data(&base, "edit_item_tags", changed).await;

    assert_eq!(tags, json!([{"id": new.0, "name": "new"}]));
    let only_add = json!({"item_id": item.0, "add": [old.0]});
    let both = data(&base, "edit_item_tags", only_add).await;
    assert_eq!(both.as_array().unwrap().len(), 2);
    let only_remove = json!({"item_id": item.0, "remove": [old.0, new.0]});
    let none = data(&base, "edit_item_tags", only_remove).await;
    assert_eq!(none, json!([]));
}

#[tokio::test]
async fn comments_are_added_listed_and_edited_through_mcp() {
    let (base, service, _dir) = serve().await;
    let item = service
        .create_item(&ItemDraft::new("drill"))
        .await
        .unwrap()
        .id;
    let shelf = service
        .create_location(&LocationDraft::new("shelf"))
        .await
        .unwrap()
        .id;

    let added = data(
        &base,
        "add_comment",
        json!({"entity_type": "item", "entity_id": item.0, "body": "Replaced chuck"}),
    )
    .await;
    let loc_added = data(
        &base,
        "add_comment",
        json!({"entity_type": "location", "entity_id": shelf.0, "body": "Upper rack"}),
    )
    .await;
    assert_eq!(added["body"], "Replaced chuck");
    assert_eq!(loc_added["entity_type"], "location");

    let item_comments = data(
        &base,
        "list_comments",
        json!({"entity_type": "item", "entity_id": item.0}),
    )
    .await;
    assert_eq!(item_comments["total"], 1);
    assert_eq!(item_comments["items"][0]["body"], "Replaced chuck");

    let edited = data(
        &base,
        "edit_comment",
        json!({"id": added["id"], "body": "Replaced chuck and brushes"}),
    )
    .await;
    assert_eq!(edited["body"], "Replaced chuck and brushes");

    assert_eq!(
        refusal(
            &base,
            "add_comment",
            json!({"entity_type": "item", "entity_id": 99, "body": "x"}),
        )
        .await,
        "not_found"
    );
    assert_eq!(
        refusal(
            &base,
            "edit_comment",
            json!({"id": added["id"], "body": "  "}),
        )
        .await,
        "validation"
    );
}

#[tokio::test]
async fn a_comment_added_through_mcp_is_by_the_keys_owner() {
    let (base, service, dir) = serve().await;
    let url = format!("sqlite://{}", dir.path().join("inventory.db").display());
    let pool = db::connect_sqlite(&url).await.unwrap();
    sqlx::query("INSERT INTO users (id, name, name_key) VALUES (1, 'Ann', 'ann')")
        .execute(&pool)
        .await
        .unwrap();
    let anns_key = key(&service, Scope::Write).await;
    sqlx::query("UPDATE api_keys SET user_id = 1 WHERE name = 'write'")
        .execute(&pool)
        .await
        .unwrap();
    let item = service.create_item(&ItemDraft::new("drill")).await.unwrap();
    let arguments = json!({"entity_type": "item", "entity_id": item.id.0, "body": "Oiled"});

    let call = Some(("add_comment", arguments));
    let answer = ask_current(&base, &anns_key, "tools/call", call).await;

    let (failed, text) = outcome(&answer);
    assert!(!failed, "{text}");
    let added: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(
        added["author"],
        json!({"id": 1, "name": "Ann", "removed": false})
    );
}
