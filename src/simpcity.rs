//! SimpCity links and thread pages. No Extism calls, so it is testable natively.

use rs_plugin_common_interfaces::{
    request::RsGroupDownload, RsFileType, RsLink, RsLinkType, RsRequest, RsRequestStatus,
};
use scraper::{ElementRef, Html, Selector};
use url::Url;

/// The SimpCity domains a URL is parsed from, with or without `www.`. The first one is
/// the current domain: links expand to it and the plugin reads pages from it. When the
/// site moves, put the new domain first and keep the old ones, so their URLs still parse.
pub const DOMAINS: &[&str] = &["simpcity.cr", "simpcity.su"];

/// A link's platform. Links keep no domain: a thread or a post is saved by its id alone.
pub const PLATFORM: &str = "simpcity";

pub const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

pub fn current_domain() -> &'static str {
    DOMAINS[0]
}

/// The site's address, sent as the referer: the image hosts refuse any other.
pub fn site_url() -> String {
    format!("https://{}/", current_domain())
}

fn link(kind: RsLinkType, id: &str) -> RsLink {
    RsLink {
        platform: PLATFORM.into(),
        kind: Some(kind),
        id: id.to_string(),
        plugin: Some("lamruil".into()),
        ..Default::default()
    }
}

/// A URL on any of the `DOMAINS`: a thread (`/threads/name.12345/…`) is a Profile link
/// whose id is the thread's path segment (pages, anchors and the query are dropped), a
/// post (`/posts/678/`) a Post link. Anything else is `None`.
pub fn parse_url(url: &str) -> Option<RsLink> {
    let parsed = Url::parse(url).ok()?;
    let host = parsed.host_str()?;
    let host = host.strip_prefix("www.").unwrap_or(host);
    if !DOMAINS.contains(&host) {
        return None;
    }
    let mut segments = parsed.path_segments()?;
    match (segments.next(), segments.next()) {
        (Some("threads"), Some(thread)) if !thread.is_empty() => {
            Some(link(RsLinkType::Profile, thread))
        }
        (Some("posts"), Some(post))
            if !post.is_empty() && post.bytes().all(|b| b.is_ascii_digit()) =>
        {
            Some(link(RsLinkType::Post, post))
        }
        _ => None,
    }
}

/// A `simpcity` link's URL on the current domain.
pub fn expand_link(link: &RsLink) -> Option<String> {
    if link.platform != PLATFORM {
        return None;
    }
    match link.kind {
        Some(RsLinkType::Profile) => Some(thread_url(&link.id, 1)),
        Some(RsLinkType::Post) => Some(post_url(&link.id)),
        _ => None,
    }
}

/// A thread's page (1 is the first).
pub fn thread_url(thread: &str, page: u32) -> String {
    if page <= 1 {
        format!("https://{}/threads/{}/", current_domain(), thread)
    } else {
        format!(
            "https://{}/threads/{}/page-{}",
            current_domain(),
            thread,
            page
        )
    }
}

/// A post's permanent link: it stays the same when the thread is renamed.
pub fn post_url(post: &str) -> String {
    format!("https://{}/posts/{}/", current_domain(), post)
}

/// The thread of the first SimpCity thread link in a person's links.
pub fn thread_from_socials(socials: Option<&[RsLink]>) -> Option<String> {
    socials?
        .iter()
        .find(|link| link.platform == PLATFORM && link.kind == Some(RsLinkType::Profile))
        .map(|link| link.id.clone())
}

/// The key of the page to read after `page`, the one before it: pages go from the
/// newest posts to the oldest.
pub fn next_page_key(page: u32) -> Option<String> {
    (page > 1).then(|| (page - 1).to_string())
}

pub fn parse_page_key(key: &str) -> Option<u32> {
    key.parse::<u32>().ok().filter(|page| *page >= 1)
}

fn selector(css: &str) -> Selector {
    Selector::parse(css).expect("valid selector")
}

/// The thread's newest posts: SimpCity redirects it to the page of the latest post.
pub fn latest_url(thread: &str) -> String {
    format!("https://{}/threads/{}/latest", current_domain(), thread)
}

