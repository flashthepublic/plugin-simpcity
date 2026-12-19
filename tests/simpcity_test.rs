#[allow(dead_code)]
#[path = "../src/simpcity.rs"]
mod simpcity;

use rs_plugin_common_interfaces::{
    request::RsGroupDownload, RsFileType, RsLink, RsLinkType, RsRequest, RsRequestStatus,
};
use simpcity::{
    embed_poster, expand_link, latest_url, media_origin_url, next_page_key, page_answer,
    page_of_url, parse_page_key, parse_thread_page, parse_url, post_groups, thread_from_socials,
    thread_url, Media, PageAnswer,
};

// region: links

#[test]
fn a_thread_on_every_domain_gives_the_same_link() {
    for url in [
        "https://simpcity.su/threads/sample-name.12345/page-42#post-3013549",
        "https://www.simpcity.su/threads/sample-name.12345/",
        "https://simpcity.cr/threads/sample-name.12345/?order=reaction_score",
        "https://www.simpcity.cr/threads/sample-name.12345",
        "https://simpcity.cr/threads/sample-name.12345/post-678",
    ] {
        let link = parse_url(url).expect(url);
        assert_eq!(link.platform, "simpcity", "{url}");
        assert_eq!(link.kind, Some(RsLinkType::Profile), "{url}");
        assert_eq!(link.id, "sample-name.12345", "{url}");
        assert_eq!(link.user, None, "{url}");
    }
}

#[test]
fn a_post_is_a_post_link() {
    for url in [
        "https://simpcity.su/posts/678/",
        "https://simpcity.cr/posts/678",
    ] {
        let link = parse_url(url).expect(url);
        assert_eq!(link.kind, Some(RsLinkType::Post), "{url}");
        assert_eq!(link.id, "678", "{url}");
        assert_eq!(
            expand_link(&link).as_deref(),
            Some("https://simpcity.cr/posts/678/")
        );
    }
}

#[test]
fn links_expand_to_the_current_domain() {
    let link = parse_url("https://simpcity.su/threads/sample-name.12345/page-42").unwrap();
    assert_eq!(
        expand_link(&link).as_deref(),
        Some("https://simpcity.cr/threads/sample-name.12345/")
    );
}

#[test]
fn a_link_saved_by_nsurl_expands() {
    let link = RsLink {
        platform: "simpcity".into(),
        kind: Some(RsLinkType::Profile),
        id: "sample-name.12345".into(),
        plugin: Some("lamruil".into()),
        ..Default::default()
    };
    assert_eq!(
        expand_link(&link).as_deref(),
        Some("https://simpcity.cr/threads/sample-name.12345/")
    );
}

#[test]
fn other_urls_are_not_parsed() {
    for url in [
        "https://simpcity.cr/",
        "https://simpcity.cr/forums/some-forum.7/",
        "https://simpcity.cr/threads/",
        "https://simpcity.cr/posts/abc/",
        "https://simpcityopen.com/threads/sample-name.12345/",
        "https://forums.socialmediagirls.com/threads/sample-name.12345/",
        "not a url",
    ] {
        assert_eq!(parse_url(url), None, "{url}");
    }
}

#[test]
fn other_links_are_not_expanded() {
    for link in [
        RsLink {
            platform: "simpcity".into(),
            kind: Some(RsLinkType::Video),
            id: "1".into(),
            ..Default::default()
        },
        RsLink {
            platform: "socialmediagirls".into(),
            kind: Some(RsLinkType::Profile),
            id: "sample-name.12345".into(),
            ..Default::default()
        },
    ] {
        assert_eq!(expand_link(&link), None);
    }
}

#[test]
fn the_thread_is_the_first_simpcity_thread_link() {
    let socials = vec![
        RsLink {
            platform: "instagram".into(),
            kind: Some(RsLinkType::Profile),
            id: "someone".into(),
            ..Default::default()
        },
        parse_url("https://simpcity.cr/posts/678/").unwrap(),
        parse_url("https://simpcity.su/threads/sample-name.12345/").unwrap(),
    ];
    assert_eq!(
        thread_from_socials(Some(&socials)).as_deref(),
        Some("sample-name.12345")
    );
    assert_eq!(thread_from_socials(Some(&socials[..2])), None);
    assert_eq!(thread_from_socials(None), None);
}

