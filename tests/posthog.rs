use laravel::Application;
use laravel::config::Env;
use laravel::http::client;
use laravel_rust_posthog::{PostHog, PostHogConfig, PostHogError};
use serde_json::{Value, json};

fn posthog() -> PostHog {
    PostHog::new(PostHogConfig {
        host: "https://eu.posthog.com/".into(),
        project_api_key: "phc_pub".into(),
        personal_api_key: "phx_secret".into(),
        project_id: "7".into(),
        ..PostHogConfig::default()
    })
}

#[tokio::test]
async fn capture_and_flags() {
    Application::configure()
        .replace_env(Env::default())
        .create()
        .scope(async || {
            let http = client::fake()
                .with(
                    "eu.posthog.com/decide*",
                    json!({ "featureFlags": { "beta": true, "checkout": "variant-b", "old": false } }),
                )
                .with("*", json!({ "status": 1 }));
            let ph = posthog();
            ph.identify("u1", json!({ "email": "a@b.c" })).await.unwrap();
            assert!(ph.is_feature_enabled("beta", "u1", None).await.unwrap());
            assert!(ph.is_feature_enabled("checkout", "u1", None).await.unwrap());
            assert!(!ph.is_feature_enabled("old", "u1", None).await.unwrap());
            assert!(!ph.is_feature_enabled("missing", "u1", None).await.unwrap());

            let sent = http.sent();
            assert_eq!(sent[0].url(), "https://eu.posthog.com/capture/");
            let body: Value = sent[0].json().unwrap();
            assert_eq!(body["api_key"], "phc_pub");
            assert_eq!(body["event"], "$identify");
            assert_eq!(body["properties"]["$set"]["email"], "a@b.c");
            assert_eq!(sent[0].header("authorization"), None);
            assert_eq!(sent[1].url(), "https://eu.posthog.com/decide?v=3");
        })
        .await;
}

#[tokio::test]
async fn project_api_and_errors() {
    Application::configure()
        .replace_env(Env::default())
        .create()
        .scope(async || {
            let http = client::fake()
                .with(
                    "*/query/",
                    client::response()
                        .status(400)
                        .json(json!({ "detail": "Syntax error" })),
                )
                .with("*", json!({ "results": [] }));
            let ph = posthog();
            ph.persons(Some("u1")).await.unwrap();
            let Err(PostHogError::Api {
                status, message, ..
            }) = ph.query("SELEC 1").await
            else {
                panic!("expected an API error");
            };
            assert_eq!((status, message.as_str()), (400, "Syntax error"));

            let sent = http.sent();
            assert_eq!(
                sent[0].url(),
                "https://eu.posthog.com/api/projects/7/persons/?distinct_id=u1"
            );
            assert_eq!(sent[0].header("authorization"), Some("Bearer phx_secret"));
            let body: Value = sent[1].json().unwrap();
            assert_eq!(body["query"]["kind"], "HogQLQuery");
        })
        .await;
}
