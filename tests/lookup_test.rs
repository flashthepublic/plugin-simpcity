//! Calls the built plugin (`cargo build --release --target wasm32-unknown-unknown` first).

use extism::*;
use rs_plugin_common_interfaces::{
    lookup::{RsLookupMovie, RsLookupPerson, RsLookupQuery, RsLookupSourceResult, RsLookupWrapper},
    CredentialType, PluginCredential, RsLink, RsLinkType, RsRequestStatus,
};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PaginatedLookupSourceResult {
    result: RsLookupSourceResult,
    next_page_key: Option<String>,
}

fn build_plugin() -> Plugin {
    let wasm = Wasm::file("target/wasm32-unknown-unknown/release/plugin_simpcity.wasm");
    let manifest = Manifest::new([wasm]).with_allowed_host("*");
    Plugin::new(&manifest, [], true).expect("Failed to create plugin")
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

fn lookup(
    query: RsLookupQuery,
    credential: Option<PluginCredential>,
) -> Result<PaginatedLookupSourceResult, Error> {
    let input = serde_json::to_string(&RsLookupWrapper {
        query,
        credential,
        params: None,
    })
    .unwrap();
    let mut plugin = build_plugin();
    let output = plugin.call::<&str, &[u8]>("lookup", &input)?;
    Ok(serde_json::from_slice(output).expect("Failed to parse lookup answer"))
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

#[test]
fn a_thread_needs_the_login_cookie() {
    let error = lookup(person(Some(vec![thread("sample-name.12345")]), None), None)
        .expect_err("a lookup without cookie must fail");
    assert!(error.to_string().contains("login cookie"), "{error}");
}

/// Live: `SIMPCITY_COOKIE=<login cookie> SIMPCITY_THREAD=<name.12345> cargo test --test lookup_test -- --ignored`
#[test]
#[ignore]
fn live_latest_posts_of_a_thread() {
    let cookie = std::env::var("SIMPCITY_COOKIE").expect("SIMPCITY_COOKIE");
    let id = std::env::var("SIMPCITY_THREAD").expect("SIMPCITY_THREAD");
    let answer = lookup(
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
        let previous = lookup(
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