// endregion

#[test]
fn pages_go_from_the_newest_back() {
    assert_eq!(thread_url("t.1", 1), "https://simpcity.cr/threads/t.1/");
    assert_eq!(
        thread_url("t.1", 7),
        "https://simpcity.cr/threads/t.1/page-7"
    );
    assert_eq!(next_page_key(7).as_deref(), Some("6"));
    assert_eq!(next_page_key(1), None);
    assert_eq!(parse_page_key("6"), Some(6));
    assert_eq!(parse_page_key("0"), None);
    assert_eq!(parse_page_key("x"), None);
}

// region: thread pages

/// A post as SimpCity renders it (XenForo), around `body`.
fn post(id: u64, timestamp: i64, body: &str) -> String {
    format!(
        r#"<article class="message message--post js-post js-inlineModContainer" data-author="someone" data-content="post-{id}" id="js-post-{id}">
  <div class="message-inner"><div class="message-cell message-cell--main">
    <header class="message-attribution"><a href="/threads/sample-name.12345/post-{id}" rel="nofollow"><time class="u-dt" dir="auto" datetime="2026-12-11T15:58:58+0100" data-timestamp="{timestamp}">10 mins ago</time></a></header>
    <div class="message-content js-messageContent"><article class="message-body js-selectToQuote"><div itemprop="text">
      <div class="bbWrapper">{body}</div>
    </div><div class="js-selectToQuoteEnd">&nbsp;</div></article></div>
    <footer class="message-footer"><a href="https://simpcity.cr/members/someone.1/">someone</a></footer>
  </div></div>
</article>"#
    )
}

