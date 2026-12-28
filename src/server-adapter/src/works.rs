use crate::{check_id, decode, Page, Result, ServerSession};
use reqwest::Method;
use serde::{Deserialize, Serialize};

#[cfg(test)]
#[path = "../../../tests/native/works.rs"]
mod tests;

#[derive(Deserialize)]
struct Items<T> {
    items: Vec<T>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ContentType {
    id: String,
    plugin_id: String,
    name: String,
    #[serde(default)]
    credit_roles: Vec<NamedValue>,
    #[serde(default)]
    external_id_namespaces: Vec<NamedValue>,
    library: Option<Library>,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct NamedValue {
    pub id: String,
    pub name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Library {
    order: u32,
    icon: String,
    #[serde(default)]
    track_list_optional: bool,
    #[serde(default)]
    separate_history: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkType {
    pub id: String,
    pub plugin_id: String,
    pub name: String,
    pub icon: String,
    pub separate_history: bool,
    pub track_list_optional: bool,
    pub credit_roles: Vec<NamedValue>,
    pub external_id_namespaces: Vec<NamedValue>,
}

impl WorkType {
    pub fn role_label<'a>(&'a self, role: &'a str) -> &'a str {
        self.credit_roles
            .iter()
            .find(|r| r.id == role)
            .map_or(role, |r| r.name.as_str())
    }

    pub fn namespace_label<'a>(&'a self, namespace: &'a str) -> &'a str {
        self.external_id_namespaces
            .iter()
            .find(|n| n.id == namespace)
            .map_or(namespace, |n| n.name.as_str())
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct WorkExternalId {
    pub namespace: String,
    pub value: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Credit {
    pub role: String,
    pub name: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Work {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub discs: Vec<crate::cd_album::AlbumDisc>,
    pub work_id: String,
    pub content_type: String,
    pub title: String,
    pub description: String,
    pub credits: Vec<Credit>,
    pub tags: Vec<String>,
    pub cover_path: Option<String>,
    pub disc_toc: Option<String>,
    pub show_in_track_list: bool,
    pub revision: u64,
    #[serde(default)]
    pub external_ids: Vec<WorkExternalId>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WorkPage {
    items: Vec<Work>,
    next_after: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Package {
    work_id: String,
    package_id: String,
    name: String,
    kind: String,
    nodes: Vec<Node>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Node {
    node_id: String,
    parent_id: String,
    name: String,
    path: String,
    kind: String,
    order: u32,
    source_track_id: String,
    track: Option<Source>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Source {
    source_track_id: String,
    title: Option<String>,
    artists: Option<Vec<String>>,
    composers: Option<Vec<String>>,
    duration_ms: Option<u64>,
    availability: String,
    album: Option<String>,
    cover_object_id: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioNode {
    pub filename: String,
    pub composers: Vec<String>,
    pub id: String,
    pub group: String,
    pub directory: String,
    pub title: String,
    pub order: u32,
    pub artists: Vec<String>,
    pub duration_ms: Option<u64>,
    pub source_track_id: Option<String>,
    pub cover_object_id: Option<String>,
    pub album: Option<String>,
}

impl AudioNode {
    /// 与 CD 曲目绑定使用相同的包内相对路径，目录分隔符固定为正斜杠。
    pub fn relative_path(&self) -> String {
        if self.directory.is_empty() {
            self.filename.clone()
        } else {
            format!("{}/{}", self.directory, self.filename)
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageAudio {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub audio: Vec<AudioNode>,
}

#[derive(Serialize)]
pub struct WorkDetail {
    pub work: Work,
    pub packages: Vec<PackageAudio>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkHistoryEntry {
    pub work_id: String,
    pub work_title: String,
    pub source_track_id: String,
    pub track_title: String,
    pub recorded_at: String,
}

impl Package {
    fn audio(self) -> PackageAudio {
        let audio = self
            .nodes
            .into_iter()
            .filter(|n| n.kind == "audio")
            .map(|node| {
                let source = node.track;
                let playable = source.as_ref().filter(|t| {
                    t.availability == "available"
                        && t.source_track_id == node.source_track_id
                        && check_id(&t.source_track_id).is_ok()
                });
                AudioNode {
                    filename: node
                        .path
                        .rsplit('/')
                        .next()
                        .unwrap_or(&node.name)
                        .to_owned(),
                    composers: source
                        .as_ref()
                        .and_then(|t| t.composers.clone())
                        .unwrap_or_default(),
                    id: node.node_id,
                    group: node.parent_id,
                    directory: node
                        .path
                        .rsplit_once('/')
                        .map_or("", |(p, _)| p)
                        .to_string(),
                    source_track_id: playable.map(|t| t.source_track_id.clone()),
                    title: source
                        .as_ref()
                        .and_then(|t| t.title.clone())
                        .unwrap_or(node.name),
                    order: node.order,
                    artists: source
                        .as_ref()
                        .and_then(|t| t.artists.clone())
                        .unwrap_or_default(),
                    duration_ms: source.as_ref().and_then(|t| t.duration_ms),
                    album: source.as_ref().and_then(|t| t.album.clone()),
                    cover_object_id: source.and_then(|t| t.cover_object_id),
                }
            })
            .collect();
        PackageAudio {
            id: self.package_id,
            name: self.name,
            kind: self.kind,
            audio,
        }
    }
}

impl ServerSession {
    pub async fn delete_work(&self, work_id: &str) -> Result<()> {
        let url = self.url(&format!("works/{}", check_id(work_id)?));
        self.send(Method::DELETE, url, None).await.map(|_| ())
    }

    pub async fn cleanup_database(&self) -> Result<usize> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Cleanup {
            deleted_works: usize,
        }
        let result: Cleanup = decode(
            self.send(Method::POST, self.url("database/cleanup"), None)
                .await?,
        )
        .await?;
        Ok(result.deleted_works)
    }

    pub async fn content_types(&self) -> Result<Vec<WorkType>> {
        let items: Items<ContentType> = decode(
            self.send(Method::GET, self.url("content-types"), None)
                .await?,
        )
        .await?;
        let mut types: Vec<_> = items
            .items
            .into_iter()
            .filter_map(|t| {
                let library = t.library?;
                Some((
                    library.order,
                    WorkType {
                        id: t.id,
                        plugin_id: t.plugin_id,
                        name: t.name,
                        icon: library.icon,
                        separate_history: library.separate_history,
                        track_list_optional: library.track_list_optional,
                        credit_roles: t.credit_roles,
                        external_id_namespaces: t.external_id_namespaces,
                    },
                ))
            })
            .collect();
        types.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.id.cmp(&b.1.id)));
        Ok(types.into_iter().map(|(_, t)| t).collect())
    }

    pub async fn works(
        &self,
        content_type: &str,
        query: &str,
        cursor: Option<&str>,
    ) -> Result<Page<Work>> {
        self.works_filtered(content_type, query, "", cursor).await
    }

    pub async fn works_filtered(
        &self,
        content_type: &str,
        query: &str,
        tag: &str,
        cursor: Option<&str>,
    ) -> Result<Page<Work>> {
        let mut url = self.url("works");
        url.query_pairs_mut()
            .append_pair("contentType", check_id(content_type)?)
            .append_pair("limit", "40");
        if !query.trim().is_empty() {
            url.query_pairs_mut().append_pair("q", query.trim());
        }
        if !tag.trim().is_empty() {
            url.query_pairs_mut().append_pair("tag", tag.trim());
        }
        if let Some(cursor) = cursor {
            url.query_pairs_mut().append_pair("after", cursor);
        }
        let page: WorkPage = decode(self.send(Method::GET, url, None).await?).await?;
        if page.items.iter().any(|w| w.content_type != content_type) {
            return Err("Unexpected work content type.".into());
        }
        Ok(Page {
            items: page.items,
            next_cursor: page.next_after,
        })
    }

    pub async fn work_detail(&self, work_id: &str) -> Result<WorkDetail> {
        let path = format!("works/{}", check_id(work_id)?);
        let work: Work = decode(self.send(Method::GET, self.url(&path), None).await?).await?;
        if work.work_id != work_id {
            return Err("Unexpected MusicFS work.".into());
        }
        let result: Items<Package> = decode(
            self.send(Method::GET, self.url(&format!("{path}/packages")), None)
                .await?,
        )
        .await?;
        if result.items.iter().any(|p| p.work_id != work_id) {
            return Err("Unexpected work package.".into());
        }
        Ok(WorkDetail {
            work,
            packages: result.items.into_iter().map(Package::audio).collect(),
        })
    }

    pub async fn work_history(&self, content_type: &str) -> Result<Vec<WorkHistoryEntry>> {
        let url = self.url(&format!(
            "library/content-history/{}",
            check_id(content_type)?
        ));
        let response: Items<WorkHistoryEntry> =
            decode(self.send(Method::GET, url, None).await?).await?;
        Ok(response.items)
    }
}
