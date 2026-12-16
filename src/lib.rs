use extism_pdk::{http, log, plugin_fn, FnResult, HttpRequest, Json, LogLevel, WithReturnCode};
use rs_plugin_common_interfaces::{
    lookup::{RsLookupQuery, RsLookupSourceResult, RsLookupWrapper},
    CredentialType, PluginCredential, PluginInformation, PluginType, RsLink,
};
use serde::Serialize;

pub mod simpcity;

use simpcity::{
    cookie_header, expand_link, last_page, next_page_key, parse_page_key, parse_thread_page,
    parse_url, post_groups, site_url, thread_from_socials, thread_url, USER_AGENT,
};

/// The version Redseat shows for the plugin: the minor of the crate version
/// (0.N.0 is version N), so a release can't report an older number.
const PLUGIN_VERSION: u16 = parse_version(env!("CARGO_PKG_VERSION_MINOR"));

const fn parse_version(digits: &str) -> u16 {
    let bytes = digits.as_bytes();
    let mut value = 0u16;
    let mut i = 0;
    while i < bytes.len() {
        value = value * 10 + (bytes[i] - b'0') as u16;
        i += 1;
    }
    value
}

/// A lookup answer with the key of the next page, which the server reads.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PaginatedLookupSourceResult {
    result: RsLookupSourceResult,
    #[serde(skip_serializing_if = "Option::is_none")]
    next_page_key: Option<String>,
}

#[plugin_fn]
pub fn infos() -> FnResult<Json<PluginInformation>> {
    Ok(Json(PluginInformation {
        name: "SimpCity".into(),
        capabilities: vec![PluginType::UrlParser, PluginType::Lookup],
        version: PLUGIN_VERSION,
        interface_version: 1,
        repo: Some("https://github.com/flashthepublic/plugin-simpcity".into()),
        publisher: "lamruil".into(),
        description: "SimpCity thread links, and the latest images and links posted in a person's SimpCity thread. Credential: the SimpCity login cookie (the value of the cookie whose name ends in _user), as SimpCity shows threads only to members.".into(),
        credential_kind: Some(CredentialType::Token),
        ..Default::default()
    }))
}

fn error(message: impl Into<String>, code: i32) -> WithReturnCode<extism_pdk::Error> {
    WithReturnCode::new(extism_pdk::Error::msg(message.into()), code)
}

#[plugin_fn]
pub fn parse(url: String) -> FnResult<Json<RsLink>> {
    parse_url(&url)
        .map(Json)
        .ok_or_else(|| error("Not supported", 404))
}

#[plugin_fn]
pub fn expand(Json(link): Json<RsLink>) -> FnResult<String> {
    expand_link(&link).ok_or_else(|| error("Not supported", 404))
}

fn cookie_of(credential: Option<PluginCredential>) -> Option<String> {
    credential
        .and_then(|c| c.password)
        .and_then(|p| cookie_header(&p))
}

/// A page, asked like a browser opening it. Never a URL that redirects: the HTTP client
/// drops the cookie when it follows a redirect, and SimpCity then answers its login page.
fn get(url: &str, cookie: &str) -> FnResult<String> {
    let mut request = HttpRequest {
        url: url.to_string(),
        headers: Default::default(),
        method: Some("GET".into()),
    };
    let headers = &mut request.headers;
    headers.insert("User-Agent".into(), USER_AGENT.into());
    headers.insert(
        "Accept".into(),
        "text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,*/*;q=0.8"
            .into(),
    );
    headers.insert("Accept-Language".into(), "en-US,en;q=0.9".into());
    headers.insert("Referer".into(), site_url());
    headers.insert("Cookie".into(), cookie.into());

    let response = http::request::<Vec<u8>>(&request, None)?;
    let status = response.status_code();
    let body = String::from_utf8_lossy(&response.body()).to_string();
    match status {
        200..=299 => Ok(body),
        401 | 403 => Err(error(
            format!(
                "SimpCity answered its login page (HTTP {}): the login cookie may have expired",
                status
            ),
            401,
        )),
        404 => Err(error("SimpCity has no such thread", 404)),
        429 => Err(error(
            "SimpCity is rate limiting this server (HTTP 429); try again later",
            429,
        )),
        _ => {
            log!(
                LogLevel::Error,
                "SimpCity HTTP {}: {}",
                status,
                body.chars().take(300).collect::<String>()
            );
            Err(error(
                format!("SimpCity answered HTTP {}", status),
                status as i32,
            ))
        }
    }
}

fn not_applicable() -> Json<PaginatedLookupSourceResult> {
    Json(PaginatedLookupSourceResult {
        result: RsLookupSourceResult::NotApplicable,
        next_page_key: None,
    })
}

/// The latest posts of the person's SimpCity thread (the first SimpCity thread link on
/// the person), newest first: one group per post, its images and links. The first page
/// of results is the thread's last page; the next ones go back a page at a time.
/// How many pages without media a lookup reads back past, at most, before answering
/// that it found nothing (the next page key still goes further back).
const EMPTY_PAGES_SKIPPED: u32 = 3;

#[plugin_fn]
pub fn lookup(Json(lookup): Json<RsLookupWrapper>) -> FnResult<Json<PaginatedLookupSourceResult>> {
    let RsLookupQuery::Person(person) = lookup.query else {
        return Ok(not_applicable());
    };
    let Some(thread) = thread_from_socials(person.socials.as_deref()) else {
        return Ok(not_applicable());
    };
    let Some(cookie) = cookie_of(lookup.credential) else {
        return Err(error(
            "SimpCity shows threads only to members: set the SimpCity login cookie as the plugin's credential",
            401,
        ));
    };

    let (page, html) = match person.page_key.as_deref().and_then(parse_page_key) {
        Some(page) => (page, get(&thread_url(&thread, page), &cookie)?),
        None => {
            // The newest posts are on the last page; the thread's own "latest" link
            // redirects (see `get`), so its number is read from the first page.
            let first = get(&thread_url(&thread, 1), &cookie)?;
            match last_page(&first) {
                last if last > 1 => (last, get(&thread_url(&thread, last), &cookie)?),
                _ => (1, first),
            }
        }
    };

    let (mut page, mut groups) = (page, post_groups(&parse_thread_page(&html)));
    // A page of chat only (replies, quotes) isn't the end: the previous pages are read,
    // a few at most, until one holds media.
    let mut skipped = 0;
    while groups.is_empty() && page > 1 && skipped < EMPTY_PAGES_SKIPPED {
        page -= 1;
        skipped += 1;
        groups = post_groups(&parse_thread_page(&get(
            &thread_url(&thread, page),
            &cookie,
        )?));
    }
    Ok(Json(PaginatedLookupSourceResult {
        result: if groups.is_empty() {
            RsLookupSourceResult::NotFound
        } else {
            RsLookupSourceResult::GroupRequest(groups)
        },
        next_page_key: next_page_key(page),
    }))
}
