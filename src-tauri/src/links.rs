//! Reads the pages behind links, so that a note with a link counts as being about that page.
//!
//! Only the site a link points to is contacted, once, without cookies or anything from the notes.

use crate::model_files;
use dom_query::Document;
use encoding_rs::{Encoding, UTF_8};
use std::collections::HashMap;
use std::io::Read;
use std::net::{IpAddr, SocketAddr};
use std::ops::Range;
use std::time::Duration;
use ureq::config::Config;
use ureq::http::Uri;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};
use url::Url;

/// More of a page than this is not read. Titles and first lines come well before it.
const PAGE_BYTES: u64 = 2 << 20;
/// How much of a page's text is kept, in characters.
const TITLE: usize = 160;
const SUMMARY: usize = 700;
/// Some sites turn away visitors that don't look like a browser.
const BROWSER: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Page {
    pub title: String,
    /// The page's own description, or its first lines.
    pub summary: String,
}

/// Pages by the link that leads to them.
pub type Pages = HashMap<String, Page>;

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Read(Page),
    /// The page can't be read by an app, for example because it needs signing in.
    Closed,
    /// Nothing answered, perhaps because the computer is offline.
    Unreachable,
}

/// Where the links in a text are.
fn find(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(start) = text[from..].find("http").map(|index| from + index) {
        let rest = &text[start..];
        from = start + 4;
        if !rest.starts_with("https://") && !rest.starts_with("http://") {
            continue;
        }
        let stops = |character: char| character.is_whitespace() || "<>\"`".contains(character);
        let mut link = &rest[..rest.find(stops).unwrap_or(rest.len())];
        // Punctuation after a link belongs to the sentence around it.
        while let Some(last) = link.chars().last() {
            let closes = |open| last_closes(link, open, last);
            let stray = ".,;:!?'*_’”»…".contains(last)
                || (last == ')' && !closes('('))
                || (last == ']' && !closes('['));
            if !stray {
                break;
            }
            link = &link[..link.len() - last.len_utf8()];
        }
        from = start + link.len().max(4);
        if Url::parse(link).is_ok_and(|url| url.host_str().is_some_and(|host| host.contains('.'))) {
            found.push(start..start + link.len());
        }
    }
    found
}

/// Whether a closing bracket has its partner inside the link, as in links to Wikipedia.
fn last_closes(link: &str, open: char, close: char) -> bool {
    link.matches(open).count() >= link.matches(close).count()
}

/// The links in a text. `writing` leaves out one at the very end, which may be half typed.
pub fn in_text(text: &str, writing: bool) -> Vec<String> {
    find(text)
        .into_iter()
        .filter(|link| !writing || link.end < text.len())
        .map(|link| text[link].to_string())
        .collect()
}

/// Whether a text says next to nothing besides its links.
pub fn is_only_links(text: &str) -> bool {
    replace(text, |_| String::new()).chars().filter(|character| character.is_alphanumeric()).count()
        < 12
}

fn replace(text: &str, with: impl Fn(&str) -> String) -> String {
    let mut result = String::with_capacity(text.len());
    let mut from = 0;
    for link in find(text) {
        result.push_str(&text[from..link.start]);
        result.push_str(&with(&text[link.clone()]));
        from = link.end;
    }
    result.push_str(&text[from..]);
    result
}

fn site(link: &str) -> String {
    let url = Url::parse(link).ok();
    let host = url.as_ref().and_then(Url::host_str).unwrap_or_default();
    host.trim_start_matches("www.").to_string()
}

/// The text with page titles and sites in place of links, for showing.
pub fn with_titles(text: &str, pages: &Pages) -> String {
    replace(text, |link| match pages.get(link) {
        Some(page) if !page.title.is_empty() => format!("{} · {}", page.title, site(link)),
        _ => link.to_string(),
    })
}

/// The text with what each link is about in its place, for comparing. A page that could not be
/// read is judged by the words in its address.
pub fn with_pages(text: &str, pages: &Pages) -> String {
    let mut summaries = String::new();
    let mut known = replace(text, |link| match pages.get(link) {
        Some(page) if !page.title.is_empty() => page.title.clone(),
        _ => address_words(link),
    });
    for link in find(text) {
        if let Some(page) = pages.get(&text[link]).filter(|page| !page.summary.is_empty()) {
            summaries.push('\n');
            summaries.push_str(&page.summary);
        }
    }
    known.push_str(&summaries);
    known
}