/// The number of the thread page at `url` (`…/page-7`), 1 without one.
pub fn page_of_url(url: &str) -> u32 {
    Url::parse(url)
        .ok()
        .and_then(|url| {
            url.path_segments()?
                .find_map(|segment| segment.strip_prefix("page-")?.parse::<u32>().ok())
        })
        .filter(|page| *page >= 1)
        .unwrap_or(1)
}

/// What SimpCity's answer to a page is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageAnswer {
    Page,
    /// Its sign-in page: the server has no SimpCity session, or it ended.
    SignIn,
    /// An anti-bot check page, which a person passes in a browser.
    Check,
    NotFound,
    RateLimited,
    /// Any other refusal (a 403 that isn't the sign-in page, a 5xx): it says nothing of
    /// the sign-in, so it never asks to sign in again.
    Failed,
}

/// What SimpCity answered, from its status and page. The sign-in page is XenForo's
/// `login` template, whatever the status (a 403 for a thread, a 200 after a redirect to
/// it); a check page only counts on an error status.
pub fn page_answer(status: u16, html: &str) -> PageAnswer {
    if is_login_page(html) {
        return PageAnswer::SignIn;
    }
    match status {
        200..=299 => PageAnswer::Page,
        _ if is_check_page(html) => PageAnswer::Check,
        404 => PageAnswer::NotFound,
        429 => PageAnswer::RateLimited,
        _ => PageAnswer::Failed,
    }
}

