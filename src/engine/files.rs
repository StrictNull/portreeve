//! Looking around inside a running container, copying files in and out of it,
//! and saving a volume's contents to a file and putting them back.

use crate::engine::migrate::{HELPER_DIR, drop_helper, helper};
use anyhow::{Context as _, Result, anyhow, bail};
use bollard::Docker;
use bollard::exec::{CreateExecOptions, StartExecOptions, StartExecResults};
use bollard::query_parameters::{
    DownloadFromContainerOptionsBuilder, ListImagesOptions, UploadToContainerOptionsBuilder,
};
use futures_util::{StreamExt as _, TryStreamExt as _};
use std::path::{Path, PathBuf};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Dir,
    File,
    Link,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub kind: Kind,
    pub size: u64,
    pub modified: String,
    pub mode: String,
    /// Where a link points.
    pub target: Option<String>,
}

/// Reads one line of `ls -lA`.
fn parse_line(line: &str) -> Option<Entry> {
    let mode = line.split_whitespace().next()?;
    let kind = match mode.chars().next()? {
        'd' => Kind::Dir,
        '-' => Kind::File,
        'l' => Kind::Link,
        'c' | 'b' | 'p' | 's' => Kind::Other,
        _ => return None,
    };
    if mode.len() < 10 {
        return None;
    }
    // Devices show "major, minor" where others show a size.
    let device = matches!(mode.chars().next(), Some('c' | 'b'));
    let before_name = if device { 9 } else { 8 };
    // Walk past the leading fields, keeping the name's own spaces.
    let mut rest = line;
    let mut fields = Vec::new();
    for _ in 0..before_name {
        rest = rest.trim_start();
        let end = rest.find(char::is_whitespace)?;
        fields.push(&rest[..end]);
        rest = &rest[end..];
    }
    let name = rest.strip_prefix(' ').unwrap_or(rest);
    let (name, target) = match (kind, name.split_once(" -> ")) {
        (Kind::Link, Some((name, target))) => (name, Some(target.to_string())),
        _ => (name, None),
    };
    if name.is_empty() || name == "." || name == ".." {
        return None;
    }
    let date = &fields[before_name - 3..];
    Some(Entry {
        name: name.to_string(),
        kind,
        size: if device { 0 } else { fields[4].parse().ok()? },
        modified: date.join(" "),
        mode: mode.to_string(),
        target,
    })
}

/// Reads what `ls -lA` printed: folders first, then by name.
pub fn parse_listing(output: &str) -> Vec<Entry> {
    let mut entries: Vec<Entry> = output.lines().filter_map(parse_line).collect();
    entries.sort_by(|a, b| {
        (a.kind != Kind::Dir, a.name.to_lowercase())
            .cmp(&(b.kind != Kind::Dir, b.name.to_lowercase()))
    });
    entries
}

/// `/var/log` + `nginx` → `/var/log/nginx`.
pub fn join(dir: &str, name: &str) -> String {
    format!("{}/{name}", dir.trim_end_matches('/'))
}

/// `/var/log/nginx` → `/var/log`; the root stays the root.
pub fn parent(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    match trimmed.rsplit_once('/') {
        Some(("", _)) | None => "/".into(),
        Some((up, _)) => up.to_string(),
    }
}

/// Runs a command in a container and returns what it printed and its exit code.
async fn exec_output(docker: &Docker, id: &str, cmd: Vec<&str>) -> Result<(String, String, i64)> {
    let exec = docker
        .create_exec(
            id,
            CreateExecOptions {
                attach_stdout: Some(true),
                attach_stderr: Some(true),
                env: Some(vec!["LC_ALL=C"]),
                cmd: Some(cmd),
                ..Default::default()
            },
        )
        .await?;
    let started = docker
        .start_exec(&exec.id, None::<StartExecOptions>)
        .await?;
    let StartExecResults::Attached { mut output, .. } = started else {
        bail!("the engine did not attach to the command");
    };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    while let Some(chunk) = output.next().await {
        match chunk? {
            bollard::container::LogOutput::StdErr { message } => err.extend_from_slice(&message),
            other => out.extend_from_slice(&other.into_bytes()),
        }
    }
    let code = docker
        .inspect_exec(&exec.id)
        .await?
        .exit_code
        .unwrap_or_default();
    Ok((
        String::from_utf8_lossy(&out).into_owned(),
        String::from_utf8_lossy(&err).into_owned(),
        code,
    ))
}

