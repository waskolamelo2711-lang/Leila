use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use ureq::ResponseExt;

pub const STREAMLINE_TAG: &str = "v2.14.16";
pub const STREAMLINE_FILES: [&str; 8] = [
    "sl.interposer.dll",
    "sl.common.dll",
    "sl.dlss.dll",
    "sl.dlss_g.dll",
    "sl.reflex.dll",
    "sl.pcl.dll",
    "nvngx_dlss.dll",
    "nvngx_dlssg.dll",
];
pub const VC_REDIST: &str = "https://aka.ms/vs/17/release/vc_redist.x64.exe";

const CHUNK: u64 = 4 * 1024 * 1024;
// NVIDIA's pinned x64 release asset. A changed asset must be reviewed deliberately.
const STREAMLINE_ARCHIVE_SIZE: u64 = 276_016_170;
const MAX_DOWNLOAD_BYTES: u64 = 512 * 1024 * 1024;

pub fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .user_agent("Leila")
        .timeout_global(Some(std::time::Duration::from_secs(120)))
        .build()
        .into()
}

struct Remote<'a> {
    agent: ureq::Agent,
    url: String,
    len: u64,
    pos: u64,
    buf_start: u64,
    buf: Vec<u8>,
    fetched: u64,
    progress: &'a mut dyn FnMut(u64),
}

impl<'a> Remote<'a> {
    fn open(url: &str, progress: &'a mut dyn FnMut(u64)) -> Result<Remote<'a>, String> {
        let agent = agent();
        let head = agent.head(url).call().map_err(|e| e.to_string())?;
        let len = head
            .headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok())
            .ok_or("the server did not say how big the file is")?;
        if len != STREAMLINE_ARCHIVE_SIZE {
            return Err(format!("NVIDIA's Streamline archive size changed (expected {STREAMLINE_ARCHIVE_SIZE}, got {len}); refusing an unreviewed download."));
        }
        let url = head.get_uri().to_string();
        if !url.starts_with("https://") {
            return Err("The Streamline download did not stay on HTTPS.".into());
        }
        Ok(Remote { agent, url, len, pos: 0, buf_start: 0, buf: Vec::new(), fetched: 0, progress })
    }

    fn fill(&mut self) -> std::io::Result<()> {
        if self.pos >= self.len {
            return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "range starts past the archive"));
        }
        let end = self.pos.saturating_add(CHUNK).min(self.len).saturating_sub(1);
        let expected = usize::try_from(end - self.pos + 1)
            .map_err(|_| std::io::Error::other("invalid range length"))?;
        let mut response = self
            .agent
            .get(&self.url)
            .header("Range", &format!("bytes={}-{}", self.pos, end))
            .call()
            .map_err(std::io::Error::other)?;
        if response.status().as_u16() != 206 {
            return Err(std::io::Error::other("the server ignored the byte-range request; refusing a full or partial archive response"));
        }
        let range = response.headers().get("content-range").and_then(|v| v.to_str().ok());
        if !range.is_some_and(|value| content_range_matches(value, self.pos, end, self.len)) {
            return Err(std::io::Error::other("the server returned a mismatched Content-Range"));
        }
        if let Some(length) = response.headers().get("content-length").and_then(|v| v.to_str().ok()) {
            if length.parse::<usize>().ok() != Some(expected) {
                return Err(std::io::Error::other("the server returned an unexpected range length"));
            }
        }
        // Bound memory even if a server sends more bytes than it declared.
        let mut data = Vec::with_capacity(expected);
        response.body_mut().as_reader().take(expected as u64 + 1).read_to_end(&mut data)?;
        if data.len() != expected {
            return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "the server returned a truncated or oversized byte range"));
        }
        self.buf_start = self.pos;
        self.fetched = self.fetched.saturating_add(data.len() as u64);
        (self.progress)(self.fetched);
        self.buf = data;
        Ok(())
    }
}

impl Read for Remote<'_> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        if out.is_empty() || self.pos >= self.len {
            return Ok(0);
        }
        let buffer_end = self.buf_start.saturating_add(self.buf.len() as u64);
        let inside = self.pos >= self.buf_start && self.pos < buffer_end;
        if !inside {
            self.fill()?;
        }
        let at = usize::try_from(self.pos - self.buf_start)
            .map_err(|_| std::io::Error::other("invalid archive buffer offset"))?;
        let available = self.buf.len().checked_sub(at)
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "archive buffer ended before the requested offset"))?;
        let n = out.len().min(available);
        if n == 0 {
            return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "empty archive range"));
        }
        out[..n].copy_from_slice(&self.buf[at..at + n]);
        self.pos = self.pos.saturating_add(n as u64);
        Ok(n)
    }
}

impl Seek for Remote<'_> {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let next = match to {
            SeekFrom::Start(n) => i128::from(n),
            SeekFrom::End(n) => i128::from(self.len) + i128::from(n),
            SeekFrom::Current(n) => i128::from(self.pos) + i128::from(n),
        };
        if !(0..=i128::from(self.len)).contains(&next) {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "seek outside the archive"));
        }
        self.pos = u64::try_from(next).map_err(|_| std::io::Error::other("invalid archive position"))?;
        Ok(self.pos)
    }
}

fn content_range_matches(value: &str, start: u64, end: u64, total: u64) -> bool {
    value == format!("bytes {start}-{end}/{total}")
}

