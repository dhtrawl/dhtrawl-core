use super::{is_padding_file, Info};
use regex::Regex;
use std::path::Path;
use std::sync::OnceLock;

pub const MAX_INDEXED_STRING_BYTES: usize = 2048;
pub const MIN_NAME_BYTES: usize = 8;
pub const MIN_SIZE_BYTES: i64 = 1024;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum BanError {
    #[error("name too short")]
    NameTooShort,
    #[error("name too long")]
    NameTooLong,
    #[error("file path too long")]
    FilePathTooLong,
    #[error("negative file length")]
    NegativeFileLength,
    #[error("size too small")]
    SizeTooSmall,
    #[error("meta info contains an invalid utf8 string")]
    InvalidUtf8,
    #[error("deceptive executable release")]
    DeceptiveExecutable,
    #[error("claimed size bait")]
    ClaimedSizeBait,
}

pub fn check(info: &Info) -> Result<(), BanError> {
    name_length_checker(info, MIN_NAME_BYTES, MAX_INDEXED_STRING_BYTES)?;
    size_checker(info, MIN_SIZE_BYTES)?;
    utf8_checker(info)?;
    deceptive_checker(info)?;
    claimed_size_bait_checker(info)?;
    Ok(())
}

pub fn name_length_checker(info: &Info, min: usize, max: usize) -> Result<(), BanError> {
    let name_len = info.best_name().len();
    if name_len < min {
        return Err(BanError::NameTooShort);
    }
    if max > 0 && name_len > max {
        return Err(BanError::NameTooLong);
    }
    if max > 0 {
        for file in &info.files {
            if file.display_path(info).len() > max {
                return Err(BanError::FilePathTooLong);
            }
        }
    }
    Ok(())
}

pub fn size_checker(info: &Info, min: i64) -> Result<(), BanError> {
    if info.length < 0 {
        return Err(BanError::NegativeFileLength);
    }
    for f in &info.files {
        if f.length < 0 {
            return Err(BanError::NegativeFileLength);
        }
    }
    if info.total_length() < min {
        return Err(BanError::SizeTooSmall);
    }
    Ok(())
}

pub fn utf8_checker(info: &Info) -> Result<(), BanError> {
    let mut strings = Vec::with_capacity(info.files.len() + 1);
    strings.push(info.best_name().to_string());
    for file in &info.files {
        strings.push(file.display_path(info));
    }
    for s in strings {
        if !is_valid_utf8_and_no_nul(&s) {
            return Err(BanError::InvalidUtf8);
        }
    }
    Ok(())
}

fn is_valid_utf8_and_no_nul(s: &str) -> bool {
    std::str::from_utf8(s.as_bytes()).is_ok() && !s.contains('\0')
}

fn extension_list() -> &'static str {
    "exe|msi|scr|bat|cmd|com|pif|vbs|vbe|js|jse|wsf|wsh|hta|lnk|ps1|cpl|reg"
}

fn media_extensions() -> &'static [&'static str] {
    &[
        "mp4", "mkv", "avi", "mov", "wmv", "flv", "m4v", "mpg", "mpeg", "ts", "vob", "webm", "mp3",
        "flac", "aac", "ogg", "wav", "m4a", "m4b", "pdf", "epub", "mobi", "azw3", "cbz", "cbr",
    ]
}

fn is_executable_ext(ext: &str) -> bool {
    extension_list().split('|').any(|e| e == ext)
}

fn is_media_ext(ext: &str) -> bool {
    media_extensions().contains(&ext)
}

fn file_extension_lower(path: &str) -> String {
    let normalized = path.replace('\\', "/");
    let base = Path::new(&normalized)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(&normalized);
    match Path::new(base).extension().and_then(|e| e.to_str()) {
        Some(ext) if !ext.is_empty() => ext.to_ascii_lowercase(),
        _ => String::new(),
    }
}

fn has_double_extension_lure(path: &str) -> bool {
    let normalized = path.replace('\\', "/");
    let base = Path::new(&normalized)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(&normalized);
    let ext = Path::new(base)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("");
    if ext.is_empty() || !is_executable_ext(&ext.to_ascii_lowercase()) {
        return false;
    }
    let without_exec = &base[..base.len().saturating_sub(ext.len() + 1)];
    let prev_ext = Path::new(without_exec)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("");
    if prev_ext.is_empty() {
        return false;
    }
    is_media_ext(&prev_ext.to_ascii_lowercase())
}

