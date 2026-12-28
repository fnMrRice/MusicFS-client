use crate::{
    check_id, decode, image_response::read_image, online_track::online_id, Result, ServerSession,
};
use reqwest::Method;
use serde::Deserialize;
use serde_json::{json, Value};

pub const MAX_CHARS: usize = 140;
const PAGE_SIZE: usize = 20;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Hot,
    Latest,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub instance_id: String,
    pub external_id: String,
    pub name: String,
    pub platform: String,
    pub availability: String,
}

impl Source {
    fn path(&self) -> Result<String> {
        Ok(format!(
            "online-instances/{}/tracks/{}/comments",
            check_id(&self.instance_id)?,
            online_id(&self.external_id)?
        ))
    }
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub account_id: String,
    pub revision: String,
    pub display_name: String,
    pub avatar_url: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Author {
    pub name: String,
    pub avatar_url: Option<String>,
}

#[derive(Deserialize)]
pub struct Quote {
    pub name: String,
    pub content: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Comment {
    pub id: String,
    pub author: Author,
    pub content: String,
    pub time_ms: u64,
    pub like_count: u64,
    pub reply_to: Option<Quote>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub items: Vec<Comment>,
    pub total: u64,
    pub next_cursor: Option<String>,
    pub account: Option<Account>,
    pub can_post: bool,
    pub can_reply: bool,
}

impl Page {
    pub fn identity(&self) -> Option<(&str, &str)> {
        self.account
            .as_ref()
            .map(|a| (a.account_id.as_str(), a.revision.as_str()))
    }

    fn checked(mut self, cursor: Option<&str>) -> Result<Self> {
        self.next_cursor = self.next_cursor.filter(|c| !c.is_empty());
        if self.items.len() > PAGE_SIZE
            || self.items.iter().any(|item| {
                online_id(&item.id).is_err()
                    || item.author.name.trim().is_empty()
                    || item.content.trim().is_empty()
            })
            || self
                .next_cursor
                .as_deref()
                .is_some_and(|c| c.len() > 2048 || Some(c) == cursor)
            || ((self.can_post || self.can_reply) && self.account.is_none())
            || self
                .account
                .as_ref()
                .is_some_and(|a| a.account_id.is_empty() || a.revision.is_empty())
        {
            return Err("Invalid comment page.".into());
        }
        Ok(self)
    }
}

pub fn valid_comment(text: &str) -> bool {
    !text.trim().is_empty()
        && text.chars().count() <= MAX_CHARS
        && !text.chars().any(|c| c.is_control() && c != '\n')
}

fn post_body(account: &Account, content: &str, reply_to: Option<&str>) -> Result<Value> {
    if !valid_comment(content) || account.account_id.is_empty() || account.revision.is_empty() {
        return Err("Invalid comment or account.".into());
    }
    let mut body = json!({
        "accountId":account.account_id, "accountRevision":account.revision, "content":content.trim()
    });
    if let Some(id) = reply_to {
        body["replyTo"] = json!(online_id(id)?);
    }
    Ok(body)
}

fn avatar_path(path: &str) -> Result<&str> {
    let path = path.strip_prefix("/api/v1/").ok_or("Invalid avatar URL.")?;
    if !path.strip_prefix("comment-avatars/").is_some_and(|key| {
        key.len() == 64
            && key
                .bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    }) {
        return Err("Invalid avatar key.".into());
    }
    Ok(path)
}

impl ServerSession {
    pub async fn comment_sources(&self, track: &str) -> Result<Vec<Source>> {
        #[derive(Deserialize)]
        struct Sources {
            items: Vec<Source>,
        }
        let url = self.url(&format!(
            "source-tracks/{}/comment-sources",
            check_id(track)?
        ));
        let sources: Sources = decode(self.send(Method::GET, url, None).await?).await?;
        for source in &sources.items {
            source.path()?;
        }
        Ok(sources.items)
    }

    pub async fn track_comments(
        &self,
        source: &Source,
        sort: Sort,
        cursor: Option<&str>,
    ) -> Result<Page> {
        let mut url = self.url(&source.path()?);
        let order = match sort {
            Sort::Hot => "hot",
            Sort::Latest => "latest",
        };
        url.query_pairs_mut()
            .append_pair("sort", order)
            .append_pair("limit", &PAGE_SIZE.to_string());
        if let Some(cursor) = cursor {
            url.query_pairs_mut().append_pair("cursor", cursor);
        }
        let page: Page = decode(self.send(Method::GET, url, None).await?).await?;
        page.checked(cursor)
    }

    pub async fn post_track_comment(
        &self,
        source: &Source,
        account: &Account,
        content: &str,
        reply_to: Option<&str>,
    ) -> Result<()> {
        #[derive(Deserialize)]
        struct Receipt {
            #[serde(rename = "id")]
            _id: Option<String>,
        }
        let body = post_body(account, content, reply_to)?;
        let response = self
            .send(Method::POST, self.url(&source.path()?), Some(&body))
            .await?;
        decode::<Receipt>(response).await.map(|_| ())
    }

    pub async fn comment_avatar(&self, path: &str) -> Result<Vec<u8>> {
        let response = self
            .send(Method::GET, self.url(avatar_path(path)?), None)
            .await?;
        read_image(response, 48 * 1024, "comment avatar").await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comment_post_binds_account_and_optional_reply() {
        let account: Account = serde_json::from_value(json!({
            "accountId":"123", "revision":"revision", "displayName":"J"
        }))
        .unwrap();
        assert_eq!(
            post_body(&account, " Hello ", None).unwrap(),
            json!({"accountId":"123","accountRevision":"revision","content":"Hello"})
        );
        assert_eq!(
            post_body(&account, "Hi\nthere", Some("1000")).unwrap()["replyTo"],
            "1000"
        );
        assert!(post_body(&account, "Hi", Some("")).is_err());
        assert!(!valid_comment("\n  "));
        assert!(valid_comment(&"🎵".repeat(140)));
        assert!(!valid_comment(&"🎵".repeat(141)));
        assert!(!valid_comment("\0text"));
    }

    #[test]
    fn comment_avatar_is_a_same_origin_cache_entry() {
        let path = format!("/api/v1/comment-avatars/{}", "9c".repeat(32));
        assert!(avatar_path(&path).is_ok());
        for raw in [
            "https://example.org",
            "/api/v1/other",
            "/api/v1/comment-avatars/../other",
            &format!("{path}?x=1"),
            &path.to_uppercase(),
        ] {
            assert!(avatar_path(raw).is_err());
        }
    }
}