fn page(pages: &[u32], posts: &[String]) -> String {
    let nav: String = pages
        .iter()
        .map(|p| {
            format!(r#"<li class="pageNav-page "><a href="/threads/sample-name.12345/page-{p}">{p}</a></li>"#)
        })
        .collect();
    format!(
        r#"<!DOCTYPE html><html data-logged-in="true"><head>
<meta property="og:title" content="OnlyFans - Sample Name" />
<link rel="canonical" href="https://simpcity.cr/threads/sample-name.12345/" />
</head><body>
<div class="pageNav"><ul class="pageNav-main">{nav}</ul></div>
<div class="block-body js-replyNewMessageContainer">{}</div>
</body></html>"#,
        posts.join("\n")
    )
}

const IMAGE_POST: &str = r#"<a href="https://imagehost.example/img/aaa" target="_blank" class="link link--external" rel="noopener"><img src="https://simp6.cuckcapital.cr/images4/one.jpg" data-url="https://simp6.cuckcapital.cr/images4/one.jpg" class="bbImage " loading="lazy" /></a>
<a href="https://imagehost.example/img/bbb" target="_blank" class="link link--external" rel="noopener"><img src="https://simp6.cuckcapital.cr/images4/two.jpg" data-url="https://simp6.cuckcapital.cr/images4/two.jpg" class="bbImage " loading="lazy" /></a>
<a href="https://imagehost.example/img/ccc" target="_blank" class="link link--external" rel="noopener"><img src="https://simp6.cuckcapital.cr/panda/th/three.png" data-url="https://simp6.cuckcapital.cr/panda/th/three.png" class="bbImage " loading="lazy" /></a>
<img src="data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP" class="smilie smilie--sprite" alt=":)" />
<iframe class="saint-iframe" src="https://videohost.example/embed/vid1" height="auto" width="auto" loading="lazy" allow="fullscreen;"></iframe>"#;

const LINK_POST: &str = r#"<h3 class="bbHeading">Sample Name - a video</h3>
<div class="bbCodeBlock bbCodeBlock--unfurl js-unfurl fauxBlockLink" data-unfurl="true" data-url="https://filehost.example/d/file1" data-host="filehost.example">
  <div class="contentRow"><div class="contentRow-figure"><img src="https://filehost.example/t/thumb1" loading="lazy" alt="filehost.example" class="bbCodeBlockUnfurl-image" /></div>
  <div class="contentRow-main"><h3 class="contentRow-header js-unfurl-title"><a href="https://filehost.example/d/file1" class="link link--external fauxBlockLink-blockLink" target="_blank" rel="nofollow ugc noopener"> sample video.mp4 </a></h3>
  <div class="contentRow-minor"><span class="js-unfurl-favicon"><img src="https://filehost.example/favicon.ico" class="bbCodeBlockUnfurl-icon" /></span> filehost.example</div></div></div>
</div>
<a href="https://other.example/v/2" target="_blank" class="link link--external" rel="nofollow ugc noopener">https://other.example/v/2</a>
<a href="/threads/other.2/" class="link link--internal">another thread</a>"#;

const QUOTE_POST: &str = r#"<blockquote class="bbCodeBlock bbCodeBlock--expandable bbCodeBlock--quote js-expandWatch">
  <div class="bbCodeBlock-content"><div class="bbCodeBlock-expandContent js-expandContent">
    <img src="https://simp6.cuckcapital.cr/images4/one.jpg" class="bbImage " />
    <a href="https://other.example/v/2" class="link link--external">quoted</a>
  </div></div>
</blockquote>
Thanks!"#;

fn sample_page() -> String {
    page(
        &[1, 2, 3, 7],
        &[
            post(100, 1_797_000_000, IMAGE_POST),
            post(101, 1_797_000_100, QUOTE_POST),
            post(102, 1_797_001_138, LINK_POST),
        ],
    )
}

#[test]
fn the_latest_posts_are_on_the_page_latest_redirects_to() {
    assert_eq!(latest_url("t.1"), "https://simpcity.cr/threads/t.1/latest");
    assert_eq!(
        page_of_url("https://simpcity.cr/threads/t.1/page-8#post-54076023"),
        8
    );
    assert_eq!(page_of_url("https://simpcity.cr/threads/t.1/#post-5"), 1);
    assert_eq!(page_of_url("https://simpcity.cr/threads/t.1/page-0"), 1);
    assert_eq!(page_of_url("not a link"), 1);
}

/// SimpCity's sign-in page, as it answers a thread to a guest (403) or after a redirect.
const LOGIN_PAGE: &str = r#"<!DOCTYPE html><html id="XF" lang="en-US" dir="LTR" data-xf="2.3" data-app="public" data-template="login" data-container-key="" data-content-key="" data-logged-in="false"><head><title>Log in | SimpCity Forums</title></head><body><h1>Log in</h1></body></html>"#;

const CHECK_PAGE: &str = r#"<!DOCTYPE html><html lang="en-US"><head><title>Just a moment...</title></head><body><script src="/cdn-cgi/challenge-platform/h/g/orchestrate/chl_page/v1"></script></body></html>"#;

#[test]
fn only_the_sign_in_page_asks_to_sign_in() {
    assert_eq!(page_answer(200, &sample_page()), PageAnswer::Page);
    assert_eq!(page_answer(403, LOGIN_PAGE), PageAnswer::SignIn);
    assert_eq!(page_answer(200, LOGIN_PAGE), PageAnswer::SignIn);
    assert_eq!(page_answer(401, LOGIN_PAGE), PageAnswer::SignIn);
    // A 403 that isn't the sign-in page (a block, a rate limit) says nothing of it.
    assert_eq!(
        page_answer(403, "<html><body>Forbidden</body></html>"),
        PageAnswer::Failed
    );
    assert_eq!(page_answer(401, ""), PageAnswer::Failed);
    assert_eq!(page_answer(403, CHECK_PAGE), PageAnswer::Check);
    assert_eq!(page_answer(503, CHECK_PAGE), PageAnswer::Check);
    assert_eq!(page_answer(404, ""), PageAnswer::NotFound);
    assert_eq!(page_answer(429, ""), PageAnswer::RateLimited);
    assert_eq!(page_answer(500, ""), PageAnswer::Failed);
}

#[test]
fn a_post_quoting_the_markers_is_a_page() {
    let quoting = page(
        &[],
        &[post(
            1,
            1_797_000_000,
            "data-template=&quot;login&quot; and /cdn-cgi/challenge-platform/",
        )],
    );
    assert_eq!(page_answer(200, &quoting), PageAnswer::Page);
}

#[test]
fn posts_are_read_newest_first_without_quotes() {
    let thread = parse_thread_page(&sample_page());
    assert_eq!(thread.title.as_deref(), Some("OnlyFans - Sample Name"));
    let ids: Vec<&str> = thread.posts.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["102", "101", "100"]);
    assert_eq!(thread.posts[0].created, Some(1_797_001_138_000));

    assert_eq!(
        thread.posts[0].media,
        [
            Media::Link {
                url: "https://filehost.example/d/file1".into(),
                title: Some("sample video.mp4".into()),
                thumbnail: Some("https://filehost.example/t/thumb1".into()),
                site_thumbnail: None,
            },
            Media::Link {
                url: "https://other.example/v/2".into(),
                title: None,
                thumbnail: None,
                site_thumbnail: None,
            },
        ]
    );
    assert_eq!(thread.posts[1].media, []);
    assert_eq!(
        thread.posts[2].media,
        [
            Media::Image {
                url: "https://simp6.cuckcapital.cr/images4/one.jpg".into()
            },
            Media::Image {
                url: "https://simp6.cuckcapital.cr/images4/two.jpg".into()
            },
            // A thumbnail: the image host's page is taken instead, the thumbnail kept.
            Media::Link {
                url: "https://imagehost.example/img/ccc".into(),
                title: None,
                thumbnail: None,
                site_thumbnail: Some("https://simp6.cuckcapital.cr/panda/th/three.png".into()),
            },
            Media::Video {
                url: "https://videohost.example/embed/vid1".into(),
            },
        ]
    );
}

