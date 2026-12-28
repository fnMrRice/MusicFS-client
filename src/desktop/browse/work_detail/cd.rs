use super::PackageAudio;
use std::collections::{BTreeMap, HashMap, HashSet};

pub(super) fn disc_number(label: &str) -> Option<u16> {
    let label = label.trim_end_matches([' ', ']', ')']).to_ascii_lowercase();
    let prefix = label.trim_end_matches(|c: char| c.is_ascii_digit());
    let n = label[prefix.len()..].parse().ok()?;
    let prefix = prefix.trim_end_matches([' ', '_', '.', '-']);
    (n > 0 && n <= 999 && ["disc", "disk", "cd"].iter().any(|s| prefix.ends_with(s))).then_some(n)
}

pub(super) fn numbered(text: &str) -> Option<(u16, &str)> {
    let text = text.trim();
    let rest = text.trim_start_matches(|c: char| c.is_ascii_digit());
    let n = text[..text.len() - rest.len()].parse().ok()?;
    let title = rest
        .trim_start()
        .strip_prefix(['.', '．', '、', '_', '-', '·'])?
        .trim();
    ((1..=999).contains(&n) && !title.is_empty()).then_some((n, title))
}

fn version_folder(text: &str) -> bool {
    let text = text.trim_matches(['[', ']']).to_ascii_lowercase();
    let mut parts = text.split([' ', '-', '_']).filter(|s| !s.is_empty());
    matches!(
        parts.next(),
        Some(
            "flac"
                | "wav"
                | "mp3"
                | "alac"
                | "m4a"
                | "aac"
                | "ogg"
                | "opus"
                | "ape"
                | "wv"
                | "aiff"
        )
    ) && parts.all(|part| {
        ["kbps", "khz", "bit"].iter().any(|end| {
            part.strip_suffix(end).is_some_and(|n| {
                !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit() || b == b'.')
            })
        })
    })
}

pub(super) fn format_rank(fmt: &str) -> usize {
    [
        "FLAC", "WAV", "ALAC", "AIFF", "APE", "WV", "M4A", "OPUS", "OGG", "AAC", "MP3",
    ]
    .iter()
    .position(|s| *s == fmt)
    .unwrap_or(99)
}

// 文件名与自动生成的简介可能使用不同的连字符间距。
fn manifest_key(s: &str) -> String {
    s.split('-').map(str::trim).collect::<Vec<_>>().join("-")
}

// 按服务端文件包的编码版本规则匹配。手工调整的展示碟号不改变文件归属。
fn edition(path: &str) -> (u16, String) {
    let (directory, file) = path.rsplit_once('/').unwrap_or(("", path));
    let mut disc = 0;
    let mut scope = String::new();
    for folder in directory.split('/').filter(|s| !s.is_empty()) {
        if let Some(n) = disc_number(folder) {
            disc = n;
        } else if !version_folder(folder) {
            scope.push_str(folder);
            scope.push('/');
        }
    }
    scope.push_str(file.rsplit_once('.').map_or(file, |(stem, _)| stem));
    (disc, scope.to_lowercase())
}

// 只隐藏和分碟曲目逐项对应的自动简介，保留用户补写的说明以及不同的曲目清单。
fn repeats_tracks(work: &super::Work) -> bool {
    let mut lines = work
        .description
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .peekable();
    for disc in &work.discs {
        if lines
            .peek()
            .is_some_and(|s| *s == format!("Disc {}", disc.number))
        {
            lines.next();
        }
        for track in &disc.tracks {
            let Some((number, title)) = lines.next().and_then(numbered) else {
                return false;
            };
            if number != track.number
                || title != track.title
                    && (track.composer.is_empty()
                        || manifest_key(title)
                            != manifest_key(&format!("{} - {}", track.composer, track.title)))
            {
                return false;
            }
        }
    }
    lines.next().is_none() && work.discs.iter().any(|d| !d.tracks.is_empty())
}

