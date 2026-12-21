use super::*;

#[cfg(test)]
#[path = "model_tests.rs"]
mod tests;

pub(super) fn validate_draft_origin(saved: &Settings, draft: &Settings) -> Result<(), String> {
    let key = draft.api_key.trim();
    if key.is_empty() || key != saved.api_key.trim() {
        return Ok(());
    }
    let origin = |s: &str| reqwest::Url::parse(s.trim()).ok().map(|u| u.origin());
    if origin(&saved.endpoint).is_some_and(|original| Some(original) == origin(&draft.endpoint)) {
        Ok(())
    } else {
        Err("更换服务地址后，请清除原服务的密钥或使用新服务的密钥。".into())
    }
}

#[derive(Clone, Copy)]
pub(super) struct Models {
    owner: Owner,
    ids: Signal<Vec<String>>,
    query: Signal<SharedString>,
    navigation: Signal<Option<Vec<String>>>,
    highlighted: Stored<SharedString>,
    loading: Signal<bool>,
    error: Signal<Option<String>>,
    lookup: Stored<Option<Spawned<()>>>,
}

impl Models {
    pub(super) fn new() -> Self {
        Self {
            owner: Owner::current(),
            ids: signal(Vec::new()),
            query: signal(SharedString::default()),
            navigation: signal(None),
            highlighted: stored(SharedString::default()),
            loading: signal(false),
            error: signal(None),
            lookup: stored(None),
        }
    }

    pub(super) fn reset(self) {
        if let Some(task) = self.lookup.replace(None) {
            task.cancel();
        }
        self.loading.set(false);
        self.ids.set(Vec::new());
        self.error.set(None);
        self.end_search();
    }

    fn end_search(self) {
        self.highlighted.replace(SharedString::default());
        self.navigation.set(None);
        self.query.set(SharedString::default());
    }

    fn search(self, input: &str) {
        let query = input.trim();
        if self.query.with(|previous| previous.as_ref() == query) {
            return;
        }
        self.navigation
            .set(query.is_empty().then(|| self.ids.get()));
        self.query.set(query.to_owned().into());
    }

    fn begin_navigation(self) {
        self.navigation.set(Some(self.ids.get()));
    }

    fn pending_search(self) -> bool {
        self.loading.get()
            && self.navigation.with(Option::is_none)
            && self.query.with(|q| !q.is_empty())
    }

    fn refreshing_cache(self) -> bool {
        self.loading.get()
            && self
                .navigation
                .with(|ids| ids.as_ref().is_some_and(|ids| !ids.is_empty()))
    }

    fn choices(self, selected: &str) -> Vec<SelectItem> {
        let query = self.query.get();
        if self.pending_search() {
            return vec![SelectItem::new(query.clone(), format!("使用「{query}」"))];
        }
        self.ids.with(|ids| {
            self.navigation.with(|navigation| {
                let model = |id: &str| SelectItem::new(id.to_owned(), id.to_owned());
                let mut rows = Vec::new();
                if let Some(previous) = navigation {
                    let mut remaining: std::collections::HashSet<_> =
                        ids.iter().map(String::as_str).collect();
                    if !selected.is_empty() {
                        rows.push(model(selected));
                        remaining.remove(selected);
                    }
                    if !query.is_empty() && query.as_ref() != selected {
                        rows.push(SelectItem::new(query.clone(), format!("使用「{query}」")));
                        remaining.remove(query.as_ref());
                    }
                    let highlighted = self.highlighted.get();
                    for id in previous {
                        if remaining.remove(id.as_str()) {
                            rows.push(model(id));
                        } else if id == highlighted.as_ref()
                            && id != selected
                            && id != query.as_ref()
                        {
                            rows.push(SelectItem::new(
                                id.clone(),
                                format!("已移除，取消选择 · {id}"),
                            ));
                        }
                    }
                    for id in ids {
                        if remaining.remove(id.as_str()) {
                            rows.push(model(id));
                        }
                    }
                    if self.refreshing_cache() {
                        let status = if query.is_empty() {
                            "正在刷新模型列表…".to_owned()
                        } else {
                            format!("正在查找「{query}」…")
                        };
                        rows.push(SelectItem::new("", status).disabled(true));
                    }
                    return rows;
                }
                if !selected.is_empty()
                    && (query.is_empty() || !ids.iter().any(|id| id == selected))
                {
                    rows.push(model(selected));
                }
                rows.extend(
                    ids.iter()
                        .filter(|id| !query.is_empty() || *id != selected)
                        .map(|id| model(id)),
                );
                if !query.is_empty() {
                    if let Some(index) = rows.iter().position(|row| row.value == query) {
                        rows[..=index].rotate_right(1);
                    } else {
                        rows.push(SelectItem::new("", format!("使用「{query}」")));
                    }
                }
                rows
            })
        })
    }
}

