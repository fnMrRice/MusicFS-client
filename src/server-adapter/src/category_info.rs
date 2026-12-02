use super::categories::local_album_cover;
use crate::{check_id, Result, ServerSession};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlbumInfo {
    album_id: String,
    pub name: String,
    pub original_name: String,
    pub publisher: Option<String>,
    pub release_date: Option<String>,
    pub cover_path: Option<String>,
    pub external_id: Option<String>,
    pub source_links: Vec<SourceLink>,
}

#[derive(Deserialize)]
pub struct SourceLink {
    pub url: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtistInfo {
    artist_id: String,
    pub name: String,
    #[serde(default)]
    pub localized_names: Vec<LocalizedName>,
}

#[derive(Deserialize)]
pub struct LocalizedName {
    pub language: String,
    pub title: String,
}

#[derive(Deserialize)]
pub struct AlbumNotes {
    pub artist: Option<String>,
    pub genre: Option<String>,
    pub description: Option<String>,
    pub publisher: Option<String>,
    pub date: Option<String>,
}

impl ServerSession {
    pub async fn library_album_info(&self, id: &str) -> Result<AlbumInfo> {
        let id = check_id(id)?;
        let mut album: AlbumInfo = self.get(self.url(&format!("library/albums/{id}"))).await?;
        if album.album_id != id {
            return Err("Unexpected album identifier.".into());
        }
        album.cover_path = local_album_cover(album.cover_path);
        Ok(album)
    }

    pub async fn library_artist_info(&self, id: &str) -> Result<ArtistInfo> {
        let id = check_id(id)?;
        let artist: ArtistInfo = self.get(self.url(&format!("library/artists/{id}"))).await?;
        if artist.artist_id != id {
            return Err("Unexpected artist identifier.".into());
        }
        Ok(artist)
    }

    pub async fn saved_album_notes(&self, id: &str) -> Result<Option<AlbumNotes>> {
        #[derive(Deserialize)]
        struct Entry {
            field: String,
            item: AlbumNotes,
        }
        #[derive(Deserialize)]
        struct Fields {
            items: Vec<Entry>,
        }
        let id = check_id(id)?;
        let fields: Fields = self
            .get(self.url(&format!("library/albums/{id}/scraped-fields")))
            .await?;
        Ok(fields
            .items
            .into_iter()
            .find(|f| f.field == "albumDetails")
            .map(|f| f.item))
    }
}