/// What is in a folder of a running container.
pub async fn list(docker: Docker, id: String, path: String) -> Result<Vec<Entry>> {
    // The trailing slash makes `ls` look inside a link to a folder.
    let dir = format!("{}/", path.trim_end_matches('/'));
    let (out, err, code) = exec_output(&docker, &id, vec!["ls", "-lA", &dir])
        .await
        .context("this container has no `ls` to look around with")?;
    if code != 0 {
        bail!("{}", err.trim().trim_start_matches("ls: "));
    }
    Ok(parse_listing(&out))
}

/// Writes a stream of an archive to a file.
async fn save_stream(
    stream: impl futures_util::Stream<Item = Result<bytes::Bytes, bollard::errors::Error>>,
    to: &Path,
) -> Result<()> {
    let mut file = tokio::fs::File::create(to).await?;
    futures_util::pin_mut!(stream);
    while let Some(chunk) = stream.try_next().await? {
        file.write_all(&chunk).await?;
    }
    file.flush().await?;
    Ok(())
}

/// A file's contents as the stream an upload wants.
fn file_stream(
    file: tokio::fs::File,
) -> impl futures_util::Stream<Item = std::io::Result<bytes::Bytes>> + Send + 'static {
    futures_util::stream::try_unfold(file, |mut file| async move {
        let mut buffer = vec![0u8; 256 * 1024];
        let n = file.read(&mut buffer).await?;
        buffer.truncate(n);
        Ok((n > 0).then(|| (bytes::Bytes::from(buffer), file)))
    })
}

/// Where a download is kept until it is whole.
fn partial(dest: &Path) -> PathBuf {
    let mut name = dest.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    dest.with_file_name(name)
}

/// Copies a file out of a container to `dest`, or a folder as a `.tar` archive.
pub async fn download(
    docker: Docker,
    id: String,
    path: String,
    dest: PathBuf,
    folder: bool,
) -> Result<()> {
    let options = DownloadFromContainerOptionsBuilder::new()
        .path(&path)
        .build();
    let part = partial(&dest);
    let saved = save_stream(docker.download_from_container(&id, Some(options)), &part).await;
    if let Err(err) = saved {
        let _ = tokio::fs::remove_file(&part).await;
        return Err(err);
    }
    if folder {
        tokio::fs::rename(&part, &dest).await?;
        return Ok(());
    }
    // The engine hands a single file over wrapped in an archive.
    let result = tokio::task::spawn_blocking({
        let (part, dest) = (part.clone(), dest.clone());
        move || -> Result<()> {
            let mut archive = tar::Archive::new(std::fs::File::open(&part)?);
            for entry in archive.entries()? {
                let mut entry = entry?;
                if entry.header().entry_type().is_file() {
                    let mut out = std::fs::File::create(&dest)?;
                    std::io::copy(&mut entry, &mut out)?;
                    return Ok(());
                }
            }
            Err(anyhow!("that is not a regular file"))
        }
    })
    .await?;
    let _ = tokio::fs::remove_file(&part).await;
    result
}

/// Copies files and folders from this machine into a folder of a container.
pub async fn upload(docker: Docker, id: String, dir: String, sources: Vec<PathBuf>) -> Result<()> {
    let packed = tokio::task::spawn_blocking(move || -> Result<std::fs::File> {
        let mut builder = tar::Builder::new(tempfile()?);
        builder.follow_symlinks(false);
        for source in &sources {
            let name = source
                .file_name()
                .ok_or_else(|| anyhow!("{} has no name", source.display()))?;
            if source.is_dir() {
                builder.append_dir_all(name, source)?;
            } else {
                builder.append_path_with_name(source, name)?;
            }
        }
        let mut file = builder.into_inner()?;
        std::io::Seek::rewind(&mut file)?;
        Ok(file)
    })
    .await??;
    let options = UploadToContainerOptionsBuilder::new().path(&dir).build();
    docker
        .upload_to_container(
            &id,
            Some(options),
            bollard::body_try_stream(file_stream(tokio::fs::File::from_std(packed))),
        )
        .await?;
    Ok(())
}