/// The readable words of an address: "https://www.visitlisboa.com/en/places/alfama?id=4" gives
/// "visitlisboa places alfama".
fn address_words(link: &str) -> String {
    let Ok(url) = Url::parse(link) else {
        return String::new();
    };
    let host = url.host_str().unwrap_or_default().trim_start_matches("www.");
    let site = host.split('.').next().unwrap_or_default();
    let path = percent_encoding::percent_decode_str(url.path()).decode_utf8_lossy().into_owned();
    std::iter::once(site)
        .chain(path.split(|character: char| !character.is_alphabetic()))
        .filter(|word| (3..=24).contains(&word.chars().count()))
        .filter(|word| !["html", "htm", "php", "index", "aspx"].contains(word))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Refuses addresses inside the home or office network, where merely opening a page can change a
/// device's settings. Checked for every address contacted, so a redirect can't lead there either.
#[derive(Debug)]
struct PublicOnly(DefaultResolver);

impl Resolver for PublicOnly {
    fn resolve(
        &self,
        uri: &Uri,
        config: &Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let mut found = self.0.resolve(uri, config, timeout)?;
        let public: Vec<SocketAddr> =
            found.iter().copied().filter(|address| is_public(address.ip())).collect();
        if public.is_empty() {
            return Err(ureq::Error::BadUri("not on the public internet".into()));
        }
        found.truncate(0);
        public.into_iter().for_each(|address| found.push(address));
        Ok(found)
    }
}

fn is_public(address: IpAddr) -> bool {
    match address.to_canonical() {
        IpAddr::V4(address) => {
            let [first, second, ..] = address.octets();
            !(address.is_private()
                || address.is_loopback()
                || address.is_link_local()
                || address.is_multicast()
                || address.is_broadcast()
                || first == 0
                || first >= 240
                || (first == 100 && (64..128).contains(&second)))
        }
        IpAddr::V6(address) => {
            let first = address.segments()[0];
            !(address.is_loopback()
                || address.is_unspecified()
                || address.is_multicast()
                || first & 0xfe00 == 0xfc00
                || first & 0xffc0 == 0xfe80)
        }
    }
}

pub struct Reader(ureq::Agent);

impl Reader {
    pub fn new() -> Reader {
        let config = ureq::Agent::config_builder()
            .tls_config(model_files::trust())
            .timeout_global(Some(Duration::from_secs(20)))
            .max_redirects(8)
            .user_agent(BROWSER)
            .build();
        let resolver = PublicOnly(DefaultResolver::default());
        Reader(ureq::Agent::with_parts(config, DefaultConnector::default(), resolver))
    }

    pub fn read(&self, link: &str) -> Outcome {
        let answer = self
            .0
            .get(link)
            .header("Accept", "text/html,application/xhtml+xml")
            .header("Accept-Language", "en,tr;q=0.8")
            .call();
        let mut response = match answer {
            Ok(response) => response,
            // Too busy, or broken for now.
            Err(ureq::Error::StatusCode(429 | 500..)) => return Outcome::Unreachable,
            Err(ureq::Error::StatusCode(_) | ureq::Error::BadUri(_)) => return Outcome::Closed,
            Err(_) => return Outcome::Unreachable,
        };
        let kind = response
            .headers()
            .get("content-type")
            .and_then(|kind| kind.to_str().ok())
            .unwrap_or("text/html")
            .to_ascii_lowercase();
        if !kind.contains("html") {
            return Outcome::Closed;
        }
        let mut body = Vec::new();
        let reader = response.body_mut().with_config().limit(u64::MAX).reader();
        if reader.take(PAGE_BYTES).read_to_end(&mut body).is_err() && body.is_empty() {
            return Outcome::Unreachable;
        }
        match parse(&decode(&body, &kind)) {
            Some(page) => Outcome::Read(page),
            None => Outcome::Closed,
        }
    }
}

/// Reads the page's letters as the page says it wrote them. Older Turkish sites often don't use
/// UTF-8.
fn decode(body: &[u8], kind: &str) -> String {
    let named = |text: &str| {
        let (_, name) = text.split_once("charset=")?;
        let name = name.trim_start_matches(['"', '\'']);
        let end = name.find(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_');
        Encoding::for_label(name[..end.unwrap_or(name.len())].as_bytes())
    };
    let start = String::from_utf8_lossy(&body[..body.len().min(2048)]).to_ascii_lowercase();
    let encoding = named(kind).or_else(|| named(&start)).unwrap_or(UTF_8);
    encoding.decode(body).0.into_owned()
}

fn parse(html: &str) -> Option<Page> {
    let document = Document::from(html);
    let meta = |names: &[&str]| {
        names.iter().find_map(|name| {
            let tag = document.select(&format!("meta[property='{name}'], meta[name='{name}']"));
            let content = tag.iter().find_map(|tag| tag.attr("content"))?;
            Some(shorten(&content, SUMMARY)).filter(|content| !content.is_empty())
        })
    };
    let title = meta(&["og:title", "twitter:title"])
        .or_else(|| {
            let title = document.select("head title").iter().next()?.text();
            Some(title.to_string()).filter(|title| !title.trim().is_empty())
        })
        .or_else(|| Some(document.select("h1").iter().next()?.text().to_string()))
        .map(|title| shorten(&title, TITLE))
        .filter(|title| !title.is_empty() && !is_a_barrier(title))?;
    let summary = meta(&["og:description", "description", "twitter:description"]);
    let mut summary = summary.unwrap_or_default();
    // Descriptions are often a slogan, so the first real paragraphs are added.
    for paragraph in document.select("article p, main p, p").iter() {
        if summary.chars().count() >= SUMMARY {
            break;
        }
        let text = shorten(&paragraph.text(), SUMMARY);
        if text.chars().count() >= 60 && !summary.contains(&text) {
            summary.push(' ');
            summary.push_str(&text);
        }
    }
    Some(Page { title, summary: shorten(&summary, SUMMARY) })
}

/// Titles of pages that stand in front of the real one.
fn is_a_barrier(title: &str) -> bool {
    let title = title.to_lowercase();
    [
        "just a moment", "access denied", "attention required", "are you a robot", "robot check",
        "captcha", "sign in", "log in", "login", "before you continue", "security check",
        "giriş yap", "oturum aç",
    ]
    .iter()
    .any(|barrier| title.starts_with(barrier))
}

/// Tidies spaces and cuts after a whole word.
fn shorten(text: &str, limit: usize) -> String {
    let mut short = String::new();
    let mut count = 0;
    for word in text.split_whitespace() {
        count += word.chars().count() + 1;
        if count > limit + 1 && !short.is_empty() {
            break;
        }
        if !short.is_empty() {
            short.push(' ');
        }
        short.extend(word.chars().take(limit));
    }
    short
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINK: &str = "https://www.visitlisboa.com/en/places/alfama?id=4";

    fn pages() -> Pages {
        let page = Page { title: "Alfama guide".into(), summary: "The oldest part of Lisbon.".into() };
        HashMap::from([(LINK.to_string(), page)])
    }

    #[test]
    fn finds_links_in_ordinary_writing() {
        let text = format!("See {LINK}, (http://a.com/x_(y)) and https://b.com/ş.\nnot https:// or http://localhost/x");
        assert_eq!(in_text(&text, false), [LINK, "http://a.com/x_(y)", "https://b.com/ş"]);
        assert!(in_text("httphttp http https", false).is_empty());
    }

    #[test]
    fn a_link_that_may_be_half_typed_waits() {
        assert!(in_text("see https://lisbo.n", true).is_empty());
        assert_eq!(in_text("see https://a.com now", true), ["https://a.com"]);
        assert_eq!(in_text("see https://a.com", false), ["https://a.com"]);
    }

    #[test]
    fn puts_the_page_in_place_of_its_link() {
        let text = format!("Read {LINK} soon");
        assert_eq!(with_titles(&text, &pages()), "Read Alfama guide · visitlisboa.com soon");
        assert_eq!(with_titles(&text, &Pages::new()), text);
        assert_eq!(
            with_pages(&text, &pages()),
            "Read Alfama guide soon\nThe oldest part of Lisbon."
        );
        assert_eq!(with_pages(LINK, &Pages::new()), "visitlisboa places alfama");
        assert!(is_only_links(LINK));
        assert!(!is_only_links(&format!("Where we stay in spring {LINK}")));
    }

    #[test]
    fn reads_what_a_page_says_about_itself() {
        let page = parse(
            "<html><head><title>Site</title><meta property='og:title' content='Alfama &amp; Graça'>
             <meta name=description content='Old streets'></head><body><script>var p='<p>no</p>'</script>
             <p>Menu</p><p>Narrow lanes run up from the river to the castle, past small bars with music.</p>",
        )
        .unwrap();
        assert_eq!(page.title, "Alfama & Graça");
        assert!(page.summary.starts_with("Old streets Narrow lanes run"));
        assert!(parse("<title>Just a moment...</title>").is_none());
        assert!(parse("").is_none());
    }

    #[test]
    fn reads_older_turkish_pages() {
        let html = b"<meta charset=\"iso-8859-9\"><title>Bah\xe7e i\xe7in \xfe\xfdk \xe7it</title>";
        assert_eq!(parse(&decode(html, "text/html")).unwrap().title, "Bahçe için şık çit");
    }

    #[test]
    fn keeps_out_of_private_networks() {
        for address in ["127.0.0.1", "192.168.1.1", "10.0.0.8", "169.254.1.1", "::1", "::ffff:10.0.0.1", "fd00::1"] {
            assert!(!is_public(address.parse().unwrap()), "{address}");
        }
        assert!(is_public("93.184.216.34".parse().unwrap()));
        assert_eq!(Reader::new().read("http://127.0.0.1:9/"), Outcome::Closed);
    }

    #[test]
    #[ignore = "needs the internet"]
    fn reads_a_live_page() {
        let Outcome::Read(page) = Reader::new().read("https://pypi.org/project/requests/") else {
            panic!("the page was not read");
        };
        assert_eq!(page.title, "requests");
        assert!(page.summary.contains("HTTP"), "{page:?}");
    }
}
