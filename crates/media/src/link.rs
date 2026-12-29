//! Links to videos and presentations on the internet. What people copy is
//! the address of a page with a video in it; this finds the address of the
//! site's own player, which shows the video and nothing else.

/// What a link opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Linked {
    /// A video on YouTube or Vimeo, in the site's own player.
    Video,
    /// Slides on Canva or Google, which have pages to turn.
    Pages,
}

/// Its characters, if `id` can be an id in an address.
fn id(id: &str) -> Option<&str> {
    let fits = |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'_';
    (!id.is_empty() && id.bytes().all(fits)).then_some(id)
}

/// Seconds, from "90", "90s" or "1h2m3s".
fn seconds(text: &str) -> Option<u32> {
    let (mut all, mut number) = (0u32, 0u32);
    for c in text.chars() {
        let unit = match c {
            'h' => 3600,
            'm' => 60,
            's' => 1,
            _ => {
                number = number.checked_mul(10)?.checked_add(c.to_digit(10)?)?;
                continue;
            }
        };
        all = all.checked_add(number.checked_mul(unit)?)?;
        number = 0;
    }
    all.checked_add(number)
}

/// What `address` opens and the address of its player, if it is a link to
/// something with one.
pub fn player(address: &str) -> Option<(Linked, String)> {
    let (_, rest) = address.trim().split_once("://")?;
    let rest = rest.split('#').next()?;
    let (place, query) = rest.split_once('?').unwrap_or((rest, ""));
    let (host, path) = place.split_once('/')?;
    let host = host.to_lowercase();
    let host = ["www.", "m.", "music."]
        .iter()
        .find_map(|p| host.strip_prefix(p))
        .unwrap_or(&host);
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    let asked = |name: &str| {
        query
            .split('&')
            .filter_map(|p| p.split_once('='))
            .find(|(n, _)| *n == name)
            .map(|(_, value)| value)
    };
    match host {
        "youtube.com" | "youtu.be" | "youtube-nocookie.com" => {
            let video = match parts[..] {
                ["watch"] => asked("v"),
                ["shorts" | "live" | "embed" | "v", video, ..] if video != "videoseries" => {
                    Some(video)
                }
                [video] if host == "youtu.be" => Some(video),
                _ => None,
            };
            let list = asked("list").and_then(id);
            let mut player = match (video.and_then(id), list) {
                (Some(video), _) => format!("https://www.youtube.com/embed/{video}?"),
                (None, Some(list)) => {
                    format!("https://www.youtube.com/embed/videoseries?list={list}&")
                }
                _ => return None,
            };
            player.push_str("autoplay=1&controls=0&rel=0&playsinline=1");
            let start = asked("t").or_else(|| asked("start")).and_then(seconds);
            if let Some(start) = start.filter(|s| *s > 0) {
                player.push_str(&format!("&start={start}"));
            }
            Some((Linked::Video, player))
        }
        "vimeo.com" | "player.vimeo.com" => {
            let at = parts
                .iter()
                .position(|p| p.len() > 4 && p.bytes().all(|b| b.is_ascii_digit()))?;
            // A video that isn't listed has a second code after its number.
            let code = parts.get(at + 1).copied().or_else(|| asked("h"));
            let code = code
                .and_then(id)
                .map_or(String::new(), |code| format!("h={code}&"));
            Some((
                Linked::Video,
                format!(
                    "https://player.vimeo.com/video/{}?{code}autoplay=1&controls=0",
                    parts[at]
                ),
            ))
        }
        "canva.com" => match parts[..] {
            ["design", design, key, ..] if !matches!(key, "view" | "edit" | "watch") => Some((
                Linked::Pages,
                format!(
                    "https://www.canva.com/design/{}/{}/view?embed",
                    id(design)?,
                    id(key)?
                ),
            )),
            ["design", design, ..] => Some((
                Linked::Pages,
                format!("https://www.canva.com/design/{}/view?embed", id(design)?),
            )),
            _ => None,
        },
        "docs.google.com" => match parts[..] {
            ["presentation", "d", "e", slides, ..] => Some((
                Linked::Pages,
                format!(
                    "https://docs.google.com/presentation/d/e/{}/pubembed?start=false&rm=minimal",
                    id(slides)?
                ),
            )),
            ["presentation", "d", slides, ..] => Some((
                Linked::Pages,
                format!(
                    "https://docs.google.com/presentation/d/{}/embed?start=false&rm=minimal",
                    id(slides)?
                ),
            )),
            _ => None,
        },
        _ => None,
    }
}

/// Asks a site's own player where its video is, and keeps it from running
/// into what the site shows after it: it starts over, or holds its last
/// picture. `LOOP` stands for whether it starts over.
pub(crate) const LOOK: &str = r#"(() => {
  const l = window.lucernaVideo ??= { length: 0, since: 0, held: false };
  l.loop = LOOP;
  const now = () => {
    const v = document.querySelector('video');
    const other = document.querySelector('.ad-showing, .ytp-live')
      || /[?&]list=/.test(location.search);
    return v && isFinite(v.duration) && v.duration > 1 && !other ? v : null;
  };
  l.watch ??= setInterval(() => {
    const v = now();
    if (!v) return;
    // The length of something live grows: that has no end.
    if (Math.abs(v.duration - l.length) > 0.5) {
      l.length = v.duration;
      l.since = Date.now();
    }
    const left = v.duration - v.currentTime;
    if (left > 1) l.held = false;
    if (left > 0.25 || (v.paused && !v.ended) || Date.now() - l.since < 3000) return;
    if (l.loop) {
      v.currentTime = 0;
      v.play();
    } else {
      v.pause();
      l.held = true;
    }
  }, 50);
  const v = now();
  return JSON.stringify(v
    ? { at: v.currentTime, length: v.duration, ended: l.held || v.ended } : {});
})()"#;

