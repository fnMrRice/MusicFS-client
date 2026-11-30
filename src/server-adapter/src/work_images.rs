use crate::{
    cd_album::Items, decode, image_response::read_image, Result, ServerSession, API_TIMEOUT,
};
use reqwest::{header, Method, StatusCode};
use serde::Deserialize;
use std::time::Instant;
use url::{Host, Url};

const MAX_REDIRECTS: usize = 6;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ImageDeclaration {
    #[serde(default)]
    image_hosts: Vec<String>,
}

fn image_host(url: &Url) -> Result<&str> {
    if url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
        && url.as_str().len() <= 4096
    {
        if let Some(Host::Domain(name)) = url.host() {
            if name.contains('.') && !name.ends_with(".localhost") {
                return Ok(name);
            }
        }
    }
    Err("Invalid public work cover URL.".into())
}

pub(super) fn work_image_url(raw: &str) -> Result<Url> {
    let url = Url::parse(raw).map_err(|_| "Invalid public work cover URL.")?;
    image_host(&url)?;
    Ok(url)
}

fn allows(hostname: &str, declarations: &[String]) -> bool {
    declarations.iter().any(|rule| {
        hostname.eq_ignore_ascii_case(rule)
            || rule.strip_prefix("*.").is_some_and(|base| {
                hostname
                    .strip_suffix(base)
                    .is_some_and(|prefix| prefix.ends_with('.'))
            })
    })
}

fn redirect_url(current: &Url, location: &str, groups: &[&[String]], hops: usize) -> Result<Url> {
    if hops >= MAX_REDIRECTS {
        return Err("Too many work cover redirects.".into());
    }
    let next = current
        .join(location)
        .map_err(|_| "Invalid work cover redirect.")?;
    let hostname = image_host(&next)?;
    if !groups.iter().any(|hosts| allows(hostname, hosts)) {
        return Err("Unexpected work cover redirect host.".into());
    }
    Ok(next)
}

impl ServerSession {
    pub async fn work_cover_bytes(&self, cover: &str) -> Result<Vec<u8>> {
        self.ensure_active()?;
        if !cover.starts_with("https://") {
            if !cover.starts_with("/api/v1/works/") {
                return Err("Invalid work cover path.".into());
            }
            return self.cover_bytes(cover).await;
        }
        let mut url = work_image_url(cover)?;
        let hostname = url.host_str().ok_or("Invalid work cover host.")?;
        let declarations = self
            .scraper_image_hosts
            .get_or_try_init(|| async {
                let descriptors: Items<ImageDeclaration> =
                    decode(self.send(Method::GET, self.url("scrapers"), None).await?).await?;
                Ok::<_, String>(
                    descriptors
                        .items
                        .into_iter()
                        .map(|d| d.image_hosts)
                        .filter(|hosts| !hosts.is_empty())
                        .collect(),
                )
            })
            .await?;
        // 仅承接声明了起始域名的插件可授权的跳转，避免将其他插件的域名混入同一次请求。
        let scope: Vec<_> = declarations
            .iter()
            .filter(|hosts| allows(hostname, hosts))
            .map(Vec::as_slice)
            .collect();
        if scope.is_empty() {
            return Err("Unrecognized work cover host.".into());
        }
        let start = Instant::now();
        for hops in 0..=MAX_REDIRECTS {
            self.ensure_active()?;
            // 每一跳重新发起匿名 GET，不继承 Location 以外的响应信息或 MusicFS 会话。
            let response = self
                .image_client
                .get(url.clone())
                .timeout(API_TIMEOUT.saturating_sub(start.elapsed()))
                .send()
                .await
                .map_err(|error| {
                    let host = url.host_str().unwrap_or_default();
                    if error.is_timeout() {
                        format!("The work cover request to {host} timed out.")
                    } else {
                        format!("Could not load the work cover from {host}.")
                    }
                })?;
            match response.status() {
                StatusCode::MOVED_PERMANENTLY
                | StatusCode::FOUND
                | StatusCode::SEE_OTHER
                | StatusCode::TEMPORARY_REDIRECT
                | StatusCode::PERMANENT_REDIRECT => {
                    let location = response
                        .headers()
                        .get(header::LOCATION)
                        .and_then(|value| value.to_str().ok())
                        .ok_or("Missing work cover redirect.")?;
                    url = redirect_url(&url, location, &scope, hops)?;
                }
                StatusCode::OK => {
                    let bytes = read_image(response, 8 * 1024 * 1024, "work cover").await?;
                    self.ensure_active()?;
                    return Ok(bytes);
                }
                _ => return Err("Work cover image unavailable.".into()),
            }
        }
        Err("Too many work cover redirects.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archive_redirects_require_the_same_scraper_scope_at_each_hop() {
        let hosts = ["coverartarchive.org", "archive.org", "*.archive.org"].map(String::from);
        let scope = [hosts.as_slice()];
        let origin = Url::parse("https://coverartarchive.org/release/abc/front").unwrap();
        let archive =
            redirect_url(&origin, "https://archive.org/download/abc/front", &scope, 0).unwrap();
        let image = redirect_url(
            &archive,
            "//ia800101.us.archive.org/abc/front.jpg",
            &scope,
            1,
        )
        .unwrap();
        assert!(redirect_url(&image, "/thumb.jpg?size=512", &scope, 2).is_ok());
        for invalid in [
            "https://archive.org.example/image",
            "https://other.invalid/x",
            "https://notarchive.org/image",
            "http://archive.org/image",
            "https://user@archive.org/image",
            "https://archive.org:444/image",
            "https://127.0.0.1/x",
            "https://archive.org/x#credentials",
        ] {
            assert!(
                redirect_url(&image, invalid, &scope, 1).is_err(),
                "{invalid}"
            );
        }
        assert!(redirect_url(&image, "/another", &scope, MAX_REDIRECTS).is_err());
    }
}
