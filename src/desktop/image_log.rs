use log::{Level, LevelFilter, Log, Metadata, Record};
use std::{
    fs::{self, OpenOptions},
    io::{self, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

const MAX_BYTES: u64 = 256 * 1024;

struct ImageLog {
    dir: Option<PathBuf>,
}

pub(crate) fn init(dir: Option<PathBuf>) {
    if log::set_boxed_logger(Box::new(ImageLog { dir })).is_ok() {
        log::set_max_level(LevelFilter::Warn);
    }
}

impl Log for ImageLog {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        metadata.target() == "musicfs::images" && metadata.level() <= Level::Warn
    }

    fn log(&self, record: &Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let timestamp = SystemTime::UNIX_EPOCH
            .elapsed()
            .unwrap_or_default()
            .as_secs();
        let mut line = format!("{timestamp} {} {}", record.level(), record.args());
        line.truncate(line.floor_char_boundary(1024));
        line.push('\n');
        if let Some(dir) = &self.dir {
            if append(dir, &line).is_ok() {
                return;
            }
        }
        let _ = io::stderr().write_all(line.as_bytes());
    }

    fn flush(&self) {}
}

fn append(dir: &Path, line: &str) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("images.log"))?;
    // 持锁进行大小判断和整行写入，多个客户端进程共享同一日志。
    file.lock()?;
    let end = file.seek(SeekFrom::End(0))?;
    if end.saturating_add(line.len() as u64) > MAX_BYTES {
        file.set_len(0)?;
        file.rewind()?;
    }
    file.write_all(line.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_image_warnings_reach_the_bounded_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("images.log");
        let log = ImageLog {
            dir: Some(dir.path().into()),
        };
        let emit = |level, target| {
            log.log(
                &Record::builder()
                    .level(level)
                    .target(target)
                    .args(format_args!("Unrecognized image signature"))
                    .build(),
            )
        };
        emit(Level::Warn, "musicfs::network");
        emit(Level::Info, "musicfs::images");
        assert!(!path.exists());
        fs::write(&path, vec![b' '; MAX_BYTES as usize]).unwrap();
        emit(Level::Warn, "musicfs::images");
        let result = fs::read_to_string(&path).unwrap();
        assert!(result.ends_with(" WARN Unrecognized image signature\n"));
        assert!(result.len() < 64);
    }
}
