# Changelog

What changes for those who use PrinceInventory. Versions before 0.3.0 are on the [releases page](https://github.com/princelundgren/prince-inventory/releases).

## Unreleased

- Every item has a label code of 10 characters, which never changes. The API, `pinv` with `--json` and the MCP `get_item` tool show it as `code`. An upgrade gives one to every item.
- Printed labels hold the first public URL and the item's code, and open the item at `/l/<code>`. After a restore of a backup older than a label, it says "Not found" where it could open another item. Without a public URL labels hold the browser's address, with a warning. Labels printed earlier keep working as before.
- The API can open an item by its code, with `GET /api/v1/items/by-code/{code}`, and tells a signed-in browser the first public URL.
- Backups are of format version 6, which older versions cannot restore. Backups made by earlier versions still restore, and their items get new codes.
- An item's location is now its parent, which breaks scripts and clients: the API and `--json` say `parent_id` instead of `location_id`, the item filter is `parent=` instead of `location=`, the MCP tools take `parent_id`, and `pinv` takes `--parent` and `--parent-id` for items. Saved web addresses with `location=` stop working: the list says it cannot be shown, and the location has to be chosen again.
- **API keys** has a new layout: your keys first, then the command line, AI apps and the API, each with this server's address to copy and a link to its instructions on princeworks.app.
- The live demo shows the latest release, no longer work that is not released yet.

## v0.12.0

Date fields can default to today, plain text files open in the browser, and the galleries and account menu change. The database layout is as in v0.11.0, but a date field that defaults to today limits what an older server can do with it, as described below.

- A plain text file opens in the browser with **Open**, instead of only downloading.
- The picture on an item's or a location's page has arrows on hover that step through its files, and a magnifying glass that shows it can be opened and zoomed. The arrows and the buttons around the picture stay in place with one file or none, greyed out. A built-in picture opens full screen too, and the hint under an empty gallery is reworded.
- The location's picture under **Where it is** is no longer cropped, and opens full screen.
- A date field can default to today's date instead of a fixed date: **Fill in today's date** in the web app, or `--default-value today` in `pinv`. The web app's forms for new items and locations start with your date; otherwise the server fills in the date in UTC. While a field defaults to today, an older server cannot create a record without a value for that field, or restore a backup holding such a field, and an older `pinv` cannot edit the field unless the same command removes or replaces that default.
- The account menu in the top bar shows your initials only; your name is at the top of the open menu.
- **Settings** in that menu is now **Household settings**, set apart from your own account, since everyone shares it.

## v0.11.0

Search and filters change, in the web app, the API, `pinv` and the MCP server. The database and the backup format are as in v0.10.0.

- The quantity, date added, date updated and date custom field filters have a slider. A date field is now filtered by a range of days instead of a list of its values; `field_min` and `field_max` in the API, and `--field-min` and `--field-max` in `pinv`, take `YYYY-MM-DD`.
- Items can be filtered by name, location, quantity, and the days they were added and updated. Pin any of these as a button from **All filters**.
- The search box filters the list as you type. Tags and field values are chosen with the filter buttons, no longer suggested in the box.
- Every word of a search matches from the start of a word, so `cord dri` finds "Cordless drill"; before, only the last word could be half-typed.
- The API, `pinv` and the MCP server can filter items by name, quantity, and when they were added or changed.

## v0.10.0

The web app changes. The database, the backup format, the API and the commands of `pinv` are as in v0.9.0.

- Every page stands in cards in the middle of the window: the list of items, items, locations, forms, settings and your account, in place of columns at the left of a wider grey area.
- In the live demo, eight more items, among them the electric screwdriver, the bicycle and the camera, and the garage, workbench and camping shelf have several files each: pictures, PDF manuals, receipts and files to open or download.
- Items and locations have the same gallery with or without files: a large preview, which shows the built-in picture or a placeholder while there are no files, and a square **+** button that opens the file picker, in place of the dropzone. Dropping files anywhere on the page, and pasting them, still adds them.
- The pages of items and locations are two cards, one with the gallery and the details and one with the comments: a wider gallery, the description directly under the name, larger quantity buttons, and **Edit** and **Delete** beside each comment's time. Secondary buttons have a border throughout the app.

## v0.9.0

The database changes: an older server does not start with the migrated database. The backup format and the commands of `pinv` are as in v0.8.0, and backups do not keep your choice of filter buttons. The API adds `GET` and `PUT auth/me/filter-buttons`, which read and save that choice.

- In a wide window you choose which filters are buttons above the items: **All filters** lists every filter, each with a pin, and your choice is saved with your account. The page is narrower, and the number of items and the **List** and **Gallery** switch are at the end of the same row.

## v0.8.0

The web app changes. The database, the backup format, the API and the commands of `pinv` are as in v0.7.0.

- In a narrow window, such as a phone's, the row of filter buttons above the items is now one **Filters** button beside the search, which opens all filters in a sheet from the bottom.

## v0.7.0

The web app changes. The database, the backup format, the API and the commands of `pinv` are as in v0.6.0.

- The two icons at the end of the top bar are now one menu under your name, with **Your account**, **Settings** and **Sign out**. Your name, password, codes and passkeys have moved from Settings to **Your account**.
- In the live demo, the cordless drill has five pictures (the drill, its dimensions, where it is kept, what belongs with it and the receipt) and a two-page manual, to show what an item's gallery holds.
- The pages of items and locations show every file in one gallery in place of the photo and the **Files** list: pick a thumbnail to see it, and open, download or delete it under the preview. **All files** lists them with size and date, and **Make cover** sets an item's first picture.
- The pages of items and locations have the gallery on the left and the rest beside it, with a **Where it is** card that shows the location's picture. Its names now lead to the location's page; **Show items** there lists what is in it. **Archive** and **Delete** are in a **⋯** menu, and tags are chips with a **Tag** button to change them.

## v0.6.0

The database and the backup format change (archive version 5): an older server does not start with the migrated database or read v5 backups. Existing v1 to v4 backups continue to restore, their comments without an author.

### Breaking changes

- **The API's `POST auth/setup` requires a `name`**, and `GET auth/session` says who is signed in, as `person`.

### New

- Before an upgrade changes the database, the server copies it beside itself and keeps the last 3 copies, to [go back](https://github.com/princelundgren/prince-inventory/blob/v0.6.0/README.md#go-back-to-an-earlier-version) with. If the copy fails, the server does not start.
- First-run setup asks for your name. An existing password, or one set by `PRINCE_INVENTORY_ADMIN_PASSWORD`, belongs to a person named `admin`, and the upgrade signs nobody out.
- Comments record who wrote them, shown in the web app and `pinv`, and given as `author` in the API and to AI apps. A comment added with an API key is by the key's owner, and existing comments belong to the first person. Exports list the people and keep who wrote each comment; a restore matches people by name and adds the others without a way to sign in.
- Once two or more people can sign in, signing in with a password takes your name too, which the API's `POST auth/login` takes as `name`. `GET auth/session` says when, as `name_needed`.
- Under Settings and Sign-in you change your name and your password, which signs out your other browsers. The API does the same, with `PATCH auth/me` and `POST auth/password`.
- The API lists the people with `GET people` and adds one with `POST people`, which answers with a one-time join link; `POST people/{id}/join-link` replaces one. With its token, `POST auth/join/name` says whom the link is for and `POST auth/join` sets their password and signs them in. At most 20 people can be added. `POST people/{id}/remove` removes another person.
- Under Settings and People you add and remove people. A new person gets a link or its QR code, and chooses their own password on the page it opens.
- `prince-inventory reset-password [name]` resets one person's password, codes and passkeys, brings them back if they were removed, and lists the people. The name may be left out while only one person can sign in.
- `prince-inventory remove-person <name>` removes a person from the server: their ways to sign in and their API keys are deleted, and their name stays on their comments.

## v0.5.0

The database and the backup format change (archive version 4): an older server does not start with the migrated database or read v4 backups, so export before you upgrade. Existing v1, v2 and v3 backups continue to restore.

### Breaking changes

- **Repeated `field` filters for the same key** (`--field` in `pinv`, `field` in the API, `fields` for AI apps) now match items with any of the values. Before, an item needed all of them, which mattered for fields that take several choices. Different keys still all have to match.
- **Choosing several tags in the web app** now shows items that have any of them. Before, an item needed all of them. `pinv` and AI apps still require all of them, as does the API unless `tag_mode=any` is set.

### New

- Items can be filtered by a range of an integer or float custom field, bounds included: `field_min` and `field_max` in the API and for AI apps, and `--field-min` and `--field-max` in `pinv`. In the web app, a number field's filter is a minimum and a maximum, typed or set with a slider, in place of the list of values.
- A printed label is now only the QR code, without the item's name and ID.
- The web app has its own colours, the logo's purple and ink, in light and dark.
- On a phone, signing in and first-run setup use the whole screen, with larger controls and no box around them.
- Items can have a **picture** from a built-in library, set as `picture` through the API or removed with `null`. It is shown while the item has no photo. It is part of archive exports and restores, and the CSV export has a `picture` column. `GET /api/v1/pictures` lists the library's names, `pinv pictures [words]` finds them, and `pinv item add` and `edit` take `--picture <id>` (`edit` also `--no-picture`).
- In the web app, an item form has **Picture**: upload your own, several at once, by click or drag and drop, or choose a built-in one by search or category, with names like the item's first. Drag the pictures or use **Make first** to order them; the first is the one shown. Uploads are sent when the item is saved. Uploaded pictures are removed under the item's files.
- An item's images are its pictures, in an order set with `picture_attachment_ids` through the API: the images named come first, and `[]` clears the order. Reads list them as `image_ids`, and the first is shown. New uploads go last. The order is part of archive exports and restores.
- On the page of an item with several pictures, thumbnails under the photo pick the one shown, and the full-size view steps through them.
- An item with no chosen or uploaded picture shows a built-in one suggested by its name, if the library has a matching one. The suggestion is not saved.
- **Timestamped comments** can be added, edited and deleted on items and locations in the web app (with auto-linked URLs), through the API (`/api/v1/items/{id}/comments`, `/api/v1/locations/{id}/comments`, `/api/v1/comments/{id}`), via `pinv comment`, and via MCP (`list_comments`, `add_comment`, `edit_comment`). Item comments are found by the search, and all comments are part of archive exports and restores.
- **Search results** list items with a match in their name first, then those with a match in a tag or custom field, then the rest.
- The web app can show items as a **List** or a **Gallery** of photos, and remembers the choice in each browser. List rows have a small photo too.
- In narrow windows, as on phones, the List view shows compact rows in place of a table, without the descriptions.
- Each page of the web app has its own browser tab title, such as the item's name.
- On the page of an item or a location, the location tree in the web app opens to that place, marks it and scrolls it into view.
- On wide screens the pages of an item and a location with a photo show it and the description beside the details.
- On both pages the location path is under the title.
- On those pages the file dropzone takes one row, and the comment box is one line until you type in it.
- Delete on those pages looks destructive and stands apart from the other buttons.
- The location path of an item or location is underlined, so that it reads as links.
- With no items yet, the item list and the label page explain what to add and have a **New item** button.
- ⌘K, or Ctrl+K outside macOS, goes to the item search from any page with the top bar, unless you are typing or a dialog or menu is open.
- While the item list, the gallery and the pages of items and locations load, an outline of the page shows in place of a spinner.
- In the item list, a click anywhere on a row but the quantity opens the item.
- **Settings** and **Sign out** are icons in the top bar.
- Photos in the gallery and the photo at the top of the pages of items and locations fade in once loaded, unless your system asks for reduced motion.
- On the pages with a long form, **Save** and **Cancel** stay at the bottom of the window.
- The pages of items and locations show a photo at the top: a location's first, and on an item the first of its pictures. Click it to see the original.
- Most images in file lists load as small thumbnails instead of the full files. AVIF and animated images still load in full.
- Items and locations now include `primary_image_id` (for a location its first inline image attachment; for an item the first of its pictures, else `null`), and `GET /api/v1/attachments/{id}/thumbnail?size=sm|md|lg` serves cached, EXIF-oriented WebP thumbnails with `ETag` revalidation. Images it cannot convert, such as AVIF and animated ones, are sent as the original file.
- The item list has one search bar for words, tags and fields, which suggests values as you type. Buttons below it filter by tag, field and archived items, and show how many items have each value (the five most used first, then A–Z). The API has `tag_mode=any` and `GET /api/v1/tags/counts` for this.
- Text custom fields in item and location forms suggest previously used values via a typeahead (most used first, with multi-line fallback), backed by `GET /api/v1/fields/{entity_type}/{key}/values`.
- Item tags can be set atomically when creating or editing an item via `tag_ids` on `POST /api/v1/items` and `PATCH /api/v1/items/{id}`, in `pinv item add --tag` as a single request, and directly in the web app's item form.
- A static browser demo (`VITE_DEMO=1`, `pnpm --dir web dev:demo`) runs the web app with a 300-item sample household dataset of everyday things, every one with a built-in picture (280 active and 20 archived items, 32 locations up to 4 levels deep, 21 tags, typed custom fields, and 54 comments) in memory without a server, with a **Reset demo** button and automatic GitHub Pages deployment.
- A reproducible sample archive generator (`cargo run -p prince-inventory-server --example sample_archive -- sample-inventory.tar.gz`) builds a valid archive v4 `.tar.gz` of the 300-item sample dataset for importing into any fresh server via `pinv import archive`.
- Files and screenshots can be attached on item and location pages by pasting from the clipboard (`Ctrl+V` / `Cmd+V`), or by dragging and dropping them anywhere beside the sidebar.

## v0.4.0

The database changes: an older server does not start with it, so export before you upgrade. The backup format is the same as in 0.3.1.

### Breaking changes

- **Creating an API key** takes the password: `POST /api/v1/api-keys` needs `password` beside `name` and `scope`, and the web app asks for it. A session alone no longer makes a key.

### New

- At a terminal, `pinv` asks GitHub at most once a day for the latest version, and says when it is newer. `update_check = false` in its config file or `PINV_NO_UPDATE_CHECK` turns that off.
- `pinv` can be installed and updated with Homebrew: `brew install princelundgren/tap/pinv`.
- **Codes from an authenticator app** can be turned on in the web app, under Settings and Sign-in, or through the API, under `/api/v1/auth/codes`. While they are on, signing in and creating an API key ask for a code after the password, or for a recovery code. After 10 wrong codes in a row, only a recovery code or a passkey signs in. `reset-password` turns codes off.
- **Passkeys** sign in without the password or a code, at `localhost` and at an `https` public URL. They are added and removed on the Sign-in settings page, or through the API under `/api/v1/auth/passkeys`, and `reset-password` removes them.

## v0.3.1

The database and the backup format are the same as in 0.3.0.

- The app is called PrinceInventory, in one word. The commands and the names of the downloads stay as they are.
- The app has a logo, which is also its icon in the browser and on a phone's home screen.

## v0.3.0

The database and the backup format are the same as in 0.2.0.

### Breaking changes

- **The list of items** starts with the newest, in the web app, `pinv`, the API and for AI apps. It started with the oldest. Search results keep their order.
- **The starter fields "Hardware"** have only architecture, memory and connectivity. Manufacturer, model, serial number and product page are in the new "Product", with a field for the manual. Fields you already have stay as they are. If you added "Hardware" before, "Product" is refused, since some of its fields exist: add a field `manual_url` of the type URL instead.
- **An import from Homebox** makes the fields it needs by itself. In `pinv`, `--create-fields` is gone and `--no-create-fields` turns it off; in the API, `create_fields=false` does.

### New

- `pinv` says where an item is by the names of its locations.
- The web app shows where the location of each listed item is, and marks archived items.
- Addresses in descriptions are links in the web app.
- The server logs sign-ins, wrong passwords, and API keys that are created or revoked.
- The README says how to back up a running server, and what a server on the internet needs.

### Fixed

- Creating an API key fails when the database cannot save it. Before, you got a key that did not work.
- Uploading a file again repairs a damaged copy on the server.
- The server warns at startup when files of attachments are missing, and says so when a newer version has changed its database.
- The web app marks the field whose value the server refused, and returns to the same place in the list when you go back.
- `pinv` says why it could not connect to the server.
