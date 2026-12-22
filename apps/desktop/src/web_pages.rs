//! The operator's web pages in the media library, SongSelect lyric videos
//! among them.

use std::sync::RwLock;

use gpui::{Context, Div, Stateful, div, prelude::*};
use lucerna_storage::settings::WebPageSetting;

use crate::{
    operator::OperatorWindow,
    ui::{Field, detail, icon_button, push_button},
};

/// What CCLI calls its lyric videos.
pub(crate) const LYRIC_VIDEOS: &str = "SongSelect Lyric Videos";

/// The pages' names by address. Slides only know addresses, and names are
/// asked for in places that have no settings at hand.
static NAMES: RwLock<Vec<WebPageSetting>> = RwLock::new(Vec::new());

/// Remembers the pages' names whenever the settings change.
pub(crate) fn remember(pages: &[WebPageSetting]) {
    let mut names = NAMES.write().unwrap_or_else(|e| e.into_inner());
    if *names != pages {
        *names = pages.to_vec();
    }
}

/// Whether `path` is a web address.
pub(crate) fn is_web(path: &str) -> bool {
    path.starts_with("https://") || path.starts_with("http://")
}

/// What to call a web address.
pub(crate) fn name(address: &str) -> String {
    let names = NAMES.read().unwrap_or_else(|e| e.into_inner());
    if let Some(page) = names
        .iter()
        .find(|p| p.address == address && !p.name.is_empty())
    {
        return page.name.clone();
    }
    if lucerna_media::is_lyric_video(address) {
        return "Lyric video".into();
    }
    address
        .split_once("://")
        .map_or(address, |(_, rest)| rest)
        .trim_end_matches('/')
        .to_string()
}

/// The address in what was typed or pasted, if there is one.
fn address(text: &str) -> Option<String> {
    let text = text.trim();
    let address = if text.contains("://") {
        text.to_string()
    } else {
        format!("https://{text}")
    };
    let host = address.split_once("://")?.1.split(['/', '?', '#']).next()?;
    (is_web(&address)
        && !address.contains(char::is_whitespace)
        && (host.contains('.') || host.starts_with("localhost")))
    .then_some(address)
}

impl OperatorWindow {
    /// The pages' addresses.
    pub(crate) fn web_addresses(&self, cx: &Context<Self>) -> Vec<String> {
        let settings = self.settings.read(cx).get();
        settings
            .web_pages
            .iter()
            .map(|p| p.address.clone())
            .collect()
    }

    /// Above the pages: adding one, and signing in.
    pub(crate) fn web_page_tools(&self, cx: &mut Context<Self>) -> Div {
        let adding = self.ui.field == Some(Field::NewWebPage);
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .when(adding, |d| {
                        d.child(self.field(Field::NewWebPage, "", "", cx))
                    })
                    .when(!adding, |d| {
                        d.child(
                            push_button("web-add", Some("plus"), "Add a web address", true)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    // What was just copied is most likely it.
                                    let copied = cx
                                        .read_from_clipboard()
                                        .and_then(|item| item.text())
                                        .filter(|t| t.contains("://"))
                                        .and_then(|t| address(&t))
                                        .unwrap_or_default();
                                    this.edit_field(Field::NewWebPage, &copied, window, cx);
                                })),
                        )
                    })
                    .child(
                        push_button("web-sign-in", Some("external-link"), LYRIC_VIDEOS, false)
                            .tooltip(|_, cx| {
                                crate::present::tooltip_view(
                                    "Sign in to SongSelect and make setlists".into(),
                                    cx,
                                )
                            })
                            .on_click(cx.listener(|this, _, _, cx| this.sign_in_to_songselect(cx))),
                    ),
            )
            .child(div().max_w(gpui::px(620.0)).child(detail(
                "Paste the address of a web page or a SongSelect lyric video setlist. A lyric \
                 video plays when its slide goes live, and pauses and goes back to its start \
                 when the slide leaves.",
            )))
            .children(
                (!lucerna_media::WEB)
                    .then(|| detail("Web pages don\u{2019}t show in this build of Lucerna.")),
            )
    }

    /// Opens the window to sign in to SongSelect in.
    pub(crate) fn sign_in_to_songselect(&mut self, cx: &mut Context<Self>) {
        if let Err(error) = lucerna_media::sign_in() {
            let error = format!("Could not open {LYRIC_VIDEOS}: {error}");
            self.document.update(cx, |d, cx| d.tell(error, cx));
        }
    }

    /// Adds what was typed in the address box.
    pub(crate) fn add_web_page(&mut self, text: &str, cx: &mut Context<Self>) {
        if text.is_empty() {
            return;
        }
        let Some(address) = address(text) else {
            let error = format!("\u{201c}{text}\u{201d} is not a web address");
            self.document.update(cx, |d, cx| d.tell(error, cx));
            return;
        };
        self.settings.update(cx, |s, cx| {
            s.update(
                |s| {
                    if !s.web_pages.iter().any(|p| p.address == address) {
                        s.web_pages.push(WebPageSetting {
                            name: String::new(),
                            address,
                        });
                    }
                },
                cx,
            )
        });
    }

    /// Changes a page's name.
    pub(crate) fn name_web_page(&mut self, address: &str, name: String, cx: &mut Context<Self>) {
        self.settings.update(cx, |s, cx| {
            s.update(
                |s| {
                    if let Some(page) = s.web_pages.iter_mut().find(|p| p.address == address) {
                        page.name = name;
                    }
                },
                cx,
            )
        });
    }

    /// Takes a page out of the library; slides that show it keep it.
    pub(crate) fn remove_web_page(&self, address: String, cx: &mut Context<Self>) -> Stateful<Div> {
        icon_button(
            "web-remove",
            "trash-2",
            "Take it out of the library. Slides that show it keep it.",
            false,
            true,
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            this.settings.update(cx, |s, cx| {
                s.update(|s| s.web_pages.retain(|p| p.address != address), cx)
            });
            this.media_library.update(cx, |l, cx| l.deselect(cx));
        }))
    }
}

/// The icon and tag of a web address.
pub(crate) fn tag(path: &str) -> &'static str {
    if lucerna_media::is_lyric_video(path) {
        "LYRICS"
    } else {
        "WEB"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_told_from_other_text() {
        assert_eq!(
            address(" example.com/a ").as_deref(),
            Some("https://example.com/a")
        );
        assert_eq!(
            address("http://localhost:8080").as_deref(),
            Some("http://localhost:8080")
        );
        assert_eq!(address("Come, Thou Fount"), None);
        assert_eq!(address("fount"), None);
        assert_eq!(address("ftp://example.com"), None);
    }

    #[test]
    fn pages_go_by_their_names() {
        remember(&[WebPageSetting {
            name: "Bulletin".into(),
            address: "https://example.com/b/".into(),
        }]);
        assert_eq!(name("https://example.com/b/"), "Bulletin");
        assert_eq!(name("https://example.com/c/"), "example.com/c");
    }
}
