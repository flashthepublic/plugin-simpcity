# SimpCity plugin

Redseat plugin for SimpCity threads: URL parser and person lookup.

## Links (`parse`, `expand`)

- A thread URL (`https://simpcity.cr/threads/name.12345/page-2`) becomes the link
  `{ platform: "simpcity", type: "profile", id: "name.12345" }`; a post URL
  (`https://simpcity.cr/posts/678/`) the link `{ platform: "simpcity", type: "post", id: "678" }`.
- Links keep no domain: a thread saved from an old domain stays the same link, and
  expands to the current domain.

The domains are listed in `DOMAINS` (`src/simpcity.rs`), the current one first. URLs from
every listed domain are parsed; links expand to the first, and the lookup reads from it.
When SimpCity moves, put the new domain first, keep the old ones, and bump the version.

## Lookup

For a person whose links hold a SimpCity thread, the media of the latest posts of that
thread, newest post first. On a forum a post is not one item: each photo, video or link
it holds is, so each is a group of its own (a result, a card, a media of the library),
its picture the group's thumbnail. Each one's `originUrl` is its post's link with a
fragment of its own (`/posts/<id>/#media-<hash of its link>`): a person followed
remembers each media as seen, and the library records the post (a link's fragment is
dropped when parsed). The first page of results is the thread's last page (where its
`latest` link redirects: one call); the next ones go back a page at a time.

Before 0.5.0 a post was one group, remembered by its bare link: a person followed before
sees the media of the posts on the first page again once.

- Images download directly, through the server (`finalPrivate`): their host answers only
  with SimpCity as referer. For the same reason their thumbnail is a request with that
  referer (`thumbnail`, the image itself), which clients show through the server
  (`GET /libraries/{id}/plugins/requests/thumbnail`).
- A thumbnail image (`/th/` in its path) is replaced by the image host page it links to,
  with that thumbnail as its `thumbnail`.
- Links and embeds (video and file hosts) are `unprocessed`: the request plugin of their
  host resolves them; without one, the server's fallback reads them (a page goes to
  yt-dlp).
  An embed (an `iframe`) is marked a video (`kind`), so clients offer to preview it. A
  Turbo embed's poster is its `thumbnail`, named from the video's id on Turbo's CDN; the
  [Turbo plugin](https://github.com/flashthepublic/plugin-turbo) plays and downloads it.
- A link's title is the name the forum's preview gives it, when the preview has a picture:
  one without is the host's own page, its name not the file's. A bare link (no preview
  or a preview without picture) has none: the server reads the link the first time an
  app shows it, keeps the file's thumbnail as its picture and names it after the file.
  Anything else with no name of its own is named after the thread.
- Quotes of other posts are left out.

## Sign-in

SimpCity shows threads only to members. The plugin has no credential: it signs in with
the SimpCity session stored on the server (a sign-in made in the app's browser: its
cookies and its user agent). Its calls go through the server (`rs_http_request`, Redseat
servers with it only), which follows redirects and adds that session to the calls to the
domains the plugin declares in its infos (`DOMAINS`). The plugin never sees it. Its
infos say the sign-in is required (`signIn`), so apps show Sign in by default.

Only SimpCity's sign-in page (XenForo's `login` template, a 403 for a thread) answers
401, which makes the server ask to sign in again: there is no session, or it ended. Any
other refusal (a 403 that isn't the sign-in page, a 5xx) is a failure (502) that says
nothing of the sign-in; an anti-bot check page answers 428 with the page's link, which
the server shows a person to pass; a 429 is a rate limit; a call that got no answer is
503.

Before 0.6.0 the credential was the login cookie, copied from a browser. A server that
still has one set on the plugin must remove it (credential: none): a credential the site
refused stops the plugin's calls.

## Build and test

```bash
cargo build --release --target wasm32-unknown-unknown
cargo test --test simpcity_test --test lookup_test     # lookup_test needs the release build first
SIMPCITY_COOKIE=<cookie> SIMPCITY_THREAD=<name.12345> cargo test --test lookup_test -- --ignored --nocapture   # live, the test making the calls with that cookie as the session
```

On Windows the lib's own test binary can't link (Extism's host functions only exist in
the wasm runtime), so tests live in `tests/` and `cargo test` must name them. Extism's
host crate may need a newer toolchain than the default stable (`cargo +<version> test`).

A version bump on `main` builds and releases `plugin_simpcity.wasm`.
