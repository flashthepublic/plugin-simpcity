//! Calls the built plugin (`cargo build --release --target wasm32-unknown-unknown` first),
//! its `rs_http_request` calls answered by the test: a site of the test, or the real one
//! for the live test (the server's sessions aside).

use std::io::Read;

use base64::{engine::general_purpose::STANDARD, Engine};
use extism::*;
use rs_plugin_common_interfaces::{
    lookup::{RsLookupMovie, RsLookupPerson, RsLookupQuery, RsLookupSourceResult, RsLookupWrapper},
    CredentialType, PluginCredential, RsHttpRequest, RsHttpResponse, RsLink, RsLinkType,
    RsRequestStatus,
};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PaginatedLookupSourceResult {
    result: RsLookupSourceResult,
    next_page_key: Option<String>,
}

type Answer = Box<dyn Fn(&RsHttpRequest) -> RsHttpResponse + Send + Sync>;

/// What answers the plugin's HTTP calls, and the calls it made.
struct Site {
    answer: Answer,
    asked: Vec<RsHttpRequest>,
}

/// The server's `rs_http_request`, answered by the test's `Site`.
fn rs_http_request(
    plugin: &mut CurrentPlugin,
    inputs: &[Val],
    outputs: &mut [Val],
    site: UserData<Site>,
) -> Result<(), Error> {
    let input: Vec<u8> = plugin.memory_get_val(&inputs[0])?;
    let request: RsHttpRequest = serde_json::from_slice(&input)?;
    let site = site.get()?;
    let mut site = site.lock().unwrap();
    let response = (site.answer)(&request);
    site.asked.push(request);
    let output = plugin.memory_new(serde_json::to_vec(&response)?)?;
    outputs[0] = plugin.memory_to_val(output);
    Ok(())
}

fn plugin_with(site: &UserData<Site>) -> Plugin {
    let wasm = Wasm::file("target/wasm32-unknown-unknown/release/plugin_simpcity.wasm");
    let manifest = Manifest::new([wasm]);
    let function = Function::new(
        "rs_http_request",
        [PTR],
        [PTR],
        site.clone(),
        rs_http_request,
    );
    Plugin::new(&manifest, [function], true).expect("Failed to create plugin")
}

fn site(
    answer: impl Fn(&RsHttpRequest) -> RsHttpResponse + Send + Sync + 'static,
) -> UserData<Site> {
    UserData::new(Site {
        answer: Box::new(answer),
        asked: vec![],
    })
}

/// No network: a call is answered without answer.
fn build_plugin() -> Plugin {
    plugin_with(&site(|request| {
        RsHttpResponse::failed(&request.url, "no network in tests")
    }))
}

fn page_answer(status: u16, url: &str, html: &str) -> RsHttpResponse {
    RsHttpResponse {
        status,
        url: url.into(),
        headers: vec![("content-type".into(), "text/html; charset=utf-8".into())],
        body: STANDARD.encode(html),
        error: None,
    }
}

/// The real site, as the server would ask it without a session: redirects followed with
/// the request's headers (the server keeps its Cookie for hops of the same origin, which
/// are the only ones here; ureq would drop it).
fn live_answer(request: &RsHttpRequest) -> RsHttpResponse {
    let agent = ureq::AgentBuilder::new().redirects(0).build();
    let mut url = request.url.clone();
    let mut hops = 0;
    let response = loop {
        let mut call = agent.get(&url);
        for (name, value) in &request.headers {
            call = call.set(name, value);
        }
        let response = match call.call() {
            Ok(response) | Err(ureq::Error::Status(_, response)) => response,
            Err(error) => return RsHttpResponse::failed(&request.url, error.to_string()),
        };
        let location = response.header("location").map(str::to_string);
        match location {
            Some(location) if (300..400).contains(&response.status()) && hops < 10 => {
                hops += 1;
                url = url::Url::parse(&url)
                    .and_then(|base| base.join(&location))
                    .map(|next| next.to_string())
                    .unwrap_or(location);
            }
            _ => break response,
        }
    };
    let status = response.status();
    let mut body = vec![];
    if let Err(error) = response.into_reader().read_to_end(&mut body) {
        return RsHttpResponse::failed(&request.url, error.to_string());
    }
    RsHttpResponse {
        status,
        url,
        headers: vec![],
        body: STANDARD.encode(body),
        error: None,
    }
}

fn credential(cookie: &str) -> PluginCredential {
    PluginCredential {
        kind: CredentialType::Token,
        login: None,
        password: Some(cookie.into()),
        settings: serde_json::Value::Null,
        user_ref: None,
        refresh_token: None,
        expires: None,
    }
}

/// A lookup's answer, or its error and code.
type LookupAnswer = Result<PaginatedLookupSourceResult, (Error, i32)>;

fn lookup(query: RsLookupQuery, credential: Option<PluginCredential>) -> LookupAnswer {
    lookup_on(
        &site(|request| RsHttpResponse::failed(&request.url, "no network in tests")),
        query,
        credential,
    )
}

