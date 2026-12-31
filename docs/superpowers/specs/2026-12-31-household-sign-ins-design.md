---
status: building
verified: 2026-12-31
governs:
  - crates/server/migrations/001*
  - crates/server/src/sign_in.rs
  - crates/server/src/sign_in/**
  - crates/server/src/service/{admin,sessions,codes,passkeys,api_keys,people,comments,export,restore,unpack}.rs
  - crates/server/src/api/{auth,gate,codes,passkeys,api_keys,comments,people}.rs
  - crates/server/src/main.rs
  - crates/core/src/{auth,comment,archive,archive_reader}.rs
  - web/src/{sign-in,people}/**
  - web/src/SessionGate.tsx
  - web/src/pages/{Setup,SignIn,SignInSettings,PeopleSettings,Join}Page.tsx
---

# Household sign-ins (#206)

## Intent

Everyone in a household signs in as themselves, with the same access, so that comments, and later the change history (#205), say who did what.

**Goals**

- One account per person. No roles or permissions.
- Nobody can take over another person's account from the app.
- A household of one notices almost nothing.
- Who wrote something survives a rename, a removal and a restore.

**Not included**: roles, several households in one server, email (#213), the change history itself (#205), single sign-on (#12), and settings per person such as columns (#207) or filters (#209).

## Approaches

| Approach | Trade-off |
| --- | --- |
| **A. People are never deleted** (chosen) | A removed person keeps a name and nothing else. Every list of people has to leave them out. |
| B. Copy the name onto each record | Removal is a real delete, but a rename leaves old names behind, and two people with one name look alike. |
| An outside identity provider | A household would have to run one. It can be added beside this later (#12). |

## People

A `users` table replaces `admin`: ID (never reused), name, password hash (none until the person has joined), passkey user ID, creation time, removal time.

- A name follows the rules for item names and is unique ignoring case, removed people included.
- Each person renames only themselves.
- At most 20 people who are not removed can be added, and none once there are 10,000, removed ones included, the most an archive can list.

`sessions`, `codes`, `recovery_codes`, `passkeys` and `api_keys` each belong to one person. Codes are turned on, locked and reset per person, and turning them on or removing a passkey ends only that person's sessions. Passkey names are unique per person, and the limit of 20 is per person. API key names stay unique across the server.

A request that adds or removes a person, makes a join link or changes a way to sign in (password, codes, passkey, API key) checks, in the same transaction as the write, that the caller's session still stands and the caller can still sign in. So a removal or a reset during the password check stops it, and two people removing each other cannot leave nobody.

The two requests that start without a session check the same way as they write. Joining uses up a link that is still valid, for a person who has not joined and is not removed. Signing in starts a session only if the person can still sign in with what was checked.

## Adding and joining

Anyone signed in adds a person by name. The request takes the password, and a code while codes are on, as every new way in does.

The answer is a join link, shown once, also as a QR code: `<origin>/join#<token>`. The web app builds it from its own address. The token is after `#`, so it reaches no proxy log. It is 256 random bits, stored as SHA-256, works once and for 24 hours.

The join page is public. For a working link it shows the person's name, so that they know what to sign in as and a password manager can save it; the token is sent in the body of a request, not its address. The person chooses a password, under today's password rules, and is signed in. It replaces any session the browser had.

While a person has not joined and is not removed, anyone signed in can make them a new link, which ends the old one and takes the password and code again. Once they have joined or been removed, nobody can.

A link also ends when the person who made it is removed, so that nobody comes back through a link they kept.

## Signing in

`GET auth/session` says whether a name is needed, which it is while two or more people who are not removed have a password. The sign-in form shows the name field only then, and otherwise a name that is sent is ignored. Names are matched ignoring case, here and in the server commands. A wrong name and a wrong password give the same answer and take the same time.

A passkey says who its owner is, so signing in with one needs no name.

Signed in, the answer of `GET auth/session` also holds the person's ID and name.

First-run setup asks for a name. A password set by `PRINCE_INVENTORY_ADMIN_PASSWORD` makes a person named `admin`.

## Removing

Anyone signed in removes anyone but themselves, so one person who can sign in always remains. The request takes the password, and a code while codes are on. It deletes the person's password, codes, passkeys, sessions, API keys, their join link and the links they made, and keeps the name.

Someone who never joined and wrote nothing is deleted outright, so a mistyped name is free again.

A removed name cannot be added again from the app: that would hand the old account to whoever made the link.

API keys are otherwise as today: a key belongs to whoever created it, and anyone signed in sees and revokes any key.

## Changing a password

Each person changes their own in the app, with the current one, and a code while codes are on. It ends their other sessions. Passkeys, codes and API keys stay.

## Lost passwords

`prince-inventory reset-password [name]`, on the server, is the only way to replace a password nobody knows. The name may be left out while only one person can sign in, and the command says whose password it is about to replace.

It sets that person's password, turns their codes off and removes their passkeys. As today, it ends every session, and it ends every join link. It lists their API keys, which stay valid, and everyone who is not removed, saying who has joined, so that an unknown person shows. On a removed person it brings them back, even past the limit of 20, which is the way back when someone removes people who should have stayed.

`prince-inventory remove-person <name>`, also on the server, removes a person as the app does, so that an intruder can be shut out before they sign in again. It refuses to remove the last person who can sign in.

## Comments

A comment has an author: `{id, name, removed}`, or none. The web app, `pinv` and the MCP tools show it. A comment made with an API key is by the key's owner.

Anyone signed in still edits and deletes any comment. The author stays the one who wrote it.

## Upgrade

The existing password becomes a person named `admin`, who gets the codes, passkeys, sessions, API keys and all comments. Nobody is signed out, and sign-in looks as before until a second person joins. The database copy taken before an upgrade is the way back.

## Export and restore

Archive version 5 adds `people` (ID, name, removed) and each comment's author. No password, code, passkey, key or link is exported.

- A restore matches people by name, ignoring case, and uses the person the server has. Others are added without a way to sign in: a removed one stays removed, and for the rest anyone signed in can make a join link. IDs of people are therefore not preserved. The limit of 20 does not stop a restore. A restore that would leave more than 10,000 people, the most an archive can list, is refused.
- Restoring the same archive twice still succeeds: only comment authors are compared, by name ignoring case. Other people, and whether an author is removed, do not count. After an author is renamed in between, the second restore is refused and changes nothing.
- People do not count when a restore asks whether the inventory is empty.
- Comments from versions 1 to 4 have no author. Restoring such an archive over the same data compares no authors, so it still succeeds after the upgrade has given those comments one.

## Docs that change with it

`docs/design.md` (non-goals, data model, authentication, export), `README.md` (adding people, `reset-password`, `remove-person`), `crates/cli/SKILL.md`, `CHANGELOG.md`, `web/openapi.json`.

## Left to the builder

The split into pull requests, the routes and their names, the migration's SQL, the Settings page for people, and how the demo mode shows them.
