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
dropped when parsed). The first page of results is the thread's last page; the next ones
go back a page at a time.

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
- Quotes of other posts are left out.

SimpCity shows threads only to members. The credential (Token) is the SimpCity login
cookie: the value of the cookie whose name ends in `_user` (`name=value`, or a browser's
whole Cookie header, works too). A login and password can't be used: Extism's HTTP host
keeps one value per response header (SimpCity sets several cookies) and drops the Cookie
header when it follows a redirect. For the same reason the plugin never asks a URL that
redirects (the thread's `latest` link): it reads the last page number from the first page.

## Build and test

```bash
cargo build --release --target wasm32-unknown-unknown
cargo test --test simpcity_test --test lookup_test     # lookup_test needs the release build first
SIMPCITY_COOKIE=<cookie> SIMPCITY_THREAD=<name.12345> cargo test --test lookup_test -- --ignored --nocapture   # live
```

On Windows the lib's own test binary can't link (Extism's host functions only exist in
the wasm runtime), so tests live in `tests/` and `cargo test` must name them. Extism's
host crate may need a newer toolchain than the default stable (`cargo +<version> test`).

A version bump on `main` builds and releases `plugin_simpcity.wasm`.
