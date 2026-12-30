---
status: building
verified: 2026-12-30
governs:
  - pictures/**
  - crates/core/src/picture.rs
  - crates/server/src/api/pictures.rs
  - crates/server/tests/pictures.rs
  - crates/cli/src/pictures.rs
  - crates/server/migrations/0008_item_pictures.sql
  - crates/server/migrations/0009_item_picture_attachments.sql
  - web/src/pictures/**
  - web/src/items/item-picture.ts
  - web/src/items/PictureRetry.tsx
  - web/src/items/ItemThumbnail.tsx
  - web/src/items/ItemGallery.tsx
  - web/src/pages/ItemPage.tsx
  - web/src/pages/ItemFormPage.tsx
---

# Picture library — Design

## Goal

An item without a photo can still be recognised at a glance. When adding or editing an item, one
uploads a picture of one's own or chooses a built-in one.

## Behaviour

- **One word**: the app calls both kinds a picture. "Drawing" is the library's own term, in this
  document and in the code.
- **On the item form**: **Picture** previews what will be shown, takes an upload by click or drag
  and drop, and offers the built-in pictures in a search with categories. Those that match the
  item's name are shown first; none is chosen for you. The last choice wins. An earlier upload stays
  among the item's files, which is where uploads are removed.
- **An upload** is sent once the item is saved, and then set as its picture. If either step fails,
  the item is kept, and its page says so and takes the image again.
- **What is shown**, in the list, the gallery and on the item's page: the drawing chosen for the
  item if it has one, else the photo chosen for it, else its oldest photo, else one suggested by
  its name, else what is there today: a placeholder in the list and gallery, and no picture on the
  item's page. A drawing does not open a larger view.
- **A suggested drawing** is only shown, never saved, so it follows a new name and also covers
  items added without the web app. It is the longest library name whose words are all in the item's
  name, its last word included: a "Battery charger" is not taken for a battery. It can guess
  wrong, and choosing a drawing replaces it; there is no way to ask for none.
- **Without the web app**: `pinv pictures [words]` finds ids, `--picture <id>` sets one when an
  item is added or edited, and `--no-picture` removes it on edit. `pinv` refuses an id that is not
  in the server's library.
- Locations have no drawings.

## The library

- Names and drawings are separate, both in `pictures/`: a few thousand names of physical household
  things, and a few hundred drawings that they share, such as one hammer for mallets and sledge
  hammers. A name gets a drawing of its own where the shared one would mislead.
- The names start from [Shopify's product taxonomy](https://github.com/Shopify/product-taxonomy),
  cut down to things people keep at home. Its MIT license notice goes in `about.hbs`, so that each
  time `THIRD-PARTY-LICENSES.txt` is written again, the notice is in it.
- A drawing has no background. In dark mode the app puts a grey tile behind it, since dark parts
  such as cables would vanish; in light mode it needs none.
- The drawings are drawn for this project. `pictures/AGENTS.md` sets the style, so that any person
  or agent can add one.
- The index is compiled into the server, with or without `embed-web`, and served by
  `GET /api/v1/pictures` (read access). The picker and `pinv pictures` both use it, so they list
  the same names.
- The drawings ship inside the web app: no request leaves the server, and it works offline. They
  are separate files, not part of the app's JavaScript.
- A test holds each file to the frame, the elements and their attributes, the colours and the size
  in the style guide. It also checks that every name's drawing exists, that every file is used by
  the name with its id, and that the index has unique, well-formed ids in order and only the
  guide's categories.

## Data

- `items.picture`: a name's id or `null`, set through the item requests; `null` in a `PATCH` clears
  it. Storing the name, not the drawing, lets a drawing added later for that name reach existing
  items.
- `items.picture_attachment_id`: the uploaded photo chosen instead. Setting one of the two clears
  the other.
- The server checks the id's form (lower case, digits and hyphens, at most 64), not that the name
  exists. An unknown id is treated as none, so an archive from a newer version with more names still
  shows its items.
- The archive gets a new format version, and the CSV export a column.

## Alternatives

| Option | Why not |
| --- | --- |
| Upload the chosen drawing as an attachment | No schema change, but it fills the file list, a later photo would not replace it, and a redrawn picture would not reach existing items |
| A custom field | Custom fields belong to the user |
| One drawing for every name | Thousands to draw and check, and many variants look alike when small |
| Writing the list of names from nothing | Shopify's open list already covers the kinds of things |
| An existing icon set | The ones tried are mostly symbols, emoji and arrows, and have gaps among household tools |
| Product photos from an online database | Sends requests out of the server, and licenses that require attribution on each photo |

## Delivery

1. This design and the style guide.
2. The field, API, `pinv`, export, and the picker, with a first set of names and drawings.
3. The rest of the names and drawings, in batches by category.
