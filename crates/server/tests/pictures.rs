//! The files of the picture library are held to the style guide, `pictures/AGENTS.md`, and the
//! index that names them is served.

mod common;

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use common::serve;
use prince_inventory_core::Picture;
use roxmltree::{Document, Node};
use serde_json::Value;

const MAX_DRAWING_BYTES: usize = 2 * 1024;
const OUTLINE: &str = "#16161d";
const SHAPES: [&str; 4] = ["rect", "path", "circle", "ellipse"];
const SHAPE_ATTRIBUTES: [&str; 11] = [
    "d", "x", "y", "width", "height", "rx", "ry", "cx", "cy", "r", "fill",
];

fn library() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../pictures")
}

fn index() -> Vec<Picture> {
    let index = fs::read_to_string(library().join("index.json")).unwrap();
    serde_json::from_str(&index).unwrap()
}

/// The part of the style guide from `start` to the next `end`.
fn guide_part(start: &str, end: &str) -> String {
    let guide = fs::read_to_string(library().join("AGENTS.md")).unwrap();
    let (_, rest) = guide.split_once(start).expect(start);
    rest.split_once(end).expect(end).0.to_owned()
}

/// The colours of the guide's table.
fn palette() -> BTreeSet<String> {
    let table = guide_part("## Colours", "## The index");
    let quoted = table.split('`').skip(1).step_by(2);
    quoted.map(str::to_owned).collect()
}

fn categories() -> BTreeSet<String> {
    let list = guide_part("category is one of:", ". Add");
    let list = list.split_whitespace().collect::<Vec<_>>().join(" ");
    list.split(", ").map(str::to_owned).collect()
}

fn attributes<'a>(node: Node<'a, '_>) -> Vec<(&'a str, &'a str)> {
    let mut attributes: Vec<_> = node
        .attributes()
        .map(|attribute| {
            assert_eq!(attribute.namespace(), None, "{}", attribute.name());
            (attribute.name(), attribute.value())
        })
        .collect();
    attributes.sort_unstable();
    attributes
}

/// The child elements, refusing anything else but space between them.
fn elements<'a, 'input>(node: Node<'a, 'input>) -> Vec<Node<'a, 'input>> {
    node.children()
        .filter(|child| {
            let space = child.is_text() && child.text().unwrap_or_default().trim().is_empty();
            assert!(space || child.is_element(), "{child:?}");
            child.is_element()
        })
        .collect()
}

fn name<'a>(node: Node<'a, '_>) -> &'a str {
    assert_eq!(
        node.tag_name().namespace(),
        Some("http://www.w3.org/2000/svg")
    );
    node.tag_name().name()
}

/// `translate(x y)`, then `rotate(angle 64 64)`, each of them optional.
fn is_frame_transform(transform: &str) -> bool {
    let mut rest = transform;
    if let Some((offset, after)) = rest
        .strip_prefix("translate(")
        .and_then(|rest| rest.split_once(')'))
    {
        let offset: Vec<_> = offset.split(' ').map(str::parse::<f64>).collect();
        if offset.len() != 2 || offset.iter().any(Result::is_err) {
            return false;
        }
        rest = after.trim_start();
    }
    if rest.is_empty() {
        return true;
    }
    rest.strip_prefix("rotate(")
        .and_then(|rest| rest.strip_suffix(" 64 64)"))
        .and_then(|angle| angle.parse::<i32>().ok())
        .is_some_and(|angle| (35..=45).contains(&angle.abs()))
}

fn assert_shapes(group: Node, palette: &BTreeSet<String>, file: &str) {
    for shape in elements(group) {
        if name(shape) == "g" {
            assert_eq!(attributes(shape), [], "{file}");
            assert_shapes(shape, palette, file);
            continue;
        }
        assert!(SHAPES.contains(&name(shape)), "{file}: {}", name(shape));
        assert!(elements(shape).is_empty(), "{file}");
        for (attribute, _) in attributes(shape) {
            assert!(SHAPE_ATTRIBUTES.contains(&attribute), "{file}: {attribute}");
        }
        // Without one a shape is black, which is no colour of the guide.
        let fill = shape.attribute("fill").unwrap_or_default();
        assert!(fill == "none" || palette.contains(fill), "{file}: {fill}");
    }
}