impl OptionsForm {
    fn refresh_models(self) {
        let models = self.models;
        if models.loading.get() {
            return;
        }
        let settings = self.draft();
        if let Err(error) = self.app.check_origin(&settings) {
            models.error.set(Some(error));
            return;
        }
        models.loading.set(true);
        models.error.set(None);
        let lookup = models.owner.run(|| {
            spawn(async move {
                let result = engine::fetch_models(&settings).await;
                batch(|| {
                    models.loading.set(false);
                    match result {
                        Ok(ids) if !ids.is_empty() => models.ids.set(ids),
                        Ok(_) => {
                            models.ids.set(Vec::new());
                            models
                                .error
                                .set(Some("未找到适合翻译的模型，可输入自定义名称。".into()));
                        }
                        Err(error) => models.error.set(Some(error)),
                    }
                });
            })
        });
        models.lookup.replace(Some(lookup));
    }

    pub(super) fn model_field(self) -> View {
        let models = self.models;
        effect(move || {
            if models.pending_search() {
                for key in ["up", "down", "pageup", "pagedown"] {
                    on_key_with(
                        key,
                        KeyOptions {
                            when: nsh_core::keymap::When::Always,
                            over_focused: nsh_core::keymap::OverFocused::Always,
                            ..Default::default()
                        },
                        move |_| models.begin_navigation(),
                    );
                }
            }
        });
        let current = move || self.connection.with(|s| s.model.clone());
        let menu = select_control(
            "model-picker",
            "模型",
            current,
            move |key| {
                let query = models.query.get();
                let next = if key.is_empty() { query.as_ref() } else { key };
                if next != query.as_ref() && !models.ids.with(|ids| ids.iter().any(|id| id == next))
                {
                    return;
                }
                self.connection.update(|s| {
                    if s.model != next {
                        s.effort = None;
                        s.model = next.to_owned();
                    }
                });
                self.sync_effort();
            },
            move || current().into(),
            PickerLayout::Field,
        )
        .items(move || self.connection.with(|s| models.choices(&s.model)))
        .item_class(format!("group {ITEM}"))
        .render_item(move |item| {
            let id = item.value.clone();
            row()
                .w_full()
                .gap(px(6.))
                .child(control_text(item.title.clone()).flex_1().truncate())
                .child(
                    view()
                        .app_class(Some("hidden group-focus:flex".into()))
                        .on_layout(move |bounds: &Bounds<Points>| {
                            if bounds.size.width > px(0.) {
                                models.highlighted.replace(id.clone());
                            }
                        })
                        .child(text("Enter").text_size(px(11.)).text_color(muted)),
                )
        })
        .flex_1()
        .min_w(px(0.))
        .h_full()
        .placement(Placement::Top)
        .searchable(true)
        .search_placeholder("搜索或输入模型名")
        .search_accessibility_label("搜索或输入模型名")
        .query(move || Some(models.query.get()))
        .on_open(move || {
            models.begin_navigation();
            self.refresh_models();
        })
        .on_close(move || models.end_search())
        .on_query_change(move |query: &SharedString| models.search(query));
        let selector = field(
            "模型",
            row().size_full().gap(px(6.)).child(menu).child(
                icon_button(
                    "refresh-models",
                    IconName::RotateCw,
                    "刷新模型列表",
                    move || self.refresh_models(),
                )
                .disabled(models.loading),
            ),
        );
        view().gap(px(6.)).child(selector).child(dynamic(move || {
            if models.loading.get() && !models.refreshing_cache() {
                Some(text("正在获取模型…").text_color(muted).text_size(px(12.)))
            } else {
                models
                    .error
                    .get()
                    .map(|error| text(error).text_color(danger).text_size(px(12.)))
            }
        }))
    }
}