/// A file that is gone as soon as it is closed.
fn tempfile() -> std::io::Result<std::fs::File> {
    let path = std::env::temp_dir().join(format!(
        "portreeve-{}-{}.tar",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default()
    ));
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&path)?;
    // Unlinked while open: the space is freed when the handle closes. Where
    // an open file cannot be removed, it is left for the system to clear.
    let _ = std::fs::remove_file(&path);
    Ok(file)
}

/// Any image will do for a container that is never started.
async fn helper_image(docker: &Docker) -> Result<String> {
    docker
        .list_images(None::<ListImagesOptions>)
        .await?
        .into_iter()
        .find_map(|image| {
            image
                .repo_tags
                .into_iter()
                .find(|tag| !tag.contains("<none>"))
        })
        .ok_or_else(|| {
            anyhow!("the engine needs at least one image for this; pull any, such as alpine")
        })
}

/// Saves everything in a volume to a `.tar` file.
pub async fn backup_volume(docker: Docker, volume: String, dest: PathBuf) -> Result<()> {
    let image = helper_image(&docker).await?;
    let holder = helper(&docker, &image, &volume, true).await?;
    let options = DownloadFromContainerOptionsBuilder::new()
        .path(&format!("{HELPER_DIR}/."))
        .build();
    let part = partial(&dest);
    let saved = save_stream(
        docker.download_from_container(&holder, Some(options)),
        &part,
    )
    .await;
    drop_helper(&docker, &holder).await;
    match saved {
        Ok(()) => Ok(tokio::fs::rename(&part, &dest).await?),
        Err(err) => {
            let _ = tokio::fs::remove_file(&part).await;
            Err(err)
        }
    }
}

/// Unpacks a `.tar` file into a volume, over what is there.
pub async fn restore_volume(docker: Docker, volume: String, source: PathBuf) -> Result<()> {
    let file = tokio::fs::File::open(&source).await?;
    let image = helper_image(&docker).await?;
    let holder = helper(&docker, &image, &volume, false).await?;
    let options = UploadToContainerOptionsBuilder::new()
        .path(HELPER_DIR)
        .build();
    let result = docker
        .upload_to_container(
            &holder,
            Some(options),
            bollard::body_try_stream(file_stream(file)),
        )
        .await;
    drop_helper(&docker, &holder).await;
    result.context("the file may not be a tar archive")
}

#[cfg(test)]
mod tests {
    use super::{Entry, Kind, join, parent, parse_listing};

