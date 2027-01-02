---
status: live
verified: 2027-01-02
governs:
  - web/src/demo/seed-data.json
  - web/src/demo/assets/demo-*
---
# Demo items: one sample item per capability

## Intent

Trying a capability should not mean hunting for an example among the 300 household items. A **Demo items** location holds one item for each capability, filled to show its variations.

## Goals

- A top-level location **Demo items** with these items:

| Item | What it holds |
|---|---|
| Comments | About 25 comments: short, very long, multi-line, with links, edited |
| File types | PNG, JPEG, WebP, AVIF, animated GIF, PDF of several pages, TXT, CSV, ZIP, SVG, audio, video, and a very long file name |
| Picture scaling | Panorama, very tall, tiny, very large, transparent, rotated by its EXIF orientation |
| Full details | Long name and description, every item field filled, many tags |
| Empty | No files or comments, only the built-in drawing |

- The same data in the browser demo and in the sample archive.
- About 1 MB of new files at most.

## Non-goals

- New preview or thumbnail behaviour. A file type without a preview stays without one.
- New tags or fields.

## Approaches

- **Records in `seed-data.json` and files in `web/src/demo/assets/`** (chosen): both the demo and the sample archive read them.
- **Generating the records or files when the demo starts:** smaller in git, but the sample archive would not have them.

## Decisions

- The items are the last entries of `catalog`, so no existing item changes its number. Lists show the highest number first, so they are the first items a visitor sees.
- The files are made up for the demo. None shows a real person, product or document.
- The browser demo shows the original picture at every size. Thumbnails are tried by loading the sample archive into a server.
