![Laravel Rust PostHog](banners/laravel-rust-posthog.png)

# Laravel Rust PostHog

[![Release](https://img.shields.io/github/v/release/jeffersongoncalves/laravel-rust-posthog?style=flat-square)](https://github.com/jeffersongoncalves/laravel-rust-posthog/releases)
[![Tests](https://img.shields.io/github/actions/workflow/status/jeffersongoncalves/laravel-rust-posthog/tests.yml?branch=main&label=tests&style=flat-square)](https://github.com/jeffersongoncalves/laravel-rust-posthog/actions/workflows/tests.yml)
[![License](https://img.shields.io/github/license/jeffersongoncalves/laravel-rust-posthog?style=flat-square)](LICENSE.md)

PostHog client for [Laravel for Rust](https://laravel.com/rust). It covers:

- event capture, single and batch, plus identify and alias;
- feature flags;
- the project API: persons, HogQL queries, insights and session recordings.

Built on the framework's HTTP client — `laravel::http::client::fake()` works in your tests.

Rust port of [jeffersongoncalves/laravel-posthog](https://github.com/jeffersongoncalves/laravel-posthog).

> Laravel for Rust is in beta (0.x). This crate follows it and may break with it until 1.0.

## Installation

```toml
[dependencies]
laravel-rust-posthog = { git = "https://github.com/jeffersongoncalves/laravel-rust-posthog" }
```

```rust
Application::configure()
    .with_providers(|providers| {
        providers.add(laravel_rust_posthog::PostHogServiceProvider);
    })
```

## Configuration

| Env | Default | Meaning |
|---|---|---|
| `POSTHOG_HOST` | `https://app.posthog.com` | Your instance (`https://eu.posthog.com`, self-hosted, ...) |
| `POSTHOG_PROJECT_API_KEY` | — | Public project key (`phc_...`), for capture and flags |
| `POSTHOG_PERSONAL_API_KEY` | — | Personal API key (`phx_...`), for the project API |
| `POSTHOG_PROJECT_ID` | — | Project id, for the project API |
| `POSTHOG_TIMEOUT` | `10` | Request timeout in seconds |

## Usage

```rust
use laravel::container::Inject;
use laravel_rust_posthog::{PostHog, PostHogError};
use serde_json::json;

async fn example(posthog: Inject<PostHog>) -> Result<(), PostHogError> {
    posthog.capture("signup", "user-1", json!({ "plan": "pro" })).await?;
    posthog.batch(vec![json!({ "event": "view", "distinct_id": "user-1", "properties": {} })]).await?;
    posthog.identify("user-1", json!({ "email": "taylor@example.com" })).await?;
    posthog.alias("user-1", "anon-123").await?;

    if posthog.is_feature_enabled("new-checkout", "user-1", None).await? {
        // ...
    }
    let variant = posthog.feature_flag("checkout", "user-1", Some(json!({ "company": "acme" }))).await?;

    posthog.persons(Some("user-1")).await?;
    posthog.query("SELECT count() FROM events").await?;
    posthog.insights(&[("limit", "10".into())]).await?;
    posthog.session_recordings(&[]).await?;
    Ok(())
}
```

`is_feature_enabled` is `true` for an enabled flag or any variant. Every call returns PostHog's JSON as `serde_json::Value`.

Errors:

- `Api { status, message, body }`: PostHog answered with an error status. `message` comes from `detail`, `message` or `error`, and `body` holds the whole JSON.
- `Http`: the request itself failed.

## Testing

```bash
cargo test
```

## License

The MIT License (MIT). See [LICENSE](LICENSE.md).
