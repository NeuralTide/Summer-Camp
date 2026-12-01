//! Fetching and keeping the pages a course was written from.
//!
//! This runs in the engine and never through the agent, which is the point:
//! the archive is the thing that *checks* the model, so it cannot be something
//! the model produced. What lands here is whatever the URL actually served.

use std::time::Duration;

use camp_core::archive::{js_trim, split_passages};
use camp_core::ids::prefixed_id;
use camp_core::{ArchivedSource, Source, extract_text, time};

/// Enough for a long article; past this a page is a dump, not a source.
const MAX_BYTES: usize = 4_000_000;
/// Markup kept per source. Most articles are well under this.
const MAX_HTML_BYTES: usize = 1_500_000;
const TIMEOUT: Duration = Duration::from_secs(20);

/// A browser-ish User-Agent, because many publishers serve a block page to
/// anything that looks automated, and a block page extracts into
/// plausible-looking text. Failing loudly beats archiving the refusal.
const USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0 Safari/537.36";

fn base(source: &Source) -> ArchivedSource {
    ArchivedSource {
        id: prefixed_id("src", 8),
        url: source.url.clone().unwrap_or_default(),
        title: source.title.clone(),
        fetched_at: time::iso(time::now()),
        text: String::new(),
        html: None,
        ok: false,
        failure: None,
        passages: None,
    }
}

fn fail(mut a: ArchivedSource, why: impl Into<String>) -> ArchivedSource {
    a.failure = Some(why.into());
    a
}

/// Build an archive record from a fetched body. Split out so it can be tested
/// without a network.
pub fn archive_from_body(source: &Source, content_type: &str, body: &[u8]) -> ArchivedSource {
    let a = base(source);
    let lower = content_type.to_ascii_lowercase();
    if !(lower.contains("text/html")
        || lower.contains("text/plain")
        || lower.contains("application/xhtml"))
    {
        // PDFs are the common case and worth archiving eventually, but extracting
        // one is a different job than stripping tags; saying so beats storing
        // raw bytes as if they were readable.
        let shown = content_type
            .split(';')
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or("unknown type");
        return fail(a, format!("Not a readable page ({shown})."));
    }
    if body.len() > MAX_BYTES {
        return fail(a, "The page is too large to archive.");
    }
    let raw = String::from_utf8_lossy(body).into_owned();
    let plain = lower.contains("text/plain");
    let text = if plain {
        js_trim(&raw.split_whitespace().collect::<Vec<_>>().join(" ")).to_string()
    } else {
        extract_text(&raw)
    };
    if text.encode_utf16().count() < 200 {
        return fail(
            a,
            "The page had almost no readable text — it may need JavaScript to render.",
        );
    }
    // The markup is kept so the viewer can show the document rather than a
    // transcript of it, capped: a page far past this would dwarf its course.
    let html = (!plain && raw.len() <= MAX_HTML_BYTES).then_some(raw);
    ArchivedSource {
        passages: Some(split_passages(&text)),
        text,
        html,
        ok: true,
        ..a
    }
}

pub async fn fetch_archive(client: &reqwest::Client, source: &Source) -> ArchivedSource {
    let Some(url) = source.url.as_deref().filter(|u| !u.is_empty()) else {
        return fail(base(source), "This source has no link to fetch.");
    };
    let res = client
        .get(url)
        .header("user-agent", USER_AGENT)
        .header("accept", "text/html,application/xhtml+xml,text/plain;q=0.8")
        .timeout(TIMEOUT)
        .send()
        .await;
    let res = match res {
        Ok(r) => r,
        Err(e) if e.is_timeout() => return fail(base(source), "The site took too long to answer."),
        Err(e) => return fail(base(source), e.to_string()),
    };
    if !res.status().is_success() {
        return fail(
            base(source),
            format!("The site answered {}.", res.status().as_u16()),
        );
    }
    let content_type = res
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    match res.bytes().await {
        Ok(body) => archive_from_body(source, &content_type, &body),
        Err(e) if e.is_timeout() => fail(base(source), "The site took too long to answer."),
        Err(e) => fail(base(source), e.to_string()),
    }
}

/// Archive every source that is not archived yet.
///
/// Sequential on purpose: this runs against a dozen unrelated publishers, and
/// hammering them in parallel to save a few seconds is how a tool earns a block.
pub async fn archive_missing(
    client: &reqwest::Client,
    sources: &[Source],
    have: &[ArchivedSource],
) -> Vec<ArchivedSource> {
    let known: std::collections::HashSet<&str> = have
        .iter()
        .filter(|a| a.ok)
        .map(|a| a.url.as_str())
        .collect();
    let mut out = Vec::new();
    for source in sources {
        let Some(url) = source.url.as_deref() else {
            continue;
        };
        if url.is_empty()
            || known.contains(url)
            || out.iter().any(|a: &ArchivedSource| a.url == url)
        {
            continue;
        }
        out.push(fetch_archive(client, source).await);
    }
    out
}

/// What [`crate::Engine::archive_sources`] did.
#[derive(Debug, Clone, Default)]
pub struct ArchiveReport {
    /// Sources with a good copy on disk afterwards.
    pub archived: usize,
    /// (title, reason) for each source that could not be fetched this time.
    pub failed: Vec<(String, String)>,
}

impl crate::Engine {
    /// Sources with a good archived copy.
    pub fn archived_count(&self, course_id: &str) -> usize {
        self.store
            .get_archives(course_id)
            .iter()
            .filter(|a| a.ok)
            .count()
    }

    /// Fetch and keep a copy of every cited page not archived yet. Spends no
    /// model usage; reaches out to the cited sites one at a time.
    pub async fn archive_sources(
        &self,
        course_id: &str,
    ) -> crate::error::Result<ArchiveReport> {
        let course = self.course(course_id)?;
        let have = self.store.get_archives(course_id);
        let fresh = archive_missing(&reqwest::Client::new(), &course.sources, &have).await;
        let failed = fresh
            .iter()
            .filter(|a| !a.ok)
            .map(|a| {
                (
                    a.title.clone(),
                    a.failure.clone().unwrap_or_else(|| "unknown reason".into()),
                )
            })
            .collect();
        self.store.save_archives(course_id, fresh)?;
        Ok(ArchiveReport {
            archived: self.archived_count(course_id),
            failed,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archives_bodies() {
        let src = Source {
            title: "t".into(),
            url: Some("https://x.test".into()),
            note: None,
        };
        let pdf = archive_from_body(&src, "application/pdf", b"%PDF");
        assert_eq!(
            pdf.failure.as_deref(),
            Some("Not a readable page (application/pdf).")
        );
        let thin = archive_from_body(&src, "text/html", b"<p>hi</p>");
        assert!(!thin.ok);
        let page = format!(
            "<html><body><p>{}</p></body></html>",
            "A sentence of real text. ".repeat(20)
        );
        let ok = archive_from_body(&src, "text/html; charset=utf-8", page.as_bytes());
        assert!(ok.ok && ok.html.is_some() && !ok.passages.as_ref().unwrap().is_empty());
    }
}
