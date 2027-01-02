use std::fs::{self, File};
use std::io::{self, Read, Seek, Write};
use std::path::Path;

use anyhow::{Context, Result, ensure};
use ignore::{DirEntry, WalkBuilder};
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

/// A prepared ZIP holds its cache entry locked through the upload. Parallel
/// creates can then use the object recorded by the first successful PUT.
pub struct Archive {
    pub file: NamedTempFile,
    pub size: u64,
    pub previous: Option<String>,
    cache: File,
    digest: String,
}

impl Archive {
    pub async fn prepare(config: &Path, dir: &Path, scope: [&str; 3]) -> Result<Self> {
        let cache_dir = config.join("uploads");
        let dir = dir.to_owned();
        let scope = serde_json::to_vec(&scope)?;
        tokio::task::spawn_blocking(move || {
            let file = create_archive(&dir)?;
            let mut hasher = Sha256::new();
            let size = io::copy(&mut file.reopen()?, &mut hasher)?;
            let digest = format!("{:x}", hasher.finalize());

            let key = Sha256::new()
                .chain_update(scope)
                .chain_update(dir.canonicalize()?.as_os_str().as_encoded_bytes())
                .finalize();
            fs::create_dir_all(&cache_dir)?;
            let mut cache = File::options()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(cache_dir.join(format!("{key:x}")))?;
            cache.lock()?;
            let mut entry = String::new();
            cache.read_to_string(&mut entry)?;
            let previous = entry
                .split_once(' ')
                .filter(|(stored, _)| *stored == digest)
                .map(|(_, object)| object.to_owned());
            Ok(Self {
                file,
                size,
                previous,
                cache,
                digest,
            })
        })
        .await?
    }

    pub fn record(mut self, object: &str) -> Result<()> {
        self.cache.rewind()?;
        self.cache.set_len(0)?;
        write!(self.cache, "{} {object}", self.digest)?;
        Ok(())
    }
}

/// Zips a directory on disk, without `.git`, `.fetan` and what `.gitignore` and `.fetanignore` list.
fn create_archive(root: &Path) -> Result<NamedTempFile> {
    let mut zip = ZipWriter::new(NamedTempFile::new()?);
    let mut empty = true;
    for entry in source_files(root) {
        let entry = entry.context("Couldn't scan the directory")?;
        if !entry.file_type().is_some_and(|kind| kind.is_file()) {
            continue;
        }
        zip.start_file_from_path(
            entry.path().strip_prefix(root)?,
            SimpleFileOptions::default().last_modified_time(zip::DateTime::default()),
        )?;
        io::copy(&mut File::open(entry.path())?, &mut zip)?;
        empty = false;
    }
    ensure!(!empty, "There are no files to deploy.");
    Ok(zip.finish()?)
}

fn source_files(root: &Path) -> impl Iterator<Item = Result<DirEntry, ignore::Error>> {
    WalkBuilder::new(root)
        .standard_filters(false)
        .git_ignore(true)
        .require_git(false)
        .add_custom_ignore_filename(".fetanignore")
        .filter_entry(|entry| {
            entry.depth() == 0
                || ![".git", ".fetan"]
                    .map(Some)
                    .contains(&entry.file_name().to_str())
        })
        .sort_by_file_name(Ord::cmp)
        .build()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn archives_only_the_files_to_deploy() {
        let dir = tempfile::tempdir().unwrap();
        for (path, contents) in [
            (".git/config", ""),
            (".fetan/project.json", "{}"),
            (".gitignore", "dist/\n*.log\n"),
            (".fetanignore", "secret.txt\n"),
            (".ignore", "app.ts\n"),
            ("app.ts", "export {}"),
            ("debug.log", ""),
            ("dist/out.js", ""),
            ("secret.txt", ""),
            ("sub/.gitignore", "local.tmp\n"),
            ("sub/keep.ts", ""),
            ("sub/local.tmp", ""),
        ] {
            let path = dir.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, contents).unwrap();
        }

        let archive = create_archive(dir.path()).unwrap();
        let mut zip = zip::ZipArchive::new(archive.reopen().unwrap()).unwrap();
        let mut names: Vec<_> = zip.file_names().map(Result::unwrap).collect();
        names.sort();
        assert_eq!(
            names,
            [
                ".fetanignore",
                ".gitignore",
                ".ignore",
                "app.ts",
                "sub/.gitignore",
                "sub/keep.ts",
            ]
        );
        let app = io::read_to_string(zip.by_name("app.ts").unwrap()).unwrap();
        assert_eq!(app, "export {}");
    }
}