    #[test]
    fn reads_a_listing() {
        let listing = "total 84\n\
            drwxr-xr-x    2 root     root          4096 Nov  5 09:19 bin\n\
            -rw-r--r--    1 root     root           612 Dec  9 21:23 my notes.txt\n\
            lrwxrwxrwx    1 root     root            12 Dec  9  2024 latest -> releases/v2\n\
            crw-rw-rw-    1 root     root        1,   3 Dec 12 07:34 null\n\
            -rwxr-xr-x    1 1000     1000       1048576 Dec 12 07:34 App\n\
            drwxr-xr-x    1 root     root          4096 Dec 12 07:34 .\n\
            ls: something odd\n";
        let entries = parse_listing(listing);
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["bin", "App", "latest", "my notes.txt", "null"]);
        assert_eq!(
            entries[2],
            Entry {
                name: "latest".into(),
                kind: Kind::Link,
                size: 12,
                modified: "Dec 9 2024".into(),
                mode: "lrwxrwxrwx".into(),
                target: Some("releases/v2".into()),
            }
        );
        assert_eq!(entries[1].size, 1_048_576);
        assert_eq!(entries[4].kind, Kind::Other);
    }

    #[test]
    fn walks_paths() {
        assert_eq!(join("/", "etc"), "/etc");
        assert_eq!(join("/var/log/", "nginx"), "/var/log/nginx");
        assert_eq!(parent("/var/log/nginx"), "/var/log");
        assert_eq!(parent("/var"), "/");
        assert_eq!(parent("/"), "/");
    }

    #[test]
    #[ignore = "needs PORTREEVE_TEST_ENGINE"]
    fn copies_files_and_volumes_in_and_out() {
        use super::{backup_volume, download, list, restore_volume, upload};
        use crate::engine::spec::{Spec, run};
        let docker = crate::engine::test_engine();
        let dir = std::env::temp_dir().join(format!("portreeve-files-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("site/img")).unwrap();
        std::fs::write(dir.join("notes.txt"), "hello from outside\n").unwrap();
        std::fs::write(dir.join("site/index.html"), "<h1>hi</h1>").unwrap();
        std::fs::write(dir.join("site/img/dot.bin"), [0u8, 1, 2, 3]).unwrap();
        crate::engine::RT.block_on(async {
            let remove = |name: &'static str| {
                let docker = docker.clone();
                async move {
                    let force = bollard::query_parameters::RemoveContainerOptionsBuilder::new()
                        .force(true)
                        .build();
                    let _ = docker.remove_container(name, Some(force)).await;
                }
            };
            let drop_volume = |name: &'static str| {
                let docker = docker.clone();
                async move {
                    let _ = docker
                        .remove_volume(name, None::<bollard::query_parameters::RemoveVolumeOptions>)
                        .await;
                }
            };
            let boxed = |name: &str, volume: &str| Spec {
                image: "alpine:3.20".into(),
                name: name.into(),
                command: "sleep 600".into(),
                volumes: vec![format!("{volume}:/data")],
                ..Default::default()
            };
            remove("pt-files").await;
            remove("pt-files2").await;
            drop_volume("pt-files-a").await;
            drop_volume("pt-files-b").await;
            let id = run(docker.clone(), boxed("pt-files", "pt-files-a"), true, None)
                .await
                .unwrap();

            // In: a file and a folder. Then they show in the listing.
            upload(
                docker.clone(),
                id.clone(),
                "/data".into(),
                vec![dir.join("notes.txt"), dir.join("site")],
            )
            .await
            .unwrap();
            let entries = list(docker.clone(), id.clone(), "/data".into())
                .await
                .unwrap();
            let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
            assert_eq!(names, ["site", "notes.txt"]);
            assert_eq!(entries[1].size, 19);
            assert!(
                list(docker.clone(), id.clone(), "/nowhere".into())
                    .await
                    .is_err()
            );

            // Out: a file comes back as it was, a folder as an archive.
            let back = dir.join("back.txt");
            download(
                docker.clone(),
                id.clone(),
                "/data/notes.txt".into(),
                back.clone(),
                false,
            )
            .await
            .unwrap();
            assert_eq!(
                std::fs::read_to_string(&back).unwrap(),
                "hello from outside\n"
            );
            let archive = dir.join("site.tar");
            download(
                docker.clone(),
                id.clone(),
                "/data/site".into(),
                archive.clone(),
                true,
            )
            .await
            .unwrap();
            let mut listed: Vec<String> = tar::Archive::new(std::fs::File::open(&archive).unwrap())
                .entries()
                .unwrap()
                .map(|e| e.unwrap().path().unwrap().to_string_lossy().into_owned())
                .collect();
            listed.sort();
            assert!(
                listed.contains(&"site/img/dot.bin".to_string()),
                "{listed:?}"
            );

            // A volume saved to a file and unpacked into another holds the same.
            let saved = dir.join("volume.tar");
            backup_volume(docker.clone(), "pt-files-a".into(), saved.clone())
                .await
                .unwrap();
            restore_volume(docker.clone(), "pt-files-b".into(), saved)
                .await
                .unwrap();
            let other = run(docker.clone(), boxed("pt-files2", "pt-files-b"), true, None)
                .await
                .unwrap();
            let copied = list(docker.clone(), other, "/data/site/img".into())
                .await
                .unwrap();
            assert_eq!(copied.len(), 1);
            assert_eq!(copied[0].size, 4);

            remove("pt-files").await;
            remove("pt-files2").await;
            drop_volume("pt-files-a").await;
            drop_volume("pt-files-b").await;
        });
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