fn video_episode_claim_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)(?:^|[^a-z0-9])(?:s\d{1,2}e\d{1,2}|\d{1,2}x\d{2})(?:[^a-z0-9]|$)").unwrap()
    })
}

fn video_year_claim_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\b(?:19|20)\d{2}\b").unwrap())
}

fn video_tag_claim_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)(?:^|[^a-z0-9])(?:2160p|1080p|720p|480p|4k|uhd|web-?dl|webrip|bluray|bdrip|brrip|hdrip|dvdrip|camrip|hdcam|telesync|x264|x265|h\.?264|h\.?265|hevc|xvid|av1)(?:[^a-z0-9]|$)").unwrap()
    })
}

fn software_game_keywords_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)(?:^|[^a-z0-9])(?:repack|codex|skidrow|plaza|fitgirl|dodi|empress|elamigos|gog|crack|keygen|patch|portable|installer|setup|linux|windows|macos|android|pc[\s._-]*game|game|iso|software|app|sdk|driver|firmware)(?:[^a-z0-9]|$)").unwrap()
    })
}

fn claims_video_release(name: &str) -> bool {
    if video_episode_claim_regex().is_match(name) {
        return true;
    }
    video_year_claim_regex().is_match(name) && video_tag_claim_regex().is_match(name)
}

pub fn deceptive_checker(info: &Info) -> Result<(), BanError> {
    let name = info.best_name();
    let mut total_size = 0i64;
    let mut exec_size = 0i64;
    let mut media_size = 0i64;

    if info.files.is_empty() {
        if has_double_extension_lure(name) {
            return Err(BanError::DeceptiveExecutable);
        }
        if info.length > 0 {
            total_size = info.length;
            let ext = file_extension_lower(name);
            if is_executable_ext(&ext) {
                exec_size = info.length;
            } else if is_media_ext(&ext) {
                media_size = info.length;
            }
        }
    } else {
        for file in &info.files {
            if is_padding_file(file, info) {
                continue;
            }
            let display = file.display_path(info);
            if has_double_extension_lure(&display) {
                return Err(BanError::DeceptiveExecutable);
            }
            if file.length <= 0 {
                continue;
            }
            total_size += file.length;
            let ext = file_extension_lower(&display);
            if is_executable_ext(&ext) {
                exec_size += file.length;
            } else if is_media_ext(&ext) {
                media_size += file.length;
            }
        }
    }

    if total_size > 0
        && exec_size as f64 > total_size as f64 * 0.5
        && (media_size as f64) < total_size as f64 * 0.1
        && claims_video_release(name)
        && !software_game_keywords_regex().is_match(name)
    {
        return Err(BanError::DeceptiveExecutable);
    }
    Ok(())
}

fn claimed_size_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)(?:^|[\s._\-\[\(\/])(\d+(?:[.,]\d+)?)\s*(gb|gib|tb|tib|mb|mib)(?:$|[\s._\-\]\)\/])").unwrap()
    })
}

fn hardware_spec_context_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)\b(?:ram|ddr\d?|vram|ssd|hdd|nvme|usb|rom|memory|storage|flash|sd|gpu|swap|cache|card)\b").unwrap()
    })
}

const MAX_SANITY_CLAIMED_BYTES: f64 = 100_000_000_000_000.0;

fn non_padding_total_size(info: &Info) -> i64 {
    if info.files.is_empty() {
        return info.length;
    }
    info.files
        .iter()
        .filter(|f| !is_padding_file(f, info))
        .filter(|f| f.length > 0)
        .map(|f| f.length)
        .sum()
}

fn size_unit_multiplier(unit: &str) -> u64 {
    match unit.to_ascii_lowercase().as_str() {
        "mb" => 1_000_000,
        "mib" => 1 << 20,
        "gb" => 1_000_000_000,
        "gib" => 1 << 30,
        "tb" => 1_000_000_000_000,
        "tib" => 1 << 40,
        _ => 0,
    }
}

