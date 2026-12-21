use super::*;
use gpui_kit::{AssetSource, assets::AllAssets};
use nsh_base::{ButtonElement, SelectElement, SelectItem, SelectValue, select};
use nsh_core::element::ImageSrc;

pub(super) fn border() -> AdaptiveColor {
    AdaptiveColor::new(rgba(0x11182722), rgba(0xffffff24))
}

pub(super) fn muted() -> AdaptiveColor {
    AdaptiveColor::new(rgb(0x505662), rgb(0xbfc2ca))
}

pub(super) fn danger() -> AdaptiveColor {
    AdaptiveColor::new(rgb(0xb42332), rgb(0xff9398))
}

pub(super) fn field_background() -> AdaptiveColor {
    AdaptiveColor::new(rgba(0xffffffdb), rgba(0xffffff0b))
}

pub(super) fn focus_border() -> AdaptiveColor {
    AdaptiveColor::new(rgb(0x9499a2), rgb(0x737780))
}

pub(super) fn row() -> View {
    view().flex_row().items_center()
}

pub(super) fn control_text(label: impl IntoReactive<SharedString>) -> Text {
    text(label).text_size(px(13.)).line_height(px(20.))
}

pub(super) fn hint(label: &'static str) -> View {
    view()
        .px(px(9.))
        .py(px(5.))
        .rounded(px(6.))
        .bg(|| theme().primary)
        .child(
            text(label)
                .text_size(px(12.))
                .text_color(|| theme().primary_foreground),
        )
}

pub(super) fn page_header(title: &'static str) -> View {
    row()
        .h(px(60.))
        .flex_shrink_0()
        .px(px(18.))
        .gap(px(8.))
        .border_b_1()
        .border_color(border)
        .child(
            text(title)
                .text_size(px(18.))
                .font_weight(FontWeight::SEMIBOLD)
                .flex_1(),
        )
}

pub(super) fn error_banner(id: &str, message: String) -> View {
    view()
        .test_id(id)
        .px(px(12.))
        .py(px(8.))
        .rounded(px(8.))
        .bg(|| danger().opacity(0.09))
        .child(
            text(message)
                .text_color(danger)
                .text_size(px(13.))
                .selectable(true),
        )
}

pub(super) fn icon(name: IconName) -> Svg {
    let bytes = AllAssets.load(&name.path()).unwrap().unwrap();
    svg(ImageSrc::svg_markup(std::str::from_utf8(&bytes).unwrap()))
        .size(px(15.))
        .flex_shrink_0()
}

pub(super) fn action(id: &str, label: &str, press: impl Fn() + 'static) -> ButtonElement {
    button()
        .test_id(id)
        .accessibility_label(label.to_owned())
        .on_press(press)
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(5.))
        .cursor_pointer()
        .h(px(28.))
        .px(px(10.))
        .rounded(px(6.))
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .hover(|s| s.bg(|| theme().foreground.opacity(0.08)))
        .focus_visible(|s| s.bg(|| theme().foreground.opacity(0.12)))
        .active(|s| s.opacity(0.7))
        .disabled_style(|s| s.opacity(0.42))
}

pub(super) fn primary(id: &str, label: &'static str, press: impl Fn() + 'static) -> ButtonElement {
    action(id, label, press)
        .bg(|| theme().primary)
        .text_color(|| theme().primary_foreground)
        .hover(|s| s.bg(|| theme().primary.opacity(0.87)))
        .focus_visible(|s| s.bg(|| theme().primary.opacity(0.8)))
}

pub(super) fn icon_button(
    id: &str,
    name: IconName,
    label: &'static str,
    press: impl Fn() + 'static,
) -> ButtonElement {
    action(id, label, press)
        .tooltip(hint(label))
        .px(px(0.))
        .size(px(26.))
        .child(icon(name))
}

pub(super) fn copy_button(id: &str, label: &'static str, value: Signal<String>) -> ButtonElement {
    let copied = signal(false);
    let timeout = stored(None::<Spawned<()>>);
    action(id, label, move || {
        drop(set_clipboard_text(value.get()));
        copied.set(true);
        if let Some(old) = timeout
            .replace(Some(set_timeout(Duration::from_millis(1200), move || {
                copied.set(false)
            })))
        {
            old.cancel();
        }
    })
    .tooltip(hint(label))
    .px(px(0.))
    .size(px(26.))
    .child(dynamic(move || {
        icon(if copied.get() {
            IconName::Check
        } else {
            IconName::Copy
        })
    }))
}

pub(super) const POPUP: &str =
    "bg-popover text-popover-foreground rounded-[11px] border border-border p-[4px] shadow-lg";
