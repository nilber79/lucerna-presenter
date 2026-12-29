//! The operator's web pages in the media library, SongSelect lyric videos
//! among them.

use crate::language::{t, tf};
use std::sync::RwLock;

use gpui::{Context, Div, Stateful, div, prelude::*};
use lucerna_storage::settings::WebPageSetting;

use crate::{
    icons::icon,
    operator::OperatorWindow,
    theme,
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

/// Whether to look if someone is signed in to SongSelect: only for those
/// who have lyric videos, and until someone is.
pub(crate) fn check_needed() -> bool {
    let names = NAMES.read().unwrap_or_else(|e| e.into_inner());
    lucerna_media::account() != lucerna_media::Account::SignedIn
        && names
            .iter()
            .any(|p| lucerna_media::is_lyric_video(&p.address))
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
        return lucerna_media::lyric_video_name(address).unwrap_or_else(|| t("Lyric video").into());
    }
    address
        .split_once("://")
        .map_or(address, |(_, rest)| rest)
        .trim_end_matches('/')
        .to_string()
}

/// What the tags of the page at `address` are kept under.
pub(crate) fn tags_key(address: &str) -> String {
    format!("web:{address}")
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
                            push_button("web-add", Some("plus"), t("Add a web address"), true)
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
                    .child(crate::present::info(
                        "web-pages",
                        t(
                            "Paste the address of a web page, a YouTube or Vimeo video, slides on \
                         Canva or Google, or a SongSelect lyric video setlist. Then drag it onto \
                         a slide in Prepare, or add it to the run of show as a row of its own; \
                         it starts when that slide goes live. Canva and \
                         Google slides must be shared so that anyone with the link can see them, \
                         and YouTube doesn\u{2019}t allow anything on top of its videos, so give \
                         them a slide of their own. Right-click a page to rename it or give it tags.",
                        ),
                    )),
            )
            .children(lucerna_media::WEB.then(|| self.lyric_account(cx)))
            .children(
                (!lucerna_media::WEB)
                    .then(|| detail(t("Web pages don\u{2019}t show in this build of Lucerna."))),
            )
    }

    /// Whether lyric videos can play: signed in or not, with the button
    /// that changes it.
    fn lyric_account(&self, cx: &mut Context<Self>) -> Div {
        use lucerna_media::Account;
        let account = lucerna_media::account();
        let (icon_name, color, words, button) = match account {
            Account::SignedIn => ("check", theme::meter_green(), t("Signed in"), t("Open")),
            Account::SignedOut => (
                "triangle-alert",
                theme::alert(),
                t("Not signed in"),
                t("Sign in"),
            ),
            Account::Checking => ("clock", theme::mist(), t("Checking\u{2026}"), t("Sign in")),
            Account::Unknown => ("circle", theme::mist(), t("Not checked yet"), t("Sign in")),
        };
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(icon(icon_name, 16.0, color))
            .child(tf("{LYRIC_VIDEOS}: {words}", &[&LYRIC_VIDEOS, &words]))
            .child(
                push_button("web-sign-in", None, button, false)
                    .tooltip(|_, cx| {
                        crate::present::tooltip_view(
                            t("Opens SongSelect here in Lucerna: sign in, or make setlists.")
                                .into(),
                            cx,
                        )
                    })
                    .on_click(
                        cx.listener(|this, _, window, cx| this.sign_in_to_songselect(window, cx)),
                    ),
            )
            .child(
                icon_button("web-check", "refresh-cw", t("Check again"), false, true).on_click(
                    cx.listener(|_, _, _, cx| {
                        lucerna_media::check_account();
                        cx.notify();
                    }),
                ),
            )
    }

    /// In Present, when the run of show has a lyric video and nobody is
    /// signed in.
    pub(crate) fn lyric_warning(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        if lucerna_media::account() != lucerna_media::Account::SignedOut {
            return None;
        }
        let used = self
            .document
            .read(cx)
            .presentation()
            .items
            .iter()
            .flat_map(|item| &item.slides)
            .filter_map(|slide| slide.background.as_ref())
            .any(|media| lucerna_media::is_lyric_video(&media.path));
        used.then(|| {
            div()
                .id("lyric-warning")
                .flex()
                .flex_none()
                .items_center()
                .gap_3()
                .px_3()
                .py_2()
                .rounded_md()
                .border_1()
                .border_color(theme::alert())
                .child(icon("triangle-alert", 16.0, theme::alert()))
                .child(div().flex_1().min_w_0().child(tf(
                    "{LYRIC_VIDEOS} won\u{2019}t play: nobody is signed in",
                    &[&LYRIC_VIDEOS],
                )))
                .child(
                    push_button("warning-sign-in", None, t("Sign in"), true).on_click(
                        cx.listener(|this, _, window, cx| this.sign_in_to_songselect(window, cx)),
                    ),
                )
        })
    }

    /// Adds what was typed in the address box.
    pub(crate) fn add_web_page(&mut self, text: &str, cx: &mut Context<Self>) {
        if text.is_empty() {
            return;
        }
        let Some(address) = address(text) else {
            let error = tf("\u{201c}{text}\u{201d} is not a web address", &[&text]);
            self.document.update(cx, |d, cx| d.tell(error, cx));
            return;
        };
        self.settings.update(cx, |s, cx| {
            s.update(
                |s| {
                    if !s.web_pages.iter().any(|p| p.address == address) {
                        s.web_pages.push(WebPageSetting {
                            name: String::new(),
                            address: address.clone(),
                        });
                    }
                },
                cx,
            )
        });
        self.ask_for_name(address, cx);
    }

    /// Names a YouTube or Vimeo video by its own title.
    fn ask_for_name(&mut self, address: String, cx: &mut Context<Self>) {
        let Some(ask) = lucerna_media::name_address(&address) else {
            return;
        };
        let answer = cx.background_spawn(async move { crate::fetch::ask_now(&ask) });
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            let Some(title) = answer
                .and_then(|a| serde_json::from_str::<serde_json::Value>(&a).ok())
                .and_then(|a| Some(a["title"].as_str()?.trim().to_string()))
                .filter(|t| !t.is_empty())
            else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                let unnamed = this
                    .settings
                    .read(cx)
                    .get()
                    .web_pages
                    .iter()
                    .any(|p| p.address == address && p.name.is_empty());
                if unnamed {
                    this.name_web_page(&address, title, cx);
                }
            });
        })
        .detach();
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

    /// Gives the page at `from` the address that was typed. Slides in the
    /// open run of show go along.
    pub(crate) fn move_web_page(&mut self, from: &str, text: &str, cx: &mut Context<Self>) {
        if text.is_empty() || text == from {
            return;
        }
        let said = match address(text) {
            None => tf("\u{201c}{text}\u{201d} is not a web address", &[&text]),
            Some(to) if to == from => return,
            Some(to) if self.web_addresses(cx).contains(&to) => {
                t("This address is in the library already.").into()
            }
            Some(to) => {
                self.settings.update(cx, |s, cx| {
                    s.update(
                        |s| {
                            if let Some(page) = s.web_pages.iter_mut().find(|p| p.address == from) {
                                page.address.clone_from(&to);
                            }
                        },
                        cx,
                    )
                });
                self.move_design_tags(&tags_key(from), Some(&tags_key(&to)), cx);
                self.media_library.update(cx, |l, cx| {
                    if l.selected.as_deref() == Some(std::path::Path::new(from)) {
                        l.selected = Some(to.clone().into());
                    }
                    cx.notify();
                });
                let shown = self
                    .document
                    .update(cx, |d, cx| d.move_web_page(from, &to, cx));
                self.ask_for_name(to, cx);
                if !shown {
                    return;
                }
                t("The slides in this run of show use the new address too.").into()
            }
        };
        self.document.update(cx, |d, cx| d.tell(said, cx));
    }

    /// The page's address, to change by clicking in it.
    pub(crate) fn web_address_line(&self, address: &str, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(detail(t("Address")))
            .child(self.boxed_field(
                Field::WebPageAddress(address.to_string()),
                address,
                t("Address"),
                cx,
            ))
    }

    /// Takes a page out of the library; slides that show it keep it.
    pub(crate) fn remove_web_page(&self, address: String, cx: &mut Context<Self>) -> Stateful<Div> {
        icon_button(
            "web-remove",
            "trash-2",
            t("Take it out of the library. Slides that show it keep it."),
            false,
            true,
        )
        .on_click(cx.listener(move |this, _, _, cx| this.forget_web_page(&address, cx)))
    }

    pub(crate) fn forget_web_page(&mut self, address: &str, cx: &mut Context<Self>) {
        self.settings.update(cx, |s, cx| {
            s.update(|s| s.web_pages.retain(|p| p.address != address), cx)
        });
        self.move_design_tags(&tags_key(address), None, cx);
        self.media_library.update(cx, |l, cx| l.deselect(cx));
    }
}

/// The icon and tag of a web address.
pub(crate) fn tag(path: &str) -> &'static str {
    use lucerna_media::Linked;
    if lucerna_media::is_lyric_video(path) {
        return t("LYRIC VIDEO");
    }
    match lucerna_media::player(path) {
        Some((Linked::Video, _)) => t("ONLINE VIDEO"),
        Some((Linked::Pages, _)) => t("ONLINE SLIDES"),
        None => t("WEB"),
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
