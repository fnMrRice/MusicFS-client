use crate::cd_album::{AlbumDisc, CdAlbumInput, Credit, DiscTrack, Items};
use crate::{check_id, decode, Result, ServerSession};
use reqwest::Method;
use serde::Deserialize;
use serde_json::json;
use std::collections::{BTreeMap, HashMap, HashSet};

const FIELDS: [&str; 3] = ["albumDetails", "albumTracks", "artwork"];

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CdScraper {
    pub plugin_id: String,
    pub name: String,
    pub available: bool,
    pub fields: Vec<String>,
    #[serde(default)]
    pub requires_disc_toc: bool,
    #[serde(default)]
    pub requires_external_id: bool,
    pub external_id_namespace: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct CdTrack {
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub composer: String,
    pub disc: Option<u32>,
    pub number: Option<u32>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CdCandidate {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub description: String,
    pub image_url: Option<String>,
    #[serde(default)]
    pub tracks: Vec<CdTrack>,
    pub candidate_token: String,
}

// 只有两侧都只有一张碟时，才能将未编号碟与有编号碟一一对应。
fn candidate_discs(tracks: &[CdTrack], original: &[AlbumDisc]) -> Vec<AlbumDisc> {
    let mut groups = BTreeMap::<u16, Vec<&CdTrack>>::new();
    for track in tracks {
        let number = track.disc.unwrap_or(0).min(1000) as u16;
        groups.entry(number).or_default().push(track);
    }
    let single = groups.len() == 1 && original.len() == 1;
    let mut result = Vec::with_capacity(groups.len());
    for (number, tracks) in groups {
        let old = original
            .iter()
            .find(|disc| disc.number == number || single && (disc.number == 0 || number == 0));
        let mut prior: HashMap<_, _> = old
            .into_iter()
            .flat_map(|disc| &disc.tracks)
            .map(|track| (track.number, track))
            .collect();
        let mut disc = AlbumDisc {
            number: if number == 0 && single {
                original[0].number
            } else {
                number
            },
            tracks: Vec::with_capacity(tracks.len()),
            cover_image: old.and_then(|disc| disc.cover_image.clone()),
        };
        // 给缺少编号的曲目分配空位，保留候选中明确给出的曲号。
        let reserved: HashSet<_> = tracks.iter().filter_map(|t| t.number).collect();
        let mut unused = (1..=999).filter(|n| !reserved.contains(n));
        for track in tracks {
            let index = match track.number {
                None | Some(0) => unused.next().unwrap_or(1000),
                Some(n) => n.min(1000),
            } as u16;
            let previous = prior.remove(&index);
            disc.tracks.push(DiscTrack {
                number: index,
                title: track.title.clone(),
                composer: if track.composer.is_empty() {
                    previous.map(|t| t.composer.clone()).unwrap_or_default()
                } else {
                    track.composer.clone()
                },
                source: previous.map(|t| t.source.clone()).unwrap_or_default(),
                cue: previous.and_then(|t| t.cue),
            });
        }
        result.push(disc);
    }
    result
}

impl CdAlbumInput {
    pub fn apply_candidate(
        &mut self,
        field: &str,
        candidate: &CdCandidate,
        disc_toc: Option<&str>,
    ) {
        if !FIELDS.contains(&field) {
            return;
        }
        if field != "artwork" {
            self.title = if candidate.album.is_empty() {
                &candidate.title
            } else {
                &candidate.album
            }
            .clone();
            if !candidate.artist.is_empty() {
                self.credits.retain(|c| c.role != "artist");
                self.credits.push(Credit {
                    role: "artist".into(),
                    name: candidate.artist.clone(),
                });
            }
            if !candidate.tracks.is_empty() {
                self.discs = candidate_discs(&candidate.tracks, &self.discs);
            }
            if !candidate.description.is_empty() {
                self.description.clone_from(&candidate.description);
            }
        }
        if let Some(url) = candidate
            .image_url
            .as_ref()
            .filter(|image| crate::work_images::work_image_url(image).is_ok())
        {
            self.cover_url = Some(url.clone());
            self.cover_image = None;
        }
        if self.discs.len() > 1 {
            self.disc_toc = None;
        } else if let Some(toc) = disc_toc.map(str::trim).filter(|toc| !toc.is_empty()) {
            self.disc_toc = Some(toc.to_owned());
        }
    }
}

fn plugin_id(raw: &str) -> Result<&str> {
    if raw.len() > 128 || raw.split('.').any(|part| check_id(part).is_err()) {
        return Err("Invalid scraper identifier.".into());
    }
    Ok(raw)
}

impl ServerSession {
    pub async fn cd_scrapers(&self) -> Result<Vec<CdScraper>> {
        let result: Items<CdScraper> =
            decode(self.send(Method::GET, self.url("scrapers"), None).await?).await?;
        Ok(result
            .items
            .into_iter()
            .filter_map(|mut source| {
                source
                    .fields
                    .retain(|field| FIELDS.contains(&field.as_str()));
                (!source.fields.is_empty()).then_some(source)
            })
            .collect())
    }

    pub async fn search_cd(
        &self,
        scraper: &CdScraper,
        field: &str,
        title: &str,
        disc_toc: &str,
        external_id: &str,
    ) -> Result<Vec<CdCandidate>> {
        if !scraper.available
            || !FIELDS.contains(&field)
            || !scraper.fields.iter().any(|f| f == field)
        {
            return Err("The CD scraper is unavailable for this field.".into());
        }
        let mut query = json!({});
        if scraper.requires_disc_toc {
            if disc_toc.trim().is_empty() {
                return Err("Enter the CD table of contents.".into());
            }
            query["discToc"] = json!(disc_toc.trim());
        } else if !title.trim().is_empty() {
            query["title"] = json!(title.trim());
        }
        if !external_id.trim().is_empty() {
            query["externalId"] = json!(external_id.trim());
        }
        if !query.as_object().is_some_and(|q| !q.is_empty())
            || scraper.requires_external_id && external_id.trim().is_empty()
        {
            return Err("Enter a supported CD search query.".into());
        }
        let path = format!("scrapers/{}/search", plugin_id(&scraper.plugin_id)?);
        let items: Items<CdCandidate> = decode(
            self.cd_request(
                Method::POST,
                &path,
                &json!({"field":field,"query":query}),
                &[],
                45,
            )
            .await?,
        )
        .await?;
        if items
            .items
            .iter()
            .any(|item| item.id.is_empty() || item.candidate_token.is_empty())
        {
            return Err("Invalid CD scraper candidates.".into());
        }
        Ok(items.items)
    }

    pub async fn select_cd_candidate(
        &self,
        work_id: &str,
        revision: u64,
        scraper: &str,
        field: &str,
        candidate: &CdCandidate,
        key: &str,
    ) -> Result<u64> {
        if !FIELDS.contains(&field) || candidate.candidate_token.is_empty() {
            return Err("Invalid CD scraper selection.".into());
        }
        let path = format!("works/{}/scraped-fields/{field}", check_id(work_id)?);
        let body = json!({"expectedRevision":revision,"pluginId":plugin_id(scraper)?,"candidateToken":candidate.candidate_token});
        #[derive(Deserialize)]
        struct Saved {
            revision: u64,
        }
        let saved: Saved = decode(
            self.send_with_headers(
                Method::PUT,
                self.url(&path),
                Some(&body),
                &[("Idempotency-Key", key)],
            )
            .await?,
        )
        .await?;
        if saved.revision <= revision {
            return Err("Unexpected CD selection revision.".into());
        }
        Ok(saved.revision)
    }
}