fn lookup_on(
    site: &UserData<Site>,
    query: RsLookupQuery,
    credential: Option<PluginCredential>,
) -> LookupAnswer {
    let input = serde_json::to_string(&RsLookupWrapper {
        query,
        credential,
        params: None,
    })
    .unwrap();
    let mut plugin = plugin_with(site);
    let output = plugin.call_get_error_code::<&str, &[u8]>("lookup", &input)?;
    Ok(serde_json::from_slice(output).expect("Failed to parse lookup answer"))
}

/// The calls the plugin made on `site`.
fn asked(site: &UserData<Site>) -> Vec<RsHttpRequest> {
    site.get().unwrap().lock().unwrap().asked.clone()
}

fn thread(id: &str) -> RsLink {
    RsLink {
        platform: "simpcity".into(),
        kind: Some(RsLinkType::Profile),
        id: id.into(),
        ..Default::default()
    }
}

fn person(socials: Option<Vec<RsLink>>, page_key: Option<String>) -> RsLookupQuery {
    RsLookupQuery::Person(RsLookupPerson {
        name: Some("Someone".into()),
        socials,
        page_key,
        ..Default::default()
    })
}

#[test]
fn infos_report_the_crate_version() {
    let mut plugin = build_plugin();
    let output = plugin
        .call::<&str, &[u8]>("infos", "")
        .expect("infos call failed");
    let info: serde_json::Value = serde_json::from_slice(output).unwrap();
    assert_eq!(info["name"], "SimpCity");
    assert_eq!(
        info["version"],
        env!("CARGO_PKG_VERSION_MINOR").parse::<u16>().unwrap()
    );
    assert_eq!(
        info["capabilities"],
        serde_json::json!(["urlParser", "lookup"])
    );
    // The server adds its SimpCity session to the calls to these.
    assert_eq!(
        info["domains"],
        serde_json::json!(["simpcity.cr", "simpcity.su"])
    );
}

#[test]
fn parse_and_expand() {
    let mut plugin = build_plugin();
    let output = plugin
        .call::<&str, &[u8]>(
            "parse",
            "https://simpcity.su/threads/sample-name.12345/page-2",
        )
        .expect("parse call failed");
    let link: RsLink = serde_json::from_slice(output).unwrap();
    assert_eq!(
        link,
        RsLink {
            plugin: Some("lamruil".into()),
            ..thread("sample-name.12345")
        }
    );

    let input = serde_json::to_string(&link).unwrap();
    let output = plugin
        .call::<&str, &str>("expand", &input)
        .expect("expand call failed");
    assert_eq!(output, "https://simpcity.cr/threads/sample-name.12345/");

    assert!(plugin
        .call::<&str, &[u8]>("parse", "https://example.com/threads/x.1/")
        .is_err());
}

#[test]
fn only_a_person_with_a_simpcity_thread_applies() {
    let movie = RsLookupQuery::Movie(RsLookupMovie {
        name: Some("A movie".into()),
        ..Default::default()
    });
    let instagram = RsLink {
        platform: "instagram".into(),
        kind: Some(RsLinkType::Profile),
        id: "someone".into(),
        ..Default::default()
    };
    for query in [
        movie,
        person(None, None),
        person(Some(vec![instagram]), None),
    ] {
        let answer = lookup(query, None).expect("lookup failed");
        assert!(matches!(answer.result, RsLookupSourceResult::NotApplicable));
        assert_eq!(answer.next_page_key, None);
    }
}

/// A thread page with one post holding one image.
const THREAD_PAGE: &str = r#"<!DOCTYPE html><html data-template="thread_view" data-logged-in="true"><head>
<meta property="og:title" content="OnlyFans - Sample Name" /></head><body>
<article class="message message--post" data-content="post-7"><header class="message-attribution"><time class="u-dt" data-timestamp="1797000000">now</time></header>
<div class="bbWrapper"><img src="https://images.example/one.jpg" class="bbImage " /></div></article>
</body></html>"#;

const LOGIN_PAGE: &str = r#"<!DOCTYPE html><html id="XF" data-template="login" data-logged-in="false"><head><title>Log in | SimpCity Forums</title></head><body></body></html>"#;

fn sample_person() -> RsLookupQuery {
    person(Some(vec![thread("sample-name.12345")]), None)
}

