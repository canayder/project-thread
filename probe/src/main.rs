use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};
use ureq::config::Config;
use ureq::http::Uri;
use ureq::tls::{RootCerts, TlsConfig};
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};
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


#[derive(Debug)]
struct Loud(PublicOnly);
impl Resolver for Loud {
    fn resolve(&self, u: &Uri, c: &Config, t: NextTimeout) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let r = self.0.resolve(u, c, t); println!("   resolved {r:?}"); r
    }
}
fn main() {
    for platform in [true, false] { for own in [true, false] {
        for link in ["https://en.wikipedia.org/wiki/Tulip", "https://tr.wikipedia.org/wiki/Lale", "https://www.rhs.org.uk/plants/tulip", "https://www.visitlisboa.com/en", "https://huggingface.co/", "https://www.youtube.com/"] {
            let roots = if platform { RootCerts::PlatformVerifier } else { RootCerts::WebPki };
            let config = ureq::Agent::config_builder().tls_config(TlsConfig::builder().root_certs(roots).build())
                .timeout_global(Some(Duration::from_secs(20))).max_redirects(8).user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36").build();
            let agent = if own { ureq::Agent::with_parts(config, DefaultConnector::default(), Loud(PublicOnly(DefaultResolver::default()))) } else { config.into() };
            let start = Instant::now();
            let answer = agent.get(link).header("Accept", "text/html,application/xhtml+xml").call();
            println!("platform={platform} own={own} {link} {:?} {:?}", start.elapsed(), answer.map(|mut a| (a.status(), a.body_mut().with_config().limit(1 << 30).read_to_vec().map(|b| b.len()))));
        }
    }}
}