fn assert_follows_the_guide(svg: &str, palette: &BTreeSet<String>, file: &str) {
    assert!(
        svg.len() <= MAX_DRAWING_BYTES,
        "{file}: {} bytes",
        svg.len()
    );
    let document = Document::parse(svg).unwrap_or_else(|error| panic!("{file}: {error}"));
    assert_eq!(document.root().children().count(), 1, "{file}");
    let root = document.root_element();
    assert_eq!(name(root), "svg", "{file}");
    assert_eq!(attributes(root), [("viewBox", "0 0 128 128")], "{file}");

    let [outline] = elements(root)[..] else {
        panic!("{file}: the frame has one group");
    };
    assert_eq!(name(outline), "g", "{file}");
    assert_eq!(
        attributes(outline),
        [
            ("stroke", OUTLINE),
            ("stroke-linecap", "round"),
            ("stroke-linejoin", "round"),
            ("stroke-width", "3"),
        ],
        "{file}"
    );

    let [shapes] = elements(outline)[..] else {
        panic!("{file}: the outline group has one group");
    };
    assert_eq!(name(shapes), "g", "{file}");
    match attributes(shapes)[..] {
        [] => {}
        [("transform", transform)] => {
            assert!(is_frame_transform(transform), "{file}: {transform}");
        }
        ref other => panic!("{file}: {other:?}"),
    }
    assert_shapes(shapes, palette, file);
}

#[test]
fn every_drawing_follows_the_style_guide_and_is_used_by_its_name() {
    let palette = palette();
    let own_drawings: BTreeSet<String> = index()
        .into_iter()
        .filter(|picture| picture.drawing.is_none())
        .map(|picture| format!("{}.svg", picture.id.as_str()))
        .collect();

    let mut files = BTreeSet::new();
    for entry in fs::read_dir(library().join("drawings")).unwrap() {
        let entry = entry.unwrap();
        let file = entry.file_name().into_string().unwrap();
        let svg = fs::read_to_string(entry.path()).unwrap();
        assert_follows_the_guide(&svg, &palette, &file);
        files.insert(file);
    }

    assert_eq!(files, own_drawings);
}

#[test]
fn the_index_has_ordered_ids_known_categories_and_drawings_that_exist() {
    let index = index();
    let categories = categories();

    assert!(index.is_sorted_by(|a, b| a.id < b.id));
    for picture in &index {
        let id = picture.id.as_str();
        assert!(!picture.name.trim().is_empty(), "{id}");
        assert!(categories.contains(&picture.category), "{id}");
        for word in &picture.words {
            assert_eq!(*word, word.to_lowercase(), "{id}");
        }
        if let Some(drawing) = &picture.drawing {
            assert_ne!(drawing, &picture.id, "{id}");
            let file = format!("drawings/{}.svg", drawing.as_str());
            assert!(library().join(file).is_file(), "{id}");
        }
    }
    // A misspelt member would be skipped on reading and still be served.
    let text = fs::read_to_string(library().join("index.json")).unwrap();
    let written: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(serde_json::to_value(&index).unwrap(), written);
}

#[tokio::test]
async fn the_index_is_served() {
    let (base, _service, _dir) = serve().await;

    let answer = common::http()
        .get(format!("{base}/pictures"))
        .send()
        .await
        .unwrap();

    assert_eq!(answer.status(), 200);
    assert_eq!(answer.headers()["content-type"], "application/json");
    assert_eq!(answer.json::<Vec<Picture>>().await.unwrap(), index());
}
