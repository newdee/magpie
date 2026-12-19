//! GitHub REST client: starred list + README fetch with ETag caching.

use anyhow::{anyhow, bail, Result};
use reqwest::header::{HeaderMap, HeaderValue, ACCEPT, AUTHORIZATION, ETAG, IF_NONE_MATCH};
use reqwest::StatusCode;
use serde::Deserialize;

use crate::db::Repo;

const API: &str = "https://api.github.com";
const PER_PAGE: usize = 100;
const MAX_PAGES: usize = 200; // 20k stars guard

pub struct GithubClient {
    http: reqwest::Client,
    token: String,
}

#[derive(Deserialize)]
struct StarredItem {
    starred_at: String,
    repo: ApiRepo,
}

#[derive(Deserialize)]
struct ApiRepo {
    id: i64,
    full_name: String,
    description: Option<String>,
    language: Option<String>,
    #[serde(default)]
    topics: Vec<String>,
    stargazers_count: i64,
    html_url: String,
    homepage: Option<String>,
    #[serde(default)]
    archived: bool,
    #[serde(default)]
    fork: bool,
    pushed_at: Option<String>,
}

/// GitHub answered 401: the token was revoked, expired or mistyped. Every
/// request maps that status to this one error, so a caller can tell it from
/// a network or rate-limit failure and ask for a new token instead of
/// retrying with the old one.
#[derive(Debug)]
pub struct TokenRejected;

impl std::fmt::Display for TokenRejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("GitHub rejected the token (401): it was revoked or has expired")
    }
}

impl std::error::Error for TokenRejected {}

/// Whether `e`, or an error it wraps, is GitHub turning the token down.
pub fn is_token_rejected(e: &anyhow::Error) -> bool {
    e.chain().any(|c| c.is::<TokenRejected>())
}

pub enum ReadmeResult {
    /// New content + its ETag.
    Fresh(String, Option<String>),
    /// 304 — cached copy still valid.
    NotModified,
    /// Repo has no README (404).
    Missing,
}

impl GithubClient {
    pub fn new(token: &str) -> Result<Self> {
        let http = reqwest::Client::builder()
            .user_agent("magpie")
            .build()?;
        Ok(Self {
            http,
            token: token.trim().to_string(),
        })
    }

    fn auth_headers(&self, accept: &str) -> Result<HeaderMap> {
        let mut h = HeaderMap::new();
        h.insert(
            AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {}", self.token))
                .map_err(|_| anyhow!("token contains invalid characters"))?,
        );
        h.insert(ACCEPT, HeaderValue::from_str(accept)?);
        h.insert("X-GitHub-Api-Version", HeaderValue::from_static("2022-11-28"));
        Ok(h)
    }

    /// Validate token; returns the login name.
    pub async fn viewer_login(&self) -> Result<String> {
        #[derive(Deserialize)]
        struct User {
            login: String,
        }
        let resp = self
            .http
            .get(format!("{API}/user"))
            .headers(self.auth_headers("application/vnd.github+json")?)
            .send()
            .await?;
        let resp = check_rate_limit(resp)?;
        Ok(resp.json::<User>().await?.login)
    }

    /// All starred repos of the authenticated user, newest star first.
    pub async fn list_starred(
        &self,
        mut on_page: impl FnMut(usize, usize),
    ) -> Result<Vec<(String, Repo)>> {
        let mut out = Vec::new();
        for page in 1..=MAX_PAGES {
            let resp = self
                .http
                .get(format!("{API}/user/starred?per_page={PER_PAGE}&page={page}"))
                .headers(self.auth_headers("application/vnd.github.star+json")?)
                .send()
                .await?;
            let resp = check_rate_limit(resp)?;
            let items: Vec<StarredItem> = resp.json().await?;
            let n = items.len();
            for item in items {
                let r = item.repo;
                out.push((
                    item.starred_at.clone(),
                    Repo {
                        id: r.id,
                        full_name: r.full_name,
                        description: r.description,
                        language: r.language,
                        topics: r.topics,
                        stars: r.stargazers_count,
                        html_url: r.html_url,
                        homepage: r.homepage.filter(|h| !h.is_empty()),
                        archived: r.archived,
                        fork: r.fork,
                        starred_at: Some(item.starred_at),
                        pushed_at: r.pushed_at,
                    },
                ));
            }
            on_page(page, out.len());
            if n < PER_PAGE {
                break;
            }
        }
        Ok(out)
    }

