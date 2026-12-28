use crate::{check_id, decode, http_client, Result, ServerSession, Work};
use reqwest::{Method, Response};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;

pub use crate::cd_scraping::{CdCandidate, CdScraper, CdTrack};
pub use crate::works::{Credit, NamedValue, WorkExternalId};
pub use musicfs_media_types::CueRange;

const PACKAGE_IMPORT_TIMEOUT_SECS: u64 = 15 * 60 + 10;
const PACKAGE_DIRECTORY_TIMEOUT: Duration = Duration::from_secs(35);

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CdAlbumInput {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub discs: Vec<AlbumDisc>,
    pub title: String,
    pub description: String,
    pub credits: Vec<Credit>,
    pub external_ids: Vec<WorkExternalId>,
    pub tags: Vec<String>,
    pub show_in_track_list: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disc_toc: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cover_image: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cover_url: Option<String>,
}

impl From<&Work> for CdAlbumInput {
    fn from(work: &Work) -> Self {
        Self {
            discs: work.discs.clone(),
            title: work.title.clone(),
            description: work.description.clone(),
            credits: work.credits.clone(),
            external_ids: work.external_ids.clone(),
            tags: work.tags.clone(),
            show_in_track_list: work.show_in_track_list,
            disc_toc: work.disc_toc.clone(),
            ..Default::default()
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CdLocation {
    pub provider_instance_id: String,
    pub root_id: String,
    pub path: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AlbumDisc {
    pub number: u16,
    pub tracks: Vec<DiscTrack>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cover_image: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, Default, PartialEq, Eq)]
pub struct DiscTrack {
    pub number: u16,
    pub composer: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
    #[serde(
        default,
        deserialize_with = "CueRange::optional",
        skip_serializing_if = "Option::is_none"
    )]
    pub cue: Option<CueRange>,
}

impl CdLocation {
    fn selection(&self) -> Value {
        json!({"providerInstanceId":self.provider_instance_id,"rootId":self.root_id,"path":self.path,"kind":"cd_dump"})
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct CdRoot {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CdSource {
    pub provider_instance_id: String,
    pub name: String,
    pub roots: Vec<CdRoot>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct CdDirectory {
    pub path: String,
    pub name: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct CdDirectories {
    pub path: String,
    pub directories: Vec<CdDirectory>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CdInspection {
    #[serde(default)]
    pub discs: Vec<AlbumDisc>,
    pub title: String,
    pub description: String,
    pub credits: Vec<Credit>,
    pub disc_toc: Option<String>,
    pub cover_image: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct CdCounts {
    pub audio: u32,
    pub directories: u32,
    pub attachments: u32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CdPackage {
    work_id: String,
    package_id: String,
    kind: String,
    provider_instance_id: String,
    root_id: String,
    relative_path: String,
    revision: u64,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CdPreview {
    pub preview_id: String,
    pub counts: CdCounts,
    pub warnings: Vec<String>,
    work_id: String,
    package: CdPackage,
}

#[derive(Deserialize)]
pub(super) struct Items<T> {
    pub(super) items: Vec<T>,
}

impl ServerSession {
    pub async fn create_cd_album(&self, input: &CdAlbumInput, key: &str) -> Result<Work> {
        self.create_work("cd_album", input, key).await
    }

    pub async fn create_work(
        &self,
        content_type: &str,
        input: &CdAlbumInput,
        key: &str,
    ) -> Result<Work> {
        let mut body = json!(input);
        body["contentType"] = json!(check_id(content_type)?);
        let work: Work = decode(
            self.send_with_headers(
                Method::POST,
                self.url("works"),
                Some(&body),
                &[("Idempotency-Key", key)],
            )
            .await?,
        )
        .await?;
        if work.content_type != content_type
            || work.revision == 0
            || check_id(&work.work_id).is_err()
        {
            return Err("Unexpected created work.".into());
        }
        Ok(work)
    }

    pub async fn update_cd_album(
        &self,
        work_id: &str,
        revision: u64,
        input: &CdAlbumInput,
        key: &str,
    ) -> Result<Work> {
        self.update_work("cd_album", work_id, revision, input, key)
            .await
    }

    pub async fn update_work(
        &self,
        content_type: &str,
        work_id: &str,
        revision: u64,
        input: &CdAlbumInput,
        key: &str,
    ) -> Result<Work> {
        let url = self.url(&format!("works/{}", check_id(work_id)?));
        let mut body = json!({"expectedRevision":revision,"title":input.title,"description":input.description,
            "showInTrackList":input.show_in_track_list,"credits":input.credits,"externalIds":input.external_ids,"tags":input.tags});
        // 编辑器始终读取完整 CD 详情；最后一张碟被移除时必须显式提交空数组。
        if content_type == "cd_album" {
            body["discs"] = json!(input.discs);
        }
        let work: Work = decode(
            self.send_with_headers(Method::PUT, url, Some(&body), &[("Idempotency-Key", key)])
                .await?,
        )
        .await?;
        if work.work_id != work_id || work.content_type != content_type || work.revision <= revision
        {
            return Err("Unexpected updated work.".into());
        }
        Ok(work)
    }

    pub async fn cd_sources(&self) -> Result<Vec<CdSource>> {
        let url = self.url("cd-album-draft/package-sources");
        let result: Items<CdSource> = decode(self.send(Method::GET, url, None).await?).await?;
        Ok(result.items)
    }

    pub async fn cd_directories(&self, location: &CdLocation) -> Result<CdDirectories> {
        let mut url = self.url("cd-album-draft/package-directories");
        url.query_pairs_mut()
            .append_pair("providerInstanceId", &location.provider_instance_id)
            .append_pair("rootId", &location.root_id)
            .append_pair("path", &location.path);
        let client = http_client(self.cookies.clone(), PACKAGE_DIRECTORY_TIMEOUT)?;
        let dirs: CdDirectories = decode(
            self.send_json(
                &client,
                PACKAGE_DIRECTORY_TIMEOUT,
                Method::GET,
                url,
                None,
                &[],
            )
            .await?,
        )
        .await?;
        if dirs.path != location.path {
            return Err("Unexpected CD directory.".into());
        }
        Ok(dirs)
    }

    pub(super) async fn cd_request(
        &self,
        method: Method,
        path: &str,
        body: &Value,
        headers: &[(&str, &str)],
        seconds: u64,
    ) -> Result<Response> {
        let timeout = Duration::from_secs(seconds);
        let client = http_client(self.cookies.clone(), timeout)?;
        self.send_json(
            &client,
            timeout,
            method,
            self.url(path),
            Some(body),
            headers,
        )
        .await
    }

    pub async fn inspect_cd(&self, location: &CdLocation) -> Result<CdInspection> {
        decode(
            self.cd_request(
                Method::POST,
                "cd-album-draft/inspect",
                &location.selection(),
                &[],
                100,
            )
            .await?,
        )
        .await
    }

    pub async fn preview_cd(&self, work_id: &str, location: &CdLocation) -> Result<CdPreview> {
        let path = format!("works/{}/package-previews", check_id(work_id)?);
        let view: CdPreview = decode(
            self.cd_request(
                Method::POST,
                &path,
                &location.selection(),
                &[],
                PACKAGE_IMPORT_TIMEOUT_SECS,
            )
            .await?,
        )
        .await?;
        if view.work_id != work_id
            || view.preview_id.is_empty()
            || view.package.work_id != work_id
            || view.package.kind != "cd_dump"
            || view.package.provider_instance_id != location.provider_instance_id
            || view.package.root_id != location.root_id
            || view.package.relative_path != location.path
        {
            return Err("Unexpected CD package preview.".into());
        }
        Ok(view)
    }

    pub async fn confirm_cd(&self, work_id: &str, preview_id: &str, key: &str) -> Result<()> {
        let path = format!("works/{}/packages", check_id(work_id)?);
        let pkg: CdPackage = decode(
            self.cd_request(
                Method::POST,
                &path,
                &json!({"previewId":preview_id}),
                &[("Idempotency-Key", key)],
                PACKAGE_IMPORT_TIMEOUT_SECS,
            )
            .await?,
        )
        .await?;
        if pkg.work_id != work_id
            || pkg.kind != "cd_dump"
            || pkg.package_id.is_empty()
            || pkg.revision == 0
        {
            return Err("Unexpected confirmed CD package.".into());
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../../tests/native/cd_album.rs"]
mod tests;