/// The post of a media's `origin_url`: the link before its media's fragment.
fn post_of(request: &RsRequest) -> Option<&str> {
    let origin = request.origin_url.as_deref()?;
    let (post, fragment) = origin.split_once('#')?;
    assert!(fragment.starts_with("media-"), "{origin}");
    Some(post)
}

/// The groups, one per media, gathered back by post in order: each group holds one
/// media, its own thumbnail as the group's.
fn by_post(groups: Vec<RsGroupDownload>) -> Vec<RsGroupDownload> {
    let mut posts: Vec<RsGroupDownload> = vec![];
    for group in groups {
        assert!(!group.group);
        let [request] = group.requests.as_slice() else {
            panic!("one media per group: {:?}", group.requests);
        };
        assert_eq!(group.group_thumbnail.as_ref(), request.thumbnail.as_deref());
        let post = post_of(request).map(str::to_string);
        match posts.last_mut() {
            Some(last) if post_of(&last.requests[0]).map(str::to_string) == post => {
                last.group_thumbnail = last.group_thumbnail.take().or(group.group_thumbnail);
                last.requests.push(request.clone());
            }
            _ => posts.push(group),
        }
    }
    posts
}

#[test]
fn each_media_is_a_group_of_its_own_remembered_apart_as_its_post() {
    let groups = post_groups(&parse_thread_page(&sample_page()));
    assert!(groups.iter().all(|g| g.requests.len() == 1));
    let origins: Vec<&str> = (groups.iter())
        .map(|g| g.requests[0].origin_url.as_deref().unwrap())
        .collect();
    let mut distinct = origins.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(distinct.len(), groups.len());
    assert_eq!(
        origins[0],
        media_origin_url("102", &groups[0].requests[0].url)
    );
    // The library records the post: a link's fragment is dropped when parsed.
    assert_eq!(
        parse_url(origins[0]),
        parse_url("https://simpcity.cr/posts/102/")
    );
}