#[derive(Clone)]
pub(super) struct Version {
    pub index: usize,
    pub format: String,
}
pub(super) struct Recording {
    pub number: Option<u16>,
    pub title: String,
    pub composer: String,
    pub cue: Option<musicfs_player_core::CueRange>,
    pub versions: Vec<Version>,
    order: u32,
}

impl Recording {
    pub fn duration_ms(&self, full_ms: Option<u64>) -> Option<u64> {
        self.cue.map_or(full_ms, |cue| cue.duration_ms(full_ms))
    }
}

pub(super) struct Album {
    pub discs: BTreeMap<u16, Vec<Recording>>,
    pub current: u16,
    pub formats: Vec<String>,
    pub preferred: String,
    pub matches_description: bool,
    pub unlisted: HashSet<usize>,
}

impl Album {
    pub fn from_work(pack: &PackageAudio, work: &super::Work) -> Self {
        if work.discs.is_empty() {
            return Self::new(pack, &work.description);
        }
        let paths: Vec<_> = pack
            .audio
            .iter()
            .map(super::AudioNode::relative_path)
            .collect();
        let mut files = HashMap::<_, HashMap<String, Option<usize>>>::new();
        let mut by_path = HashMap::new();
        for (index, path) in paths.iter().enumerate() {
            let format = pack.audio[index]
                .filename
                .rsplit_once('.')
                .map_or("", |(_, ext)| ext);
            let version = Version {
                index,
                format: format.to_ascii_uppercase(),
            };
            files
                .entry(edition(path))
                .or_default()
                .entry(version.format.clone())
                .and_modify(|id| *id = None)
                .or_insert(Some(index));
            by_path.insert(path.as_str(), version);
        }
        let mut bindings = HashMap::new();
        let mut bound_paths = HashSet::new();
        for t in work.discs.iter().flat_map(|d| &d.tracks) {
            // 同一文件上的多个 CUE 区间只计一次绑定，仍可切换到对应的其他编码。
            if !t.source.is_empty() && bound_paths.insert(t.source.as_str()) {
                *bindings.entry(edition(&t.source)).or_insert(0) += 1;
            }
        }
        let mut unlisted: HashSet<_> = (0..paths.len()).collect();
        let mut discs = BTreeMap::new();
        for disc in &work.discs {
            let mut rows = Vec::with_capacity(disc.tracks.len());
            for track in &disc.tracks {
                let mut versions = Vec::new();
                // 空路径只展示资料，不猜测对应文件。
                if !track.source.is_empty() {
                    let key = edition(&track.source);
                    let exact = by_path.get(track.source.as_str());
                    if let Some(v) = exact {
                        versions.push(v.clone());
                    }
                    // 同名文件存在歧义，或用户分别绑定了不同版本时，只取明确选中的路径。
                    if bindings[&key] == 1 {
                        for (format, index) in files.get(&key).into_iter().flatten() {
                            if let Some(index) = *index {
                                if exact.is_none_or(|v| v.index != index) {
                                    versions.push(Version {
                                        index,
                                        format: format.clone(),
                                    });
                                }
                            }
                        }
                        versions.sort_by_key(|v| {
                            (
                                paths[v.index] != track.source,
                                format_rank(&v.format),
                                v.index,
                            )
                        });
                    }
                    // 分轨可单独点播，原始整轨文件仍保留在「本地副本」中。
                    if track.cue.is_none() {
                        for v in &versions {
                            unlisted.remove(&v.index);
                        }
                    }
                }
                rows.push(Recording {
                    number: Some(track.number),
                    title: track.title.clone(),
                    composer: track.composer.clone(),
                    cue: track.cue,
                    versions,
                    order: 0,
                });
            }
            rows.sort_by_key(|t| t.number);
            discs.insert(disc.number, rows);
        }
        Self::grouped(discs, repeats_tracks(work), unlisted)
    }

