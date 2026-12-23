//! SongSelect inside Lucerna: a box over the window with the page, for
//! signing in and for making setlists. The mouse and the keys go to the
//! page while it is open.

use std::{sync::Arc, time::Duration};

use gpui::{
    Context, FocusHandle, FontWeight, KeyDownEvent, Keystroke, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ObjectFit, Pixels, Point, RenderImage, ScrollEvent, Task, Window,
    canvas, div, img, prelude::*, px,
};
use image::{Frame, RgbaImage};
use lucerna_media::{Account, PageEdit, PageInput, SignInPage};

use crate::{
    icons::icon,
    operator::OperatorWindow,
    text_edit, theme,
    ui::{detail, icon_button, push_button},
    web_pages::LYRIC_VIDEOS,
};

/// How often a new picture of the page is looked for.
const LOOK: Duration = Duration::from_millis(33);

/// The page while it is open.
pub(crate) struct SignIn {
    page: SignInPage,
    size: (f32, f32),
    focus: FocusHandle,
    image: Option<Arc<RenderImage>>,
    sequence: Option<u64>,
    /// Where the page is in the window.
    origin: std::rc::Rc<std::cell::Cell<Point<Pixels>>>,
    _looking: Task<()>,
}

impl OperatorWindow {
    /// Opens SongSelect in Lucerna.
    pub(crate) fn sign_in_to_songselect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ui.popover = None;
        let room = window.viewport_size();
        let size = (
            (f32::from(room.width) - 80.0).clamp(400.0, 1200.0).floor(),
            (f32::from(room.height) - 140.0).clamp(300.0, 860.0).floor(),
        );
        let page = match SignInPage::open((size.0 as u32, size.1 as u32), window.scale_factor()) {
            Ok(page) => page,
            Err(error) => {
                let error = format!("Could not open {LYRIC_VIDEOS}: {error}");
                self.document.update(cx, |d, cx| d.tell(error, cx));
                return;
            }
        };
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let looking = cx.spawn(async move |this, cx| {
            let mut before = None;
            loop {
                cx.background_executor().timer(LOOK).await;
                let going = this.update(cx, |this, cx| {
                    let Some(open) = &mut this.sign_in else {
                        return false;
                    };
                    let account = lucerna_media::account();
                    if open.take_frame(cx) || before != Some(account) {
                        before = Some(account);
                        cx.notify();
                    }
                    true
                });
                if !going.unwrap_or(false) {
                    break;
                }
            }
        });
        self.sign_in = Some(SignIn {
            page,
            size,
            focus,
            image: None,
            sequence: None,
            origin: Default::default(),
            _looking: looking,
        });
        cx.notify();
    }

    pub(crate) fn close_sign_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(old) = self.sign_in.take().and_then(|s| s.image) {
            cx.drop_image(old, None);
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// The box with the page, over everything else.
    pub(crate) fn sign_in_layer(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let open = self.sign_in.as_ref()?;
        let (icon_name, color, words) = match lucerna_media::account() {
            Account::SignedIn => (
                "check",
                theme::meter_green(),
                "Signed in. Close this when you are done.",
            ),
            Account::SignedOut => ("triangle-alert", theme::alert(), "Not signed in yet"),
            _ => ("clock", theme::mist(), "Looking whether you are signed in"),
        };
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_3()
            .px_3()
            .h(px(48.0))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(LYRIC_VIDEOS))
            .child(icon(icon_name, 16.0, color))
            .child(div().flex_1().child(words))
            .child(
                icon_button(
                    "sign-in-back",
                    "chevron-left",
                    "The page before",
                    false,
                    true,
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    if let Some(open) = &this.sign_in {
                        open.page.send(PageInput::Back);
                        window.focus(&open.focus, cx);
                    }
                })),
            )
            .child(
                icon_button(
                    "sign-in-window",
                    "external-link",
                    "Open it in a window of its own, if something doesn\u{2019}t work here",
                    false,
                    true,
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.close_sign_in(window, cx);
                    if let Err(error) = lucerna_media::sign_in() {
                        let error = format!("Could not open {LYRIC_VIDEOS}: {error}");
                        this.document.update(cx, |d, cx| d.tell(error, cx));
                    }
                })),
            )
            .child(
                push_button("sign-in-close", None, "Close", true)
                    .on_click(cx.listener(|this, _, window, cx| this.close_sign_in(window, cx))),
            );
        let origin = open.origin.clone();
        let page = div()
            .id("sign-in-page")
            .relative()
            .w(px(open.size.0))
            .h(px(open.size.1))
            .bg(gpui::white())
            .track_focus(&open.focus)
            // The show's keys stay out of what is typed here.
            .key_context(text_edit::CONTEXT)
            .child(
                canvas(
                    move |bounds, _, _| origin.set(bounds.origin),
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(match open.image.clone() {
                Some(image) => img(image)
                    .size_full()
                    .object_fit(ObjectFit::Fill)
                    .into_any_element(),
                None => detail("Opening SongSelect\u{2026}")
                    .p_4()
                    .into_any_element(),
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    if let Some(open) = &this.sign_in {
                        window.focus(&open.focus, cx);
                        open.button(e.position, true, e.click_count);
                    }
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, e: &MouseUpEvent, _, _| {
                    if let Some(open) = &this.sign_in {
                        open.button(e.position, false, e.click_count);
                    }
                }),
            )
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, _| {
                if let Some(open) = &this.sign_in {
                    let (x, y) = open.at(e.position);
                    let held = e.pressed_button == Some(MouseButton::Left);
                    open.page.send(PageInput::Moved { x, y, held });
                }
            }))
            .on_scroll(cx.listener(|this, e: &ScrollEvent, _, cx| {
                cx.stop_propagation();
                if let Some(open) = &this.sign_in {
                    let (x, y) = open.at(e.position);
                    // A notch is three lines, and pages scroll 100 for it.
                    let by = e.delta.pixel_delta(px(33.0));
                    let by = (f32::from(by.x), f32::from(by.y));
                    open.page.send(PageInput::Wheel { x, y, by });
                }
            }))
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                cx.stop_propagation();
                if let Some(open) = &this.sign_in
                    && let Some(input) = key_input(&e.keystroke)
                {
                    open.page.send(input);
                }
            }));
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(gpui::black().opacity(0.6))
                .occlude()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .rounded_lg()
                        .overflow_hidden()
                        .border_1()
                        .border_color(theme::line_strong())
                        .bg(theme::raised())
                        .child(bar)
                        .child(page),
                ),
        )
    }
}