fn header<'a>(request: &'a RsHttpRequest, name: &str) -> Option<&'a str> {
    request
        .headers
        .iter()
        .find(|(header, _)| header.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

#[test]
fn the_latest_page_is_read_in_one_call_with_the_cookie() {
    let site = site(|request| {
        page_answer(
            200,
            &request.url.replace("/latest", "/page-3#post-7"),
            THREAD_PAGE,
        )
    });
    let answer = lookup_on(&site, sample_person(), Some(credential("abc"))).expect("lookup failed");
    let RsLookupSourceResult::GroupRequest(groups) = answer.result else {
        panic!("no posts: {:?}", answer.result);
    };
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].requests[0].url, "https://images.example/one.jpg");
    // The page the latest link redirected to is the first of the results.
    assert_eq!(answer.next_page_key.as_deref(), Some("2"));

    let asked = asked(&site);
    assert_eq!(asked.len(), 1);
    assert_eq!(
        asked[0].url,
        "https://simpcity.cr/threads/sample-name.12345/latest"
    );
    assert_eq!(
        header(&asked[0], "Cookie"),
        Some("yMziCv8BrCZz1o7_user=abc")
    );
}

#[test]
fn without_a_cookie_the_server_session_may_sign_the_call_in() {
    let site = site(|request| page_answer(200, &request.url, THREAD_PAGE));
    let answer = lookup_on(&site, sample_person(), None).expect("lookup failed");
    assert!(matches!(
        answer.result,
        RsLookupSourceResult::GroupRequest(_)
    ));
    assert_eq!(answer.next_page_key, None);
    assert_eq!(header(&asked(&site)[0], "Cookie"), None);
}

#[test]
fn only_the_sign_in_page_is_a_refused_sign_in() {
    let refused = |status, html: &'static str| {
        let site = site(move |request| page_answer(status, &request.url, html));
        lookup_on(&site, sample_person(), Some(credential("abc")))
            .expect_err("the lookup must fail")
    };

    let (error, code) = refused(403, LOGIN_PAGE);
    assert_eq!(code, 401, "{error}");
    assert!(error.to_string().contains("sign in"), "{error}");

    // A block or a rate limit says nothing of the cookie.
    let (error, code) = refused(403, "<html><body>Forbidden</body></html>");
    assert_eq!(code, 502, "{error}");
    let (_, code) = refused(401, "<html><body>Unauthorized</body></html>");
    assert_eq!(code, 502);
    let (_, code) = refused(429, "");
    assert_eq!(code, 429);
}

#[test]
fn a_check_page_asks_a_person_to_pass_it() {
    let site = site(|request| {
        page_answer(
            403,
            &request.url,
            r#"<html><head><title>Just a moment...</title></head><body><script src="/cdn-cgi/challenge-platform/h/g/orchestrate/chl_page/v1"></script></body></html>"#,
        )
    });
    let (error, code) = lookup_on(&site, sample_person(), None).expect_err("the lookup must fail");
    assert_eq!(code, 428);
    assert!(
        error
            .to_string()
            .contains("https://simpcity.cr/threads/sample-name.12345/latest"),
        "{error}"
    );
}

#[test]
fn a_call_without_answer_fails_the_lookup() {
    let (error, code) =
        lookup(sample_person(), Some(credential("abc"))).expect_err("the lookup must fail");
    assert_eq!(code, 503);
    assert!(error.to_string().contains("no network in tests"), "{error}");
}

/// Live: `SIMPCITY_COOKIE=<login cookie> SIMPCITY_THREAD=<name.12345> cargo test --test lookup_test -- --ignored`
#[test]
#[ignore]
fn live_latest_posts_of_a_thread() {
    let cookie = std::env::var("SIMPCITY_COOKIE").expect("SIMPCITY_COOKIE");
    let id = std::env::var("SIMPCITY_THREAD").expect("SIMPCITY_THREAD");
    let live = site(live_answer);
    let answer = lookup_on(
        &live,
        person(Some(vec![thread(&id)]), None),
        Some(credential(&cookie)),
    )
    .expect("lookup failed");
    let RsLookupSourceResult::GroupRequest(groups) = answer.result else {
        panic!("no posts: {:?}", answer.result);
    };
    println!("next page: {:?}", answer.next_page_key);
    for group in &groups {
        println!(
            "{:?} {:?}",
            group.requests[0].origin_url,
            group.group_thumbnail.as_ref().map(|t| &t.url)
        );
        for request in &group.requests {
            println!(
                "   {:?} {} {:?}",
                request.status, request.url, request.title
            );
        }
    }
    assert!(groups
        .iter()
        .flat_map(|g| &g.requests)
        .all(|r| r.origin_url.is_some() && r.created.is_some()));
    let dates: Vec<i64> = groups
        .iter()
        .map(|g| g.requests[0].created.unwrap())
        .collect();
    assert!(dates.windows(2).all(|w| w[0] >= w[1]), "newest first");
    assert!(groups
        .iter()
        .flat_map(|g| &g.requests)
        .any(|r| r.status == RsRequestStatus::FinalPrivate));

    if let Some(key) = answer.next_page_key {
        let previous = lookup_on(
            &live,
            person(Some(vec![thread(&id)]), Some(key)),
            Some(credential(&cookie)),
        )
        .expect("previous page failed");
        assert!(matches!(
            previous.result,
            RsLookupSourceResult::GroupRequest(_)
        ));
    }
}