pub(super) const ITEM: &str = "h-[30px] px-[8px] items-center flex-row text-[13px] rounded-[6px] focus:bg-accent selected:font-semibold disabled:opacity-40";
pub(super) const SEARCH: &str =
    "h-[32px] px-[8px] text-[13px] text-foreground placeholder:text-muted-foreground";

pub(super) enum PickerLayout {
    Field,
    Toolbar,
}

pub(super) fn picker(
    id: &'static str,
    label: &'static str,
    items: impl Fn() -> Vec<SelectItem> + 'static,
    current: impl Fn() -> String + Copy + 'static,
    change: impl Fn(&str) + 'static,
) -> SelectElement {
    let options = computed(items);
    let title = move || {
        let key = current();
        options.with(|items| {
            items
                .iter()
                .find(|i| i.value == key.as_str())
                .map_or_else(|| "—".into(), |item| item.title.clone())
        })
    };
    select_control(id, label, current, change, title, PickerLayout::Field)
        .items(move || options.get())
        .render_item(|item| control_text(item.title.clone()).truncate())
}

pub(super) fn select_control(
    id: &'static str,
    label: &'static str,
    current: impl Fn() -> String + 'static,
    change: impl Fn(&str) + 'static,
    title: impl Fn() -> SharedString + 'static,
    layout: PickerLayout,
) -> SelectElement {
    let title = control_text(title).flex_1().truncate();
    let padding = px(9.);
    let arrow = px(14.);
    let gap = px(5.);
    let (inset, title) = match layout {
        PickerLayout::Field => (padding, title),
        PickerLayout::Toolbar => (padding + arrow + gap, title.text_center()),
    };
    select()
        .test_id(id)
        .accessibility_label(label)
        .value(move || {
            let key = current();
            SelectValue::Controlled((!key.is_empty()).then(|| key.into()))
        })
        .on_change(move |next: &Option<SharedString>| {
            if let Some(next) = next {
                change(next);
            }
        })
        .offset(px(4.))
        .margin(px(8.))
        .popup_class(POPUP)
        .popup_style(|s| s.min_w(px(158.)).max_h(px(275.)))
        .list_style(|s| s.max_h(px(210.)))
        .item_class(ITEM)
        .search_class(SEARCH)
        .search_test_id(format!("{id}-search"))
        .empty(
            text("没有匹配项")
                .p(px(8.))
                .text_size(px(13.))
                .text_color(muted),
        )
        .trigger(
            row()
                .size_full()
                .pl(inset)
                .pr(padding)
                .gap(gap)
                .cursor_pointer()
                .border_1()
                .border_color(border)
                .rounded(px(6.))
                .bg(field_background)
                .hover(|s| s.border_color(focus_border))
                .focus_visible(|s| s.border_color(focus_border))
                .disabled_style(|s| s.opacity(0.5))
                .child(title)
                .child(icon(IconName::ChevronDown).size(arrow).text_color(muted)),
        )
}

pub(super) fn language_picker(
    id: &'static str,
    label: &'static str,
    layout: PickerLayout,
    prefs: Signal<Preferences>,
    auto: Option<impl Fn() -> String + Copy + 'static>,
    current: impl Fn() -> String + Copy + 'static,
    change: impl Fn(&'static str) + 'static,
) -> SelectElement {
    let name = move |value: &str| match (value, auto) {
        (value, Some(title)) if value == AUTO.0 => SharedString::from(title()),
        _ => language(value).map_or("—", |l| l.1).into(),
    };
    let aliases = signal(false);
    select_control(
        id,
        label,
        current,
        move |value| change(language(value).map_or(AUTO.0, |l| l.0)),
        move || name(&current()),
        layout,
    )
    .items(move || {
        prefs.with(|prefs| {
            auto.map(|_| AUTO)
                .into_iter()
                .chain(enabled_languages(&prefs.enabled_sources))
                .map(|lang| {
                    let label = name(lang.0);
                    let title = if aliases.get() {
                        format!("{label} {} {}", lang.0, lang.2).into()
                    } else {
                        label
                    };
                    SelectItem::new(lang.0, title)
                })
                .collect::<Vec<_>>()
        })
    })
    .on_query_change(move |query: &SharedString| {
        aliases.set(query.chars().any(|c| c.is_ascii_alphabetic()))
    })
    .on_close(move || aliases.set(false))
    .render_item(move |item| control_text(name(&item.value)).truncate())
    .searchable(true)
    .search_placeholder("搜索语言")
}

pub(super) fn field(name: &'static str, control: impl IntoElement) -> View {
    view()
        .flex_1()
        .min_w(px(0.))
        .gap(px(6.))
        .child(
            text(name)
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(view().w_full().h(px(32.)).child(control))
}