fn floor_char_boundary(s: &str, mut index: usize) -> usize {
    index = index.min(s.len());
    while index > 0 && !s.is_char_boundary(index) {
        index -= 1;
    }
    index
}

fn ceil_char_boundary(s: &str, mut index: usize) -> usize {
    index = index.min(s.len());
    while index < s.len() && !s.is_char_boundary(index) {
        index += 1;
    }
    index
}

pub fn claimed_size_bait_checker(info: &Info) -> Result<(), BanError> {
    let actual_size = non_padding_total_size(info);
    if actual_size <= 0 {
        return Ok(());
    }
    let name = info.best_name();
    for cap in claimed_size_regex().captures_iter(name) {
        let Some(whole) = cap.get(0) else { continue };
        let Some(num_m) = cap.get(1) else { continue };
        let Some(unit_m) = cap.get(2) else { continue };
        let prefix_start = floor_char_boundary(name, whole.start().saturating_sub(16));
        let suffix_end = ceil_char_boundary(name, (whole.end() + 16).min(name.len()));
        if hardware_spec_context_regex().is_match(&name[prefix_start..num_m.start()])
            || hardware_spec_context_regex().is_match(&name[unit_m.end()..suffix_end])
        {
            continue;
        }
        let num_str = num_m.as_str().replace(',', ".");
        let Ok(val) = num_str.parse::<f64>() else {
            continue;
        };
        if val <= 0.0 {
            continue;
        }
        let claimed_float = val * size_unit_multiplier(unit_m.as_str()) as f64;
        if claimed_float <= 0.0 || claimed_float > MAX_SANITY_CLAIMED_BYTES {
            continue;
        }
        let claimed = claimed_float as u64;
        let actual = actual_size as u64;
        if (claimed >= 1_000_000_000 && actual < 10_000_000 && claimed / actual >= 50)
            || (claimed >= 500_000_000 && actual < 5_000_000 && claimed / actual >= 100)
        {
            return Err(BanError::ClaimedSizeBait);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::metainfo::FileInfo;

    fn info(name: &str, length: i64) -> Info {
        Info {
            name: name.to_string(),
            length,
            ..Default::default()
        }
    }

    #[test]
    fn name_length_rules() {
        assert_eq!(
            name_length_checker(&info("short", 100), 8, 2048),
            Err(BanError::NameTooShort)
        );
        assert!(name_length_checker(&info("Valid.Torrent.Name.2026", 100), 8, 2048).is_ok());
        let too_long = "x".repeat(2049);
        assert_eq!(
            name_length_checker(&info(&too_long, 100), 8, 2048),
            Err(BanError::NameTooLong)
        );
        let mut too_long_path = info("Valid.Torrent.Name.2026", 100);
        too_long_path.files.push(FileInfo {
            path: vec!["d".repeat(2049)],
            length: 100,
            attr: None,
        });
        assert_eq!(
            name_length_checker(&too_long_path, 8, 2048),
            Err(BanError::FilePathTooLong)
        );
    }

    #[test]
    fn size_and_utf8_rules() {
        assert_eq!(
            size_checker(&info("valid", -1), 1024),
            Err(BanError::NegativeFileLength)
        );
        assert_eq!(
            size_checker(&info("valid", 100), 1024),
            Err(BanError::SizeTooSmall)
        );
        assert!(size_checker(&info("valid", 1024), 1024).is_ok());
        let mut nul = info("valid", 1024);
        nul.name = "valid\0name".to_string();
        assert_eq!(utf8_checker(&nul), Err(BanError::InvalidUtf8));
    }

    #[test]
    fn deceptive_vectors_match_go() {
        assert_eq!(
            deceptive_checker(&info("Movie.2024.1080p.mkv.exe", 500_000)),
            Err(BanError::DeceptiveExecutable)
        );
        let book = Info {
            name: "Some.Book.Release".to_string(),
            files: vec![
                FileInfo {
                    path: vec!["Book.pdf.lnk".to_string()],
                    length: 4096,
                    attr: None,
                },
                FileInfo {
                    path: vec!["readme.txt".to_string()],
                    length: 512,
                    attr: None,
                },
            ],
            length: 0,
            ..Default::default()
        };
        assert_eq!(deceptive_checker(&book), Err(BanError::DeceptiveExecutable));

        assert_eq!(
            deceptive_checker(&info("Dune.Part.Two.2024.1080p.WEB-DL.x264.exe", 2_000_000)),
            Err(BanError::DeceptiveExecutable)
        );
        let severance = Info {
            name: "Severance.S02E01.1080p.WEB-DL".to_string(),
            files: vec![
                FileInfo {
                    path: vec![".pad".to_string(), "10000000".to_string()],
                    length: 10_000_000,
                    attr: None,
                },
                FileInfo {
                    path: vec!["CodecInstaller.msi".to_string()],
                    length: 5_000_000,
                    attr: None,
                },
                FileInfo {
                    path: vec!["ReadMe.txt".to_string()],
                    length: 1_000,
                    attr: None,
                },
            ],
            length: 0,
            ..Default::default()
        };
        assert_eq!(
            deceptive_checker(&severance),
            Err(BanError::DeceptiveExecutable)
        );

        assert!(deceptive_checker(&info("Cyberpunk.2077.FitGirl.Repack", 20_000_000_000)).is_ok());
        assert!(deceptive_checker(&info("Some.Game.2024.CODEX", 2_000_000)).is_ok());
        assert!(deceptive_checker(&info("Windows.11.2024.Setup.exe", 5_000_000)).is_ok());
        assert!(deceptive_checker(&info(
            "Dune.Part.Two.2024.1080p.WEB-DL.x264.mkv",
            4_000_000_000
        ))
        .is_ok());
        assert!(deceptive_checker(&info("Valid.Movie.2024.1080p.mkv", 2_000_000_000)).is_ok());
    }

    #[test]
    fn claimed_size_bait_vectors_match_go() {
        assert_eq!(
            claimed_size_bait_checker(&info("Some.Movie.2025.1080p.4.5GB.mkv", 500_000)),
            Err(BanError::ClaimedSizeBait)
        );
        assert_eq!(
            claimed_size_bait_checker(&info("Game.Release.[12 GB].zip", 2_000_000)),
            Err(BanError::ClaimedSizeBait)
        );
        let fake = Info {
            name: "Fake.Movie.700MB.avi".to_string(),
            files: vec![
                FileInfo {
                    path: vec![".pad".to_string(), "200000000".to_string()],
                    length: 200_000_000,
                    attr: None,
                },
                FileInfo {
                    path: vec!["Fake.Movie.700MB.exe".to_string()],
                    length: 1_000_000,
                    attr: None,
                },
            ],
            ..Default::default()
        };
        assert_eq!(
            claimed_size_bait_checker(&fake),
            Err(BanError::ClaimedSizeBait)
        );

        assert!(
            claimed_size_bait_checker(&info("Some.Movie.2025.1080p.4.5GB.mkv", 4_500_000_000))
                .is_ok()
        );
        assert!(
            claimed_size_bait_checker(&info("Compressed.Archive.1GB.Repack.zip", 200_000_000))
                .is_ok()
        );
        assert!(claimed_size_bait_checker(&info(
            "Laptop.Driver.16GB.RAM.256GB.SSD.Utility.zip",
            2_000_000
        ))
        .is_ok());
        assert!(
            claimed_size_bait_checker(&info("Windows.App.64GB.Memory.Patch.zip", 1_500_000))
                .is_ok()
        );
    }
    #[test]
    fn claimed_size_bait_checker_handles_utf8_boundaries() {
        assert_eq!(
            claimed_size_bait_checker(&info("妻妻妻妻妻妻妻妻.4.5GB.mkv", 500_000)),
            Err(BanError::ClaimedSizeBait)
        );
        assert_eq!(
            claimed_size_bait_checker(&info(
                "Some.Movie.2025.1080p.4.5GB.妻妻妻妻妻妻妻妻.mkv",
                500_000
            )),
            Err(BanError::ClaimedSizeBait)
        );
        assert!(
            claimed_size_bait_checker(&info("妻妻妻妻妻妻妻妻.VRAM.4.5GB.mkv", 500_000)).is_ok()
        );
        assert!(claimed_size_bait_checker(&info(
            "Some.Movie.4.5GB.RAM.妻妻妻妻妻妻妻妻.mkv",
            500_000
        ))
        .is_ok());
    }

}
