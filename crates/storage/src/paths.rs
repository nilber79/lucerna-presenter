//! Media paths in files: relative to the presentation's folder when the
//! media sits beside it, so a folder can move to another computer.

use std::path::{Component, Path, PathBuf};

use lucerna_core::{Item, Presentation};

/// Web addresses and `data:` pages are kept exactly as they are.
fn is_address(path: &str) -> bool {
    path.contains("://") || path.starts_with("data:")
}

/// The stored form of `path` for a file saved in `base`.
pub(crate) fn to_stored(path: &str, base: &Path) -> String {
    if is_address(path) || base.as_os_str().is_empty() {
        return path.to_string();
    }
    match Path::new(path).strip_prefix(base) {
        Ok(relative) if is_plain_relative(relative) => relative
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/"),
        _ => path.to_string(),
    }
}

/// The usable form of a stored path for a file opened from `base`.
pub(crate) fn from_stored(stored: &str, base: &Path) -> String {
    if is_address(stored) || Path::new(stored).is_absolute() || looks_absolute(stored) {
        return stored.to_string();
    }
    let mut full = PathBuf::from(base);
    for part in stored.split('/') {
        full.push(part);
    }
    full.to_string_lossy().into_owned()
}

/// A Windows path such as `C:\x` or `\\server\x`, which isn't absolute to
/// `Path` on other systems but must never be joined to a base.
fn looks_absolute(stored: &str) -> bool {
    let bytes = stored.as_bytes();
    stored.starts_with("\\\\")
        || stored.starts_with('/')
        || (bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':')
}

fn is_plain_relative(path: &Path) -> bool {
    !path.as_os_str().is_empty() && path.components().all(|c| matches!(c, Component::Normal(_)))
}

/// Local media files used by `presentation` that don't exist, each listed
/// once, in running order.
pub fn missing_media(presentation: &Presentation) -> Vec<String> {
    let mut media = media_of(&presentation.items);
    media.retain(|path| !Path::new(path).exists());
    media
}

/// Local videos and pictures that `items` use, each listed once, in order.
pub fn media_of(items: &[Item]) -> Vec<String> {
    let mut found = Vec::new();
    for slide in items.iter().flat_map(|item| &item.slides) {
        let pictures = slide.elements.iter().filter_map(|e| match &e.kind {
            lucerna_core::ElementKind::Picture(p) => Some(&p.path),
            _ => None,
        });
        for path in slide.background.iter().map(|m| &m.path).chain(pictures) {
            if !is_address(path) && !found.contains(path) {
                found.push(path.clone());
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_beside_the_file_is_stored_relative() {
        let base = Path::new("/church/services");
        assert_eq!(
            to_stored("/church/services/media/intro.mp4", base),
            "media/intro.mp4"
        );
        assert_eq!(
            PathBuf::from(from_stored("media/intro.mp4", base)),
            base.join("media").join("intro.mp4")
        );
    }

    #[test]
    fn other_media_keeps_its_full_path() {
        let base = Path::new("/church/services");
        assert_eq!(to_stored("/videos/loop.mp4", base), "/videos/loop.mp4");
        assert_eq!(from_stored("/videos/loop.mp4", base), "/videos/loop.mp4");
        assert_eq!(
            from_stored("C:\\Videos\\loop.mp4", base),
            "C:\\Videos\\loop.mp4"
        );
    }

    #[test]
    fn web_addresses_are_untouched() {
        let base = Path::new("/church");
        for address in ["https://example.com/a", "data:text/html;base64,AAAA"] {
            assert_eq!(to_stored(address, base), address);
            assert_eq!(from_stored(address, base), address);
        }
    }
}
