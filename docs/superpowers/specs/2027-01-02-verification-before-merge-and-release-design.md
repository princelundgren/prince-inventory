---
status: building
governs:
  - scripts/preview.sh
  - scripts/preview.test.sh
  - .github/workflows/ci.yml
verified: 2027-01-02
---
# Verification before merge and release

## Intent

A change can be tried running before it becomes a pull request, and a change that breaks the app or an existing inventory is stopped before it reaches `main` or a release.

## Goals

- The maintainer tries a change before a pull request exists, also from a phone and with passkeys.
- Every pull request proves that the previous release's data survives the upgrade, and that the main flows work in a browser.
- Slow, broad tests run before a release, not on every pull request.
- A pull request's wait stays close to today's, about 10 minutes.

## Non-goals

- A staging instance that follows `main`, or a copy of real data in any test instance.
- Visual comparison of screenshots, load tests, and tests of the released `pinv` binaries.

## Anti-goals

- A test that fails at random and gets rerun until it passes.
- A release test that runs on the tag: tags cannot be moved or deleted, so a failure there uses up a version number.

## Constraints

- `cargo test --workspace` keeps working without a built web app.
- CI runs on GitHub-hosted Linux; no job needs a secret.
- The upgrade is tested from the published image of the latest release, which is what people run.

## Approaches

| Approach | For | Against |
|---|---|---|
| Preview by habit only | No code | Depends on someone checking the right things |
| **Preview and CI checks** (chosen) | A break is found in the pull request that caused it | More CI to keep working |
| The above and an instance that follows `main` with real data | Finds what sample data misses | Another instance to run; can be added later |

Every test on every pull request was rejected for the wait, and every new test at release only because a failure then has to be traced through all merges since the last version.

Browser tests use [Playwright](https://playwright.dev/docs/browsers): it runs Chromium, Firefox and WebKit and emulates phones. Cypress was the alternative; its [WebKit support is experimental](https://docs.cypress.io/app/references/launching-browsers).

## Design

### A seeded server

One script starts the server with the web app embedded, an empty temporary data folder, a known password and the sample dataset (`sample_archive`). The preview and the browser tests both use it, so both are set up the same way: the preview with a local build, the CI browser checks with the pull request's container image. It listens only on this machine, on a port other than 8080, and never touches an existing database.

### Preview before a pull request

After building a change, whoever built it runs the script, uses the change in a browser, and hands over the address. The pull request is opened after the maintainer's OK. `AGENTS.md` records this rule.

### A `dev` image

A manual workflow run on a pushed branch publishes the amd64 image as `dev`. It moves no version tag and not `latest`. It is for trying a change on a running server with HTTPS, which passkeys and a phone need; where that server runs is outside this repository. The branch and the image are public before any pull request.

### On every pull request

Two required checks, both against the container image built from the pull request:

- **Upgrade:** start the latest release's image on an empty folder and fill it with sample data, plus what an archive leaves out: a password, an API key, sign-in codes, a passkey, a signed-in session, pinned filter buttons and a second person. Stop it and start the new image on the same folder. The check passes when it starts, both people can sign in, the session, key, code and passkey still work, the filter buttons are unchanged, every record and attachment from before is still there, and the latest release's archive restores into an empty new server.
- **Browser:** in Chromium, against the seeded server: sign in, add, edit and delete an item, search and filter, upload a file. An uncaught page error, an error in the browser console or a refusal by the Content Security Policy fails it.

A change that alters existing data on purpose updates the upgrade check's expectations in the same pull request.

### Before a release

The release tests run on a pull request when the version in `Cargo.toml` differs from the latest release tag, which is the release-preparation pull request. The check is required and reports on every pull request, passing at once when there is nothing to release. The ruleset for `main` on GitHub requires a branch to be up to date, so the tests ran against what gets tagged. This work adds the new checks to that ruleset and to its copy, `.github/rulesets/main.json`, and makes the copy require an up-to-date branch too.

- The browser flows in Chromium, Firefox and WebKit, at desktop and phone sizes, plus the rest of the pages: locations, fields, settings, people, export and import.
- Upgrade and restore with a large inventory.

Between that merge and the tag, every pull request runs them too.

## Risks

- Sample data does not have everything a long-used inventory has.
- Only the jump from the latest release is tested, not from older ones.
- A preview built on macOS differs from the Linux image; only the checks on the pull request run the image.
- The upgrade and browser checks run only the amd64 image; arm64 is only built and started, by the image workflow.

## Left to the builder

Job layout and caching, how the sample data gets into the previous release when the archive format has changed, the size of the large inventory, and where the browser tests live under `web/`. If the new checks make a pull request take noticeably longer than today, say so before narrowing them.