#[test]
fn each_post_with_media_is_a_group() {
    let groups = by_post(post_groups(&parse_thread_page(&sample_page())));
    assert_eq!(groups.len(), 2);

    let links = &groups[0];
    assert!(!links.group);
    assert_eq!(
        links.group_thumbnail,
        Some(RsRequest::from_url("https://filehost.example/t/thumb1"))
    );
    let video = &links.requests[0];
    assert_eq!(video.url, "https://filehost.example/d/file1");
    assert_eq!(video.status, RsRequestStatus::Unprocessed);
    assert_eq!(video.title.as_deref(), Some("sample video.mp4"));
    assert_eq!(post_of(video), Some("https://simpcity.cr/posts/102/"));
    assert_eq!(video.created, Some(1_797_001_138_000));
    // A bare link has no title: the server names it after the file it reads.
    assert_eq!(links.requests[1].title, None);
    assert_eq!(links.requests[1].thumbnail, None);

    let images = &groups[1];
    assert_eq!(images.requests.len(), 4);
    let page_link = &images.requests[2];
    assert_eq!(page_link.status, RsRequestStatus::Unprocessed);
    let thumbnail = page_link.thumbnail.as_deref().unwrap();
    assert_eq!(
        thumbnail.url,
        "https://simp6.cuckcapital.cr/panda/th/three.png"
    );
    assert_eq!(thumbnail.referer.as_deref(), Some("https://simpcity.cr/"));
    assert_eq!(page_link.title.as_deref(), Some("OnlyFans - Sample Name"));
    // An embed is a video to resolve, with no thumbnail from an unknown host.
    let embed = &images.requests[3];
    assert_eq!(embed.status, RsRequestStatus::Unprocessed);
    assert_eq!(embed.kind, Some(RsFileType::Video));
    assert_eq!(embed.thumbnail, None);
    let image = &images.requests[0];
    assert_eq!(image.url, "https://simp6.cuckcapital.cr/images4/one.jpg");
    assert_eq!(image.status, RsRequestStatus::FinalPrivate);
    assert!(image.permanent);
    assert_eq!(image.referer.as_deref(), Some("https://simpcity.cr/"));
    assert_eq!(image.kind, Some(RsFileType::Photo));
    // Its thumbnail is itself, through the server (it needs the referer).
    let thumbnail = image.thumbnail.as_deref().unwrap();
    assert_eq!(thumbnail.url, image.url);
    assert_eq!(thumbnail.status, RsRequestStatus::FinalPrivate);
    assert_eq!(thumbnail.referer.as_deref(), Some("https://simpcity.cr/"));
    assert_eq!(post_of(image), Some("https://simpcity.cr/posts/100/"));
    // The group's is the first of its requests'.
    assert_eq!(images.group_thumbnail.as_ref(), Some(thumbnail));
}

#[test]
fn a_turbo_embed_has_its_poster() {
    assert_eq!(
        embed_poster("https://turbo.cr/embed/abc_D-9").as_deref(),
        Some("https://static.scdn.st/6049fd43-838b-492d-a20a-9aead716dfe7/thumbs/abc_D-9.jpg")
    );
    assert_eq!(embed_poster("https://videohost.example/embed/vid1"), None);
    assert_eq!(embed_poster("https://turbo.cr/a/album"), None);
}

// endregion

/// A preview the forum made of a file host's page: its name, no picture.
const HOST_PAGE_POST: &str = r#"<div class="bbCodeBlock bbCodeBlock--unfurl js-unfurl fauxBlockLink" data-unfurl="true" data-url="https://filehost.example/d/folder1" data-host="filehost.example">
  <div class="contentRow"><div class="contentRow-main"><h3 class="contentRow-header js-unfurl-title"><a href="https://filehost.example/d/folder1" class="link link--external fauxBlockLink-blockLink" target="_blank" rel="nofollow ugc noopener">Filehost - Cloud Storage</a></h3>
  <div class="contentRow-minor"><span class="js-unfurl-favicon"><img src="https://filehost.example/favicon.ico" class="bbCodeBlockUnfurl-icon" /></span> filehost.example</div></div></div>
</div>"#;

#[test]
fn a_preview_without_picture_gives_no_title() {
    let thread = parse_thread_page(&page(&[1], &[post(103, 1_797_002_000, HOST_PAGE_POST)]));
    assert_eq!(
        thread.posts[0].media,
        [Media::Link {
            url: "https://filehost.example/d/folder1".into(),
            title: None,
            thumbnail: None,
            site_thumbnail: None,
        }]
    );
    // A bare link: the server names it after the file it reads from the link.
    let groups = post_groups(&thread);
    assert_eq!(groups[0].requests[0].title, None);
}