fn wanted(name: &str) -> Option<String> {
    let lower = name.to_lowercase().replace('\\', "/");
    if lower.contains("/development/") || lower.contains("/debug/") {
        return None;
    }
    let file = lower.rsplit('/').next()?.to_string();
    let in_bin = lower.contains("bin/x64/");
    if in_bin && (STREAMLINE_FILES.contains(&file.as_str()) || (file.contains("license") && file.ends_with(".txt"))) {
        return Some(file);
    }
    if file == "license.txt" && lower.matches('/').count() <= 1 {
        return Some("streamline.license.txt".into());
    }
    None
}

pub fn streamline(into: &Path, report: &mut dyn FnMut(u64, u64)) -> Result<(), String> {
    let url = format!("https://github.com/NVIDIA-RTX/Streamline/releases/download/{STREAMLINE_TAG}/streamline-sdk-{STREAMLINE_TAG}.zip");
    std::fs::create_dir_all(into).map_err(|e| e.to_string())?;
    let total = std::cell::Cell::new(0u64);
    let mut seen = |fetched: u64| report(fetched, total.get().max(fetched));
    let remote = Remote::open(&url, &mut seen)?;
    let mut archive = zip::ZipArchive::new(remote).map_err(|e| e.to_string())?;
    let mut picks = Vec::new();
    let mut size = 0u64;
    for i in 0..archive.len() {
        let entry = archive.by_index_raw(i).map_err(|e| e.to_string())?;
        if entry.is_dir() {
            continue;
        }
        if let Some(target) = wanted(entry.name()) {
            size += entry.compressed_size() + 512;
            picks.push((i, target));
        }
    }
    total.set(size + 65536);
    for (i, target) in picks {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let part = into.join(format!("{target}.part"));
        let mut out = std::fs::File::create(&part).map_err(|e| e.to_string())?;
        std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
        out.flush().map_err(|e| e.to_string())?;
        drop(out);
        std::fs::rename(&part, into.join(&target)).map_err(|e| e.to_string())?;
    }
    if !into.join("sl.interposer.dll").is_file() {
        return Err("NVIDIA's archive did not have the DLSS files".into());
    }
    Ok(())
}

pub fn streamline_ready(dir: &Path) -> bool {
    STREAMLINE_FILES.iter().all(|name| {
        std::fs::metadata(dir.join(name)).is_ok_and(|metadata| metadata.is_file() && metadata.len() > 0)
    })
}

pub fn file(url: &str, to: &Path, report: &mut dyn FnMut(u64, u64)) -> Result<(), String> {
    if !url.starts_with("https://") {
        return Err("Refusing a download that does not use HTTPS.".into());
    }
    let mut response = agent().get(url).call().map_err(|e| e.to_string())?;
    if response.status().as_u16() != 200 {
        return Err(format!("Unexpected HTTP status while downloading ({})", response.status()));
    }
    if !response.get_uri().to_string().starts_with("https://") {
        return Err("The download redirected away from HTTPS.".into());
    }
    let total = response
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);
    if total > MAX_DOWNLOAD_BYTES {
        return Err("The download is larger than the allowed 512 MB limit.".into());
    }
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let part = to.with_extension("part");
    let result = (|| {
        let mut out = std::fs::File::create(&part).map_err(|e| e.to_string())?;
        let mut reader = response.body_mut().as_reader();
        let mut buf = vec![0u8; 256 * 1024];
        let mut got = 0u64;
        loop {
            let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            got = got.saturating_add(n as u64);
            if got > MAX_DOWNLOAD_BYTES {
                return Err("The download exceeded the allowed 512 MB limit.".into());
            }
            out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            report(got, total.max(got));
        }
        if total > 0 && got != total {
            return Err("The download was truncated or did not match its declared size.".into());
        }
        out.flush().map_err(|e| e.to_string())?;
        drop(out);
        std::fs::rename(&part, to).map_err(|e| e.to_string())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_ranges_must_match_exactly() {
        assert!(content_range_matches("bytes 0-4194303/276016170", 0, 4_194_303, 276_016_170));
        assert!(content_range_matches("bytes 4194304-5000000/276016170", 4_194_304, 5_000_000, 276_016_170));
        assert!(!content_range_matches("bytes 0-4194303/276016171", 0, 4_194_303, 276_016_170));
        assert!(!content_range_matches("bytes 1-4194303/276016170", 0, 4_194_303, 276_016_170));
        assert!(!content_range_matches("bytes 0-4194302/276016170", 0, 4_194_303, 276_016_170));
        assert!(!content_range_matches("bytes 0-4194303/*", 0, 4_194_303, 276_016_170));
    }

    #[test]
    fn picks_the_runtime_files() {
        assert_eq!(wanted("streamline-sdk/bin/x64/sl.interposer.dll").as_deref(), Some("sl.interposer.dll"));
        assert_eq!(wanted("bin/x64/nvngx_dlss.dll").as_deref(), Some("nvngx_dlss.dll"));
        assert_eq!(wanted("bin/x64/development/sl.interposer.dll"), None);
        assert_eq!(wanted("bin/x64/sl.imgui.dll"), None);
        assert_eq!(wanted("license.txt").as_deref(), Some("streamline.license.txt"));
        assert_eq!(wanted("bin/x64/nvngx_dlss.license.txt").as_deref(), Some("nvngx_dlss.license.txt"));
    }

    #[test]
    #[ignore]
    fn downloads_streamline() {
        let dir = std::path::PathBuf::from(std::env::var("LEILA_TEST_DIR").expect("LEILA_TEST_DIR"));
        let mut last = (0, 0);
        streamline(&dir, &mut |got, total| last = (got, total)).unwrap();
        assert!(streamline_ready(&dir));
        assert!(last.0 < 200 * 1024 * 1024);
        println!("fetched {} of {} bytes", last.0, last.1);
    }
}
