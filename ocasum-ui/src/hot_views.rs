use gpui::{AnyElement, App, Hsla, Window, div, prelude::*, px};
use hot_ui::HotValue;

#[derive(Clone, Debug, HotValue)]
pub struct HeaderProps {
    pub title: String,
    pub text_color: Hsla,
}

#[hot_ui::hot_ui]
pub fn render_page_header(
    props: &HeaderProps,
    _window: &mut Window,
    _cx: &mut App,
) -> AnyElement {
    div()
        .flex()
        .items_center()
        .w_full()
        .pb(px(4.0))
        .child(
            div()
                .text_xl()
                .text_color(props.text_color)
                .child(props.title.clone()),
        )
        .into_any_element()
}
