---
status: live
governs:
  - crates/server/src/service/search.rs
  - crates/server/src/service/item_filter.rs
  - crates/server/src/service/items.rs
  - web/src/items/**
---
# Search box and filters for built-in item properties

## Intent

Searching should feel like a plain text filter: type, and the list follows. Structured filtering stays with the filter buttons, which should also cover the item's own properties, not only tags, custom fields and archived.

## Goals

- A text box that filters the list as you type.
- Every typed word matches from its start, so "cord dri" finds "Cordless drill". Today only the last word does. Repeated words are dropped, and past ten words only the first ten and the last match as a prefix.
- Filter buttons for name, location, quantity, date added and date updated.

## Non-goals

- Matching inside words, or changing what is searched (name, description, tags, field values, comments) or how results rank.
- A description filter; the text box covers it.
- Several locations at once.
- Sorting.

## Approaches

Text matching:

1. **Every word as a prefix (chosen).** A small change to the server's match expression, which the API, `pinv`, MCP and filter counts share.
2. Only the last word as a prefix, as today. No server change, but a half-typed earlier word finds nothing.
3. Any part of a word. Feels most like a plain filter, but needs a different search index and new ranking.

The new filters extend `ItemFilter`, so the item list, search, field values, tag counts and labels all get them. Filtering in the web app instead would be wrong with paging, so there is no second approach.

## Text box

- An Astryx `TextInput` with a search icon, a clear button and the ⌘K hint replaces `PowerSearch`. ⌘K still focuses it.
- The list follows shortly after typing stops. `q` stays in the address.
- Typing replaces the history entry. The previous results stay on screen while the next load, with no skeleton.
- Changing the text goes back to the first page.
- Autocomplete of tags and values in the bar goes away; the buttons do that.

## Filters

| Button | Address parameters | API parameters | Matches |
|---|---|---|---|
| Name | `name` | the same | any part of the name, ignoring case, non-ASCII letters included |
| Location | `location`, `nested` (existing) | the same | one location; picking it here includes the locations inside it, as the sidebar does |
| Quantity | `quantity_min`, `quantity_max` | the same | inclusive; either may be left out |
| Added | `created_from`, `created_to` | `created_from`, `created_before` | the address holds inclusive days in the browser's time zone, the API timestamps from the first up to but not the second; either may be left out |
| Updated | `updated_from`, `updated_to` | `updated_from`, `updated_before` | the same |

- Each is a button that can be pinned like the others, listed under **All filters** and in the narrow window's sheet. The stored button names are `name`, `location`, `quantity`, `created` and `updated`.
- The default buttons stay as they are.
- Location stays navigation, as today: **Clear all** keeps it, and it is not counted on **Filters** or **All filters**.
- `pinv item list`, `pinv item search` and MCP `search_items` take the new filters, and `pinv`'s skill text says so.
- The demo's in-browser store applies them too.

## Range sliders

Quantity, Added and Updated get a two-thumb slider under their two inputs, as the number fields have (Prince, 2027-01-02). The inputs stay, for exact values.

- The slider runs from the lowest to the highest value among the items the other filters leave, its own filter left out. Quantity steps by one item, the dates by one local day.
- A date custom field has the same From, To and slider in place of its list of values, and `field_min` and `field_max` take a day for it (Prince, 2027-01-02). Its ends come from the field values.
- It applies when let go. A thumb at an end leaves that side out. With fewer than two distinct values there is no slider.
- `GET /api/v1/items/ranges` gives the ends. It takes `q` and the filters of the tag counts, and answers the lowest and highest quantity, creation time and update time, or nulls when nothing matches.

Approaches:

1. **One endpoint for the ends (chosen).** One small query, whatever the size of the inventory.
2. The web app reads every matching item and works the ends out. No server change, but each opening of a filter reads the whole inventory.

## Calls made while writing

- The API, `pinv` and MCP take timestamps, and the address holds days, which the web app turns into those timestamps, so here the two differ.
- A day in the address is `YYYY-MM-DD`, such as `2027-01-31`, and a timestamp is a date and time as RFC 3339, such as `2027-01-31T00:00:00Z`. A range whose lower bound is above its upper one matches nothing, as the number fields' does.
- The location picker shows no item counts.

## Delivery

Two pull requests: the text box with the prefix matching, then the filters. The sliders follow in their own. `docs/design.md` and `CHANGELOG.md` change with each.

## Left to the builder

The debounce delay, component layout, and how case-insensitive name matching is stored. SQLite folds ASCII only; `tags.name_key` is the existing pattern. Whether a prefix on every word keeps the query length limit enough to bound ranking cost.