/// Plays the video, from the start if it was over.
pub(crate) const PLAY: &str = r#"(() => {
  const v = document.querySelector('video');
  if (!v) return;
  if (window.lucernaVideo?.held) v.currentTime = 0;
  v.play();
})()"#;

/// Goes to a place, in seconds. A video that was over plays on from there.
pub(crate) fn seek_to(seconds: f64) -> String {
    format!(
        "(() => {{ const v = document.querySelector('video'); if (!v) return; \
         v.currentTime = {seconds:.2}; \
         if (window.lucernaVideo?.held) {{ window.lucernaVideo.held = false; v.play(); }} }})()"
    )
}

/// Where the name of the video at `address` can be asked for, without an
/// account.
pub fn name_address(address: &str) -> Option<String> {
    let (_, player) = player(address).filter(|(what, _)| *what == Linked::Video)?;
    let (place, query) = player.split_once('?')?;
    if let Some(video) = place.strip_prefix("https://www.youtube.com/embed/") {
        let page = match query.split_once('&').and_then(|(q, _)| q.split_once('=')) {
            Some(("list", list)) => format!("playlist%3Flist%3D{list}"),
            _ => format!("watch%3Fv%3D{video}"),
        };
        return Some(format!(
            "https://www.youtube.com/oembed?format=json&url=https%3A%2F%2Fwww.youtube.com%2F{page}"
        ));
    }
    let video = place.strip_prefix("https://player.vimeo.com/video/")?;
    let code = query
        .strip_prefix("h=")
        .and_then(|q| q.split('&').next())
        .map_or(String::new(), |code| format!("%2F{code}"));
    Some(format!(
        "https://vimeo.com/api/oembed.json?url=https%3A%2F%2Fvimeo.com%2F{video}{code}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(address: &str) -> Option<String> {
        player(address).map(|(_, player)| player)
    }

    #[test]
    fn every_youtube_link_opens_the_player() {
        let plain =
            "https://www.youtube.com/embed/dQw4-9WgX_Q?autoplay=1&controls=0&rel=0&playsinline=1";
        for link in [
            "https://www.youtube.com/watch?v=dQw4-9WgX_Q",
            "https://m.youtube.com/watch?app=desktop&v=dQw4-9WgX_Q&list=RDx",
            "https://youtu.be/dQw4-9WgX_Q?si=abc",
            "https://youtube.com/shorts/dQw4-9WgX_Q",
            "https://www.youtube.com/live/dQw4-9WgX_Q?feature=share",
            "https://www.youtube.com/embed/dQw4-9WgX_Q",
        ] {
            assert_eq!(at(link).as_deref(), Some(plain), "{link}");
        }
        assert!(
            at("https://youtu.be/dQw4-9WgX_Q?t=1m30s")
                .unwrap()
                .ends_with("&start=90")
        );
        assert!(
            at("https://www.youtube.com/playlist?list=PLx-1")
                .unwrap()
                .contains("videoseries?list=PLx-1&")
        );
        assert_eq!(at("https://www.youtube.com/@somebody"), None);
        assert_eq!(at("https://www.youtube.com/"), None);
    }

    #[test]
    fn vimeo_links_keep_their_code() {
        assert_eq!(
            at("https://vimeo.com/833687046").as_deref(),
            Some("https://player.vimeo.com/video/833687046?autoplay=1&controls=0")
        );
        assert_eq!(
            at("https://vimeo.com/833687046/ab12cd").as_deref(),
            Some("https://player.vimeo.com/video/833687046?h=ab12cd&autoplay=1&controls=0")
        );
        assert_eq!(at("https://vimeo.com/blog"), None);
    }

    #[test]
    fn slides_open_without_the_site_around_them() {
        assert_eq!(
            player("https://www.canva.com/design/DAF1/x_Y/edit?utm=1"),
            Some((
                Linked::Pages,
                "https://www.canva.com/design/DAF1/x_Y/view?embed".into()
            ))
        );
        assert_eq!(
            at("https://docs.google.com/presentation/d/1aB/edit#slide=id.p").as_deref(),
            Some("https://docs.google.com/presentation/d/1aB/embed?start=false&rm=minimal")
        );
        assert_eq!(at("https://example.com/watch?v=abc"), None);
    }

    #[test]
    fn names_are_asked_for() {
        assert_eq!(
            name_address("https://youtu.be/abc").as_deref(),
            Some(
                "https://www.youtube.com/oembed?format=json&url=https%3A%2F%2Fwww.youtube.com%2Fwatch%3Fv%3Dabc"
            )
        );
        assert!(
            name_address("https://vimeo.com/833687046/ab12cd")
                .unwrap()
                .ends_with("vimeo.com%2F833687046%2Fab12cd")
        );
        assert_eq!(
            name_address("https://www.canva.com/design/DAF1/x/view"),
            None
        );
    }
}