    /// Raw README with conditional request. 304 does not count against the rate limit.
    pub async fn fetch_readme(&self, full_name: &str, etag: Option<&str>) -> Result<ReadmeResult> {
        let mut headers = self.auth_headers("application/vnd.github.raw+json")?;
        if let Some(etag) = etag {
            if let Ok(v) = HeaderValue::from_str(etag) {
                headers.insert(IF_NONE_MATCH, v);
            }
        }
        let resp = self
            .http
            .get(format!("{API}/repos/{full_name}/readme"))
            .headers(headers)
            .send()
            .await?;
        match resp.status() {
            StatusCode::NOT_MODIFIED => Ok(ReadmeResult::NotModified),
            StatusCode::NOT_FOUND => Ok(ReadmeResult::Missing),
            _ => {
                let resp = check_rate_limit(resp)?;
                let etag = resp
                    .headers()
                    .get(ETAG)
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_string);
                Ok(ReadmeResult::Fresh(resp.text().await?, etag))
            }
        }
    }
}

/// Surface a rejected token and rate-limit exhaustion (with the reset time)
/// instead of a generic error.
fn check_rate_limit(resp: reqwest::Response) -> Result<reqwest::Response> {
    check_status(resp.status(), resp.headers())?;
    Ok(resp)
}

fn check_status(status: StatusCode, headers: &HeaderMap) -> Result<()> {
    if status == StatusCode::UNAUTHORIZED {
        return Err(TokenRejected.into());
    }
    if status == StatusCode::FORBIDDEN || status == StatusCode::TOO_MANY_REQUESTS {
        let header = |name: &str| headers.get(name).and_then(|v| v.to_str().ok()).unwrap_or("?");
        if header("x-ratelimit-remaining") == "0" {
            bail!("GitHub rate limit exhausted; resets at unix {}", header("x-ratelimit-reset"));
        }
        bail!("GitHub returned {status}");
    }
    if !status.is_success() {
        bail!("GitHub returned {status}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            h.insert(*k, HeaderValue::from_static(v));
        }
        h
    }

    #[test]
    fn a_401_is_a_rejected_token_and_nothing_else_is() {
        let none = HeaderMap::new();
        let e = check_status(StatusCode::UNAUTHORIZED, &none).unwrap_err();
        assert!(is_token_rejected(&e));
        assert!(is_token_rejected(&e.context("star sync")), "found through added context");
        let limited = headers(&[("x-ratelimit-remaining", "0"), ("x-ratelimit-reset", "1700000000")]);
        let e = check_status(StatusCode::FORBIDDEN, &limited).unwrap_err();
        assert_eq!(e.to_string(), "GitHub rate limit exhausted; resets at unix 1700000000");
        assert!(!is_token_rejected(&e));
        for status in [StatusCode::FORBIDDEN, StatusCode::TOO_MANY_REQUESTS, StatusCode::INTERNAL_SERVER_ERROR, StatusCode::NOT_FOUND] {
            let e = check_status(status, &none).unwrap_err();
            assert_eq!(e.to_string(), format!("GitHub returned {status}"));
            assert!(!is_token_rejected(&e), "{status}");
        }
        assert!(check_status(StatusCode::OK, &none).is_ok());
        assert!(!is_token_rejected(&anyhow!("error sending request")), "a network failure keeps the token");
    }
}