fn is_login_page(html: &str) -> bool {
    html.contains(r#"data-template="login""#)
}

/// Cloudflare's and DDoS-Guard's check pages.
fn is_check_page(html: &str) -> bool {
    [
        "/cdn-cgi/challenge-platform/",
        "<title>Just a moment...</title>",
        "ddos-guard",
    ]
    .iter()
    .any(|marker| html.contains(marker))
}

/// What a post holds, in order.
#[derive(Debug, Clone, PartialEq)]
pub enum Media {
    /// An image shown in the post, downloaded directly.
    Image { url: String },
    /// A video embedded in the post (an `iframe` of a video host), resolved by the
    /// request plugin of its host, if there is one.
    Video { url: String },
    /// A link or an embed (a video host, a file host…), resolved by the request plugin
    /// of its host, if there is one.
    Link {
        url: String,
        title: Option<String>,
        thumbnail: Option<String>,
        /// A thumbnail on SimpCity's image host, which loads only with SimpCity as
        /// referer (see `site_image`).
        site_thumbnail: Option<String>,
    },
}

impl Media {
    fn url(&self) -> &str {
        match self {
            Media::Image { url } | Media::Video { url } | Media::Link { url, .. } => url,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Post {
    pub id: String,
    /// Milliseconds since the epoch.
    pub created: Option<i64>,
    pub media: Vec<Media>,
}

/// A thread page: its title and its posts, newest first.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ThreadPage {
    pub title: Option<String>,
    pub posts: Vec<Post>,
}

fn is_http(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

fn has_class(element: &ElementRef, class: &str) -> bool {
    element.value().classes().any(|c| c == class)
}

/// Inside a quote of another post: its media belong to that post.
fn in_quote(element: &ElementRef) -> bool {
    element
        .ancestors()
        .filter_map(ElementRef::wrap)
        .any(|a| a.value().name() == "blockquote" || has_class(&a, "bbCodeBlock--quote"))
}

/// An image of a post. A thumbnail (`/th/` in its path) stands for the full image on
/// the image host's page it links to: that page is taken instead, for the host's
/// request plugin (none reads the full image from the thumbnail's own host), with the
/// thumbnail as its thumbnail.
fn image_media(img: &ElementRef, url: &str) -> Option<Media> {
    if !url.contains("/th/") {
        return Some(Media::Image {
            url: url.to_string(),
        });
    }
    img.ancestors()
        .filter_map(ElementRef::wrap)
        .find(|a| a.value().name() == "a")
        .and_then(|a| a.value().attr("href"))
        .filter(|href| is_http(href))
        .map(|href| Media::Link {
            url: href.to_string(),
            title: None,
            thumbnail: None,
            site_thumbnail: Some(url.to_string()),
        })
}

/// Where Turbo's CDN keeps its videos' posters, each named after its video's id.
const TURBO_POSTERS: &str = "https://static.scdn.st/6049fd43-838b-492d-a20a-9aead716dfe7/thumbs/";

/// The poster of a Turbo video embedded in a post, without asking Turbo for it (every
/// poster is in one folder of its CDN, by the video's id). When Turbo moves them, the
/// video just shows no picture.
pub fn embed_poster(url: &str) -> Option<String> {
    let parsed = Url::parse(url).ok()?;
    let host = parsed.host_str()?;
    if host.strip_prefix("www.").unwrap_or(host) != "turbo.cr" {
        return None;
    }
    let mut segments = parsed.path_segments()?;
    match (segments.next(), segments.next()) {
        (Some("embed" | "v"), Some(id))
            if !id.is_empty()
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') =>
        {
            Some(format!("{TURBO_POSTERS}{id}.jpg"))
        }
        _ => None,
    }
}

/// An image of SimpCity's image host as a thumbnail: it loads only with SimpCity as
/// referer, which a client can't send, so clients show it through the server.
fn site_image(url: &str) -> Box<RsRequest> {
    Box::new(RsRequest {
        url: url.to_string(),
        status: RsRequestStatus::FinalPrivate,
        referer: Some(site_url()),
        ..Default::default()
    })
}

fn post_media(body: ElementRef) -> Vec<Media> {
    let unfurl_title = selector(".js-unfurl-title");
    let unfurl_image = selector("img.bbCodeBlockUnfurl-image");
    let image = selector("img");
    let mut media: Vec<Media> = vec![];
    for element in body.descendants().filter_map(ElementRef::wrap) {
        if in_quote(&element) {
            continue;
        }
        let value = element.value();
        let found = match value.name() {
            "img" if has_class(&element, "bbImage") => value
                .attr("data-url")
                .or_else(|| value.attr("src"))
                .filter(|url| is_http(url))
                .and_then(|url| image_media(&element, url)),
            "iframe" => value
                .attr("src")
                .filter(|url| is_http(url))
                .map(|url| Media::Video {
                    url: url.to_string(),
                }),
            // A link the forum previews: the file's name and a thumbnail. A preview
            // without a picture is the host's own page (its name, not the file's): no
            // title, so the server names it after the file it reads from the link.
            "div" if has_class(&element, "bbCodeBlock--unfurl") => value
                .attr("data-url")
                .filter(|url| is_http(url))
                .map(|url| {
                    let thumbnail = element
                        .select(&unfurl_image)
                        .next()
                        .and_then(|i| i.value().attr("src"))
                        .filter(|url| is_http(url))
                        .map(str::to_string);
                    let title = thumbnail.as_ref().and_then(|_| {
                        element
                            .select(&unfurl_title)
                            .next()
                            .map(|t| t.text().collect::<String>().trim().to_string())
                            .filter(|t| !t.is_empty())
                    });
                    Media::Link {
                        url: url.to_string(),
                        title,
                        thumbnail,
                        site_thumbnail: None,
                    }
                }),
            // A link around an image is the image host's page: the image is taken.
            "a" if has_class(&element, "link--external")
                && element.select(&image).next().is_none() =>
            {
                value
                    .attr("href")
                    .filter(|url| is_http(url))
                    .map(|url| Media::Link {
                        url: url.to_string(),
                        title: None,
                        thumbnail: None,
                        site_thumbnail: None,
                    })
            }
            _ => None,
        };
        if let Some(found) = found {
            if !media.iter().any(|m| m.url() == found.url()) {
                media.push(found);
            }
        }
    }
    media
}

/// A thread page's posts, newest first, with what they hold (quotes left out).
pub fn parse_thread_page(html: &str) -> ThreadPage {
    let doc = Html::parse_document(html);
    let title = doc
        .select(&selector("meta[property=\"og:title\"]"))
        .next()
        .and_then(|m| m.value().attr("content"))
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty());
    let time = selector("time.u-dt");
    let body = selector("div.bbWrapper");
    let mut posts: Vec<Post> = doc
        .select(&selector("article.message--post"))
        .filter_map(|article| {
            let id = article
                .value()
                .attr("data-content")?
                .strip_prefix("post-")?
                .to_string();
            let created = article
                .select(&time)
                .next()
                .and_then(|t| t.value().attr("data-timestamp"))
                .and_then(|t| t.parse::<i64>().ok())
                .map(|seconds| seconds * 1000);
            let media = article
                .select(&body)
                .next()
                .map(post_media)
                .unwrap_or_default();
            Some(Post { id, created, media })
        })
        .collect();
    posts.reverse();
    ThreadPage { title, posts }
}

/// One group per media, newest post first, a post's media in order: on a forum a post
/// is not one item, each photo, video or link it holds is (a result, a card, a media of
/// the library), its picture the group's thumbnail. Each one's `origin_url` is its
/// post's link with the media's own fragment (`media_origin_url`): a person followed
/// remembers each media as seen, and the library records the post (a link's fragment is
/// dropped when parsed). Images download directly,
/// through the server (their host needs SimpCity as referer), and are their own
/// `thumbnail_request`; embedded videos and links are left to the request plugin of
/// their host (`Unprocessed`), a video marked as one, with its poster when its host is
/// known (`embed_poster`).
pub fn post_groups(page: &ThreadPage) -> Vec<RsGroupDownload> {
    page.posts
        .iter()
        .flat_map(|post| {
            post.media.iter().map(|media| {
                let origin_url = media_origin_url(&post.id, media.url());
                let request = match media {
                    Media::Image { url } => RsRequest {
                        url: url.clone(),
                        status: RsRequestStatus::FinalPrivate,
                        permanent: true,
                        referer: Some(site_url()),
                        kind: Some(RsFileType::Photo),
                        thumbnail: Some(site_image(url)),
                        title: page.title.clone(),
                        origin_url: Some(origin_url.clone()),
                        created: post.created,
                        ..Default::default()
                    },
                    Media::Video { url } => RsRequest {
                        url: url.clone(),
                        status: RsRequestStatus::Unprocessed,
                        referer: Some(site_url()),
                        kind: Some(RsFileType::Video),
                        title: page.title.clone(),
                        thumbnail: embed_poster(url).map(|url| Box::new(RsRequest::from_url(url))),
                        origin_url: Some(origin_url.clone()),
                        created: post.created,
                        ..Default::default()
                    },
                    Media::Link {
                        url,
                        title,
                        thumbnail,
                        site_thumbnail,
                    } => RsRequest {
                        url: url.clone(),
                        status: RsRequestStatus::Unprocessed,
                        referer: Some(site_url()),
                        // A bare link (no name, no picture) has no title: the server
                        // names it after the file it reads from the link when shown.
                        title: title.clone().or_else(|| {
                            (thumbnail.is_some() || site_thumbnail.is_some())
                                .then(|| page.title.clone())
                                .flatten()
                        }),
                        thumbnail: (thumbnail.as_deref())
                            .map(|url| Box::new(RsRequest::from_url(url)))
                            .or_else(|| site_thumbnail.as_deref().map(site_image)),
                        origin_url: Some(origin_url.clone()),
                        created: post.created,
                        ..Default::default()
                    },
                };
                RsGroupDownload {
                    group: false,
                    group_thumbnail: request.thumbnail.as_deref().cloned(),
                    requests: vec![request],
                    ..Default::default()
                }
            })
        })
        .collect()
}

/// A media's `origin_url`: its post's link, with a fragment that stays the same for the
/// media (a hash of its link in the post).
pub fn media_origin_url(post: &str, media_url: &str) -> String {
    // FNV-1a, 64 bits: stable across builds and versions, unlike `DefaultHasher`.
    let hash = media_url.bytes().fold(0xcbf29ce484222325u64, |hash, byte| {
        (hash ^ byte as u64).wrapping_mul(0x100000001b3)
    });
    format!("{}#media-{hash:016x}", post_url(post))
}