    fn grouped(
        discs: BTreeMap<u16, Vec<Recording>>,
        matches_description: bool,
        unlisted: HashSet<usize>,
    ) -> Self {
        let current = discs.range(1..).next().map_or(0, |(&n, _)| n);
        let mut album = Self {
            current,
            discs,
            preferred: String::new(),
            formats: Vec::new(),
            matches_description,
            unlisted,
        };
        album.select(current);
        album
    }

    pub fn select(&mut self, number: u16) {
        let Some(tracks) = self.discs.get(&number) else {
            return;
        };
        self.current = number;
        self.formats.clear();
        for track in tracks.iter().filter(|t| t.versions.len() > 1) {
            for v in &track.versions {
                if !v.format.is_empty() && !self.formats.contains(&v.format) {
                    self.formats.push(v.format.clone());
                }
            }
        }
        self.formats.sort_by_key(|f| format_rank(f));
        if !self.formats.contains(&self.preferred) {
            self.preferred.clear();
        }
    }

    pub fn new(pack: &PackageAudio, description: &str) -> Self {
        let mut discs = BTreeMap::<u16, Vec<Recording>>::new();
        let mut indexes = HashMap::new();
        let mut manifest = HashMap::<String, usize>::new();
        for (index, node) in pack.audio.iter().enumerate() {
            let key = edition(&node.relative_path());
            let disc = if key.0 == 0 {
                disc_number(&pack.name).unwrap_or(0)
            } else {
                key.0
            };
            let (stem, fmt) = node
                .filename
                .rsplit_once('.')
                .unwrap_or((&node.filename, ""));
            let format = fmt.to_ascii_uppercase();
            let parsed = numbered(stem);
            let (number, name) = parsed.map_or((None, stem), |(n, s)| (Some(n), s));
            let (credit, filename_title) = if number.is_some() {
                name.split_once(" - ")
                    .or_else(|| name.split_once('-'))
                    .map_or(("", name), |(a, b)| (a.trim(), b.trim()))
            } else {
                ("", name)
            };
            let title =
                if node.title == node.filename || node.title == stem || node.title.is_empty() {
                    filename_title
                } else {
                    &node.title
                };
            let composer = if node.composers.is_empty() && credit.is_empty() {
                node.artists.join(" / ")
            } else if node.composers.is_empty() {
                credit.to_owned()
            } else {
                node.composers.join(" / ")
            };
            let tracks = discs.entry(disc).or_default();
            let slot = *indexes.entry(key).or_insert(tracks.len());
            if slot == tracks.len() || tracks[slot].versions.iter().any(|v| v.format == format) {
                *manifest.entry(manifest_key(name)).or_default() += 1;
                tracks.push(Recording {
                    number,
                    title: title.to_owned(),
                    composer,
                    cue: None,
                    versions: vec![Version {
                        index,
                        format: format.clone(),
                    }],
                    order: node.order,
                });
            } else {
                tracks[slot].versions.push(Version {
                    index,
                    format: format.clone(),
                });
            }
        }
        for tracks in discs.values_mut() {
            tracks.sort_by_key(|t| (t.number.unwrap_or(u16::MAX), t.order));
            for track in tracks {
                track.versions.sort_by_key(|v| format_rank(&v.format));
            }
        }
        let matches_description = !manifest.is_empty()
            && description
                .lines()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .all(|s| {
                    if disc_number(s).is_some() && numbered(s).is_none() {
                        return true;
                    }
                    numbered(s)
                        .and_then(|(_, name)| manifest.get_mut(&manifest_key(name)))
                        .is_some_and(|n| {
                            if *n > 0 {
                                *n -= 1;
                                true
                            } else {
                                false
                            }
                        })
                })
            && manifest.values().all(|n| *n == 0);
        Self::grouped(discs, matches_description, HashSet::new())
    }
}
