use extism_pdk::{host_fn, log, plugin_fn, FnResult, Json, LogLevel, WithReturnCode};
use rs_plugin_common_interfaces::{
    lookup::{RsLookupQuery, RsLookupSourceResult, RsLookupWrapper},
    CredentialType, PluginCredential, PluginInformation, PluginType, RsHttpRequest, RsHttpResponse,
    RsLink,
};
use serde::Serialize;

pub mod simpcity;

use simpcity::{
    cookie_header, expand_link, latest_url, next_page_key, page_answer, page_of_url,
    parse_page_key, parse_thread_page, parse_url, post_groups, site_url, thread_from_socials,
    thread_url, PageAnswer, DOMAINS, USER_AGENT,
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
        description: "SimpCity thread links, and the latest images and links posted in a person's SimpCity thread. SimpCity shows threads only to members: a SimpCity session stored on the server (a sign-in made in the app's browser), or as credential the SimpCity login cookie (the value of the cookie whose name ends in _user).".into(),
        credential_kind: Some(CredentialType::Token),
        // The server adds its SimpCity session to the plugin's calls to these.
        domains: DOMAINS.iter().map(|domain| domain.to_string()).collect(),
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

#[host_fn]
extern "ExtismHost" {
    fn rs_http_request(request: Json<RsHttpRequest>) -> Json<RsHttpResponse>;
}

/// A page, asked like a browser opening it, through the server (`rs_http_request`): it
/// follows redirects with the cookie, and adds the SimpCity session stored on the server
/// (a sign-in made in a browser), as the plugin declares SimpCity's domains. The page,
/// and the link that answered it.
fn get(url: &str, cookie: Option<&str>) -> FnResult<(String, String)> {
    let mut request = RsHttpRequest::get(url)
        .header("User-Agent", USER_AGENT)
        .header(
            "Accept",
            "text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,*/*;q=0.8",
        )
        .header("Accept-Language", "en-US,en;q=0.9")
        .header("Referer", site_url());
    if let Some(cookie) = cookie {
        request = request.header("Cookie", cookie);
    }

    let Json(response) = unsafe { rs_http_request(Json(request))? };
    if let Some(reason) = response.error {
        return Err(error(format!("SimpCity could not be read: {reason}"), 503));
    }
    let body = response.text();
    match page_answer(response.status, &body) {
        PageAnswer::Page => Ok((body, response.url)),
        PageAnswer::SignIn => Err(error(
            format!(
                "SimpCity answered its sign-in page (HTTP {}): sign in to SimpCity again",
                response.status
            ),
            401,
        )),
        // The server opens a check for the page's domain, passed in a browser.
        PageAnswer::Check => Err(error(url, 428)),
        PageAnswer::NotFound => Err(error("SimpCity has no such thread", 404)),
        PageAnswer::RateLimited => Err(error(
            "SimpCity is rate limiting this server (HTTP 429); try again later",
            429,
        )),
        PageAnswer::Failed => {
            log!(
                LogLevel::Error,
                "SimpCity HTTP {}: {}",
                response.status,
                body.chars().take(300).collect::<String>()
            );
            // Never the site's own status: a 401 that isn't the sign-in page would make
            // the server take the credential as refused.
            Err(error(
                format!("SimpCity answered HTTP {}", response.status),
                502,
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
    // Without a cookie, the server's SimpCity session may sign the calls in; without
    // either, SimpCity answers its sign-in page (401).
    let cookie = cookie_of(lookup.credential);
    let cookie = cookie.as_deref();

    let (page, html) = match person.page_key.as_deref().and_then(parse_page_key) {
        Some(page) => (page, get(&thread_url(&thread, page), cookie)?.0),
        None => {
            // The newest posts are on the last page, where the thread's "latest" link
            // redirects.
            let (html, url) = get(&latest_url(&thread), cookie)?;
            (page_of_url(&url), html)
        }
    };

    let (mut page, mut groups) = (page, post_groups(&parse_thread_page(&html)));
    // A page of chat only (replies, quotes) isn't the end: the previous pages are read,
    // a few at most, until one holds media.
    let mut skipped = 0;
    while groups.is_empty() && page > 1 && skipped < EMPTY_PAGES_SKIPPED {
        page -= 1;
        skipped += 1;
        groups = post_groups(&parse_thread_page(
            &get(&thread_url(&thread, page), cookie)?.0,
        ));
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