impl SignIn {
    /// Takes the page's newest picture. It is only ever in memory.
    fn take_frame(&mut self, cx: &mut Context<OperatorWindow>) -> bool {
        let Some(frame) = self
            .page
            .frame()
            .filter(|f| self.sequence != Some(f.sequence))
        else {
            return false;
        };
        self.sequence = Some(frame.sequence);
        let pixels = RgbaImage::from_raw(frame.width, frame.height, frame.bgra.clone());
        let Some(pixels) = pixels else {
            return false;
        };
        let image = Arc::new(RenderImage::new([Frame::new(pixels)]));
        if let Some(old) = self.image.replace(image) {
            cx.drop_image(old, None);
        }
        true
    }

    /// A place in the window as a place on the page.
    fn at(&self, position: Point<Pixels>) -> (f32, f32) {
        let on_page = position - self.origin.get();
        (f32::from(on_page.x), f32::from(on_page.y))
    }

    fn button(&self, position: Point<Pixels>, down: bool, clicks: usize) {
        let (x, y) = self.at(position);
        self.page.send(PageInput::Button { x, y, down, clicks });
    }
}

/// What a key does on the page.
fn key_input(key: &Keystroke) -> Option<PageInput> {
    let code = match key.key.as_str() {
        "backspace" => 8,
        "tab" => 9,
        "enter" => 13,
        "escape" => 27,
        "pageup" => 33,
        "pagedown" => 34,
        "end" => 35,
        "home" => 36,
        "left" => 37,
        "up" => 38,
        "right" => 39,
        "down" => 40,
        "delete" => 46,
        letter => {
            let typed = key.key_char.clone().filter(|t| !t.is_empty());
            // AltGr types letters with Ctrl and Alt held.
            let command = (key.modifiers.control || key.modifiers.platform) && !key.modifiers.alt;
            if !command {
                return typed.map(PageInput::Text);
            }
            let edit = match letter {
                "a" => PageEdit::SelectAll,
                "c" => PageEdit::Copy,
                "x" => PageEdit::Cut,
                "v" => PageEdit::Paste,
                "z" => PageEdit::Undo,
                _ => return None,
            };
            return Some(PageInput::Edit(edit));
        }
    };
    let shift = key.modifiers.shift;
    Some(PageInput::Key { code, shift })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_type_and_move_on_the_page() {
        let key = |text: &'static str| key_input(&Keystroke::parse(text).expect("a key"));
        let mut typed = Keystroke::parse("shift-2").expect("a key");
        typed.key_char = Some("@".into());
        assert_eq!(key_input(&typed), Some(PageInput::Text("@".into())));
        assert_eq!(
            key("shift-tab"),
            Some(PageInput::Key {
                code: 9,
                shift: true
            })
        );
        assert_eq!(key("ctrl-v"), Some(PageInput::Edit(PageEdit::Paste)));
        assert_eq!(key("ctrl-q"), None);
    }
}
