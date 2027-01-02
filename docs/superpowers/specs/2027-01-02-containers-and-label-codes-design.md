---
status: building
governs:
  - crates/core/src/**
  - crates/server/migrations/**
  - crates/server/src/db.rs
  - crates/server/src/token.rs
  - crates/server/src/api/**
  - crates/server/src/service/**
  - crates/cli/src/**
  - web/src/demo/**
  - web/src/items/**
  - web/src/locations/**
  - web/src/pages/**
verified: 2027-01-02
---
# Containers and label codes

## Intent

A toolbox or a camping box is both a thing and a place. Today it has to be one or the other: a location cannot be tagged, archived, labelled or found by search, and an item cannot hold anything. Printed labels hold the item's ID on whatever address the browser had, which a restore or a new address can break.

Both are expensive to change once there is data and printed labels, so they are settled before 1.0.

## Goals

- One kind of record, the item, which can hold other items.
- Labels that still open the right record after a restore or a renumbering.
- Every existing database and every archive since 0.1.0 carries over without loss.

## Non-goals

- Stock of one record in several places, and quantities that are not whole. A record is in at most one place: either change would reach every client, and a household rarely needs it. A unit for quantities can be added later without breaking anything.
- User-defined record types, and fields that apply to some records only.
- Change history (#205) and a trash (#212): each gets its own design, after this and before 1.0.

## Approaches

1. **One table, and a record is marked as a container** (chosen). Empty rooms and boxes stay choosable, and the tree and the pickers list only containers.
2. **One table, a container being whatever holds something.** No mark to set, but an empty shelf leaves the tree, and every picker has to offer every record.
3. **One table with user-defined types**, as [Homebox did](https://blog.homebox.software/the-entity-merge-is-merged/). It allows more, such as fields per type, which nothing here asks for.
4. **Two tables with a link between an item and a location.** No API break, but two records for one box, to be kept in step.

Merging was decided by Prince on 2027-01-02.

## Records

`items` takes over what `locations` holds.

- `parent_id` replaces `location_id`: the record it is in, or none.
- `container`: whether it can hold records. Only a container can be a parent, and one that holds something stays a container.
- A container's quantity is 1, and `adjust` refuses it. What three identical boxes hold could not be told apart.
- Containers nest at most 32 deep, without cycles. A record that is not a container has at most 32 above it, as an item in the deepest location does now, and cannot be made a container there.
- An unarchived record is never inside an archived container, so nothing is left where the tree does not show it. Archiving a container with unarchived records in it, creating or moving one into an archived container, by `reassign_to` and a Homebox import too, and unarchiving one inside it are all refused, and a restore holds records to the same rule. The sidebar tree and the pickers leave archived containers out.
- The list starts with the record added last, by `created_at` and then ID, so that upgraded locations, which get the highest IDs, do not head it.
- Deleting keeps the three modes: `refuse_if_not_empty`, `reassign_to` a container outside the deleted one, and `unlink`, which now moves everything in it up one level.
- The list and search show every record, containers included, with a filter for containers or not.
- Every record has tags, a quantity, a picture from the library, a label and a place in search. Labels for containers, rooms included, were decided by Prince on 2027-01-02, replacing the choice of no labels for locations.

## Fields

Item and location fields become one set, and every record's form shows all of them.

- A location field with the key of an item field is merged into it when type, unit, choices and whether several are taken all match. The item field keeps its name, default and order.
- When it shares an item field's key and those do not match, its key gets `_location`, and a number when that is taken too.
- Keys are taken by `sort_order` and then key, a new one is unlike every item and location key, and the old key is cut short where the new one would be too long. An upgrade and a restore of an older archive therefore name them alike.
- Location fields go after the item fields, and the limit becomes 200.
- A record's `extra` may be 128 KiB, twice as now, so that a renamed key cannot push a record over the limit and out of reach of a backup.

## Upgrade

- Items keep their IDs. A location's new ID is its old one plus the last item ID given out, and the item sequence moves to the sum of the two last IDs, which an older archive is also held to the restore limit on.
- `parent_id`, attachments and comments follow the new IDs. Attachments and comments then belong to an item by a foreign key, and `entity_type` goes.
- Bookmarks of `/locations/{id}` and `location={id}` stop working. That is accepted before 1.0.
- The existing copy before an upgrade is the way back.

## Archives

The archive becomes version 6, with no `locations`, and with each item's `code`.

- Versions 1 to 5 restore by the rules above, so a restored old archive has the IDs an upgraded database has.
- Their items have no codes, so new ones are made, and restoring the same archive twice does not compare them.

## API and clients

- `/api/v1/items` is the only record endpoint. `/locations` goes, and `GET items/tree` lists the containers, the archived ones only with `archived=include`, for naming where an archived record is.
- `GET items/by-code/{code}` (`read`) answers with the record of a label code.
- `GET auth/session` gives `public_url`, the origin of the first `--public-url`, to a signed-in session only.
- `location=` becomes `parent=`, still with `nested`, and `container=true|false` is added.
- The filter buttons gain `container` and keep the key `location`, and at most 208 are pinned.
- Fields, attachments and comments lose the entity type.
- `pinv location` goes: `item add` takes `--container`, `item edit` also `--no-container`, `item delete` takes `--unlink` and `--move-contents-to`, `item move` moves anything, `item list` and `item search` take `--parent`, `--container` and `--no-container`, and `item tree` lists the containers.
- The MCP tools for locations go, except that `list_containers` replaces `list_locations`.
- The web app keeps the word **Location** for where a record is. A container's page is the item page with what it holds.
- A Homebox import makes its locations containers, and CSV export gains a `container` column.

## Label codes

- Each item has a `code`: 10 characters of lower-case Crockford base32 from a secure random source, unique, never changed and not writable.
- A label holds `<public URL>/l/<code>`, with the first `--public-url`. Without one it holds the browser's address, with a warning.
- `/l/<code>` opens the record, after signing in where that is needed. An unknown code says so.
- A restore of a backup older than a label therefore shows "not found", where it could open another item before. This replaces that accepted risk.
- `/items/{id}` keeps working.

## Left to the builder

The SQL of the migration, the names in `crates/core`, and how the work is split into pull requests, as long as no release ships part of it.
