use super::*;
use crate::updater::{self, Kind, Update};
use tempfile::TempDir;

#[derive(Clone)]
pub(super) enum State {
    Idle,
    Checking,
    Current,
    Available(Update),
    Downloading,
    Ready(Update),
    Failed(String),
}

#[derive(Clone, Copy)]
pub(super) struct Updater {
    pub(super) state: Signal<State>,
    package: Kind,
    download: Stored<Option<TempDir>>,
}

impl Updater {
    pub(super) fn new() -> Self {
        Self {
            state: signal_with(State::Idle, SignalEquals::Never),
            package: Kind::current(),
            download: stored(None),
        }
    }

    pub(super) fn actionable(self) -> bool {
        self.state
            .with(|s| matches!(s, State::Available(_) | State::Ready(_)))
    }
}

impl Translator {
    pub(super) fn check_update(self) {
        let update = self.update;
        if update
            .state
            .with(|s| matches!(s, State::Checking | State::Downloading))
        {
            return;
        }
        update.state.set(State::Checking);
        self.owner.run(|| {
            spawn(async move {
                let result = background(updater::check(update.package)).await;
                update.state.set(match result {
                    Ok(Ok(Some(u))) => State::Available(u),
                    Ok(Ok(None)) => State::Current,
                    Ok(Err(e)) => State::Failed(e),
                    Err(e) => State::Failed(e.to_string()),
                });
            })
        });
    }

    fn update_action(self) {
        let update = self.update;
        match update.state.get() {
            State::Available(u) => {
                update.state.set(State::Downloading);
                self.owner.run(|| {
                    spawn(async move {
                        let result =
                            background(
                                async move { updater::download(&u).await.map(|dir| (u, dir)) },
                            )
                            .await;
                        update.state.set(match result {
                            Ok(Ok((u, dir))) => {
                                update.download.replace(Some(dir));
                                State::Ready(u)
                            }
                            Ok(Err(e)) => State::Failed(e),
                            Err(e) => State::Failed(e.to_string()),
                        });
                    })
                });
            }
            State::Ready(u) => {
                if self.status.with(Status::is_running) {
                    return;
                }
                if let Some(dir) = update.download.replace(None) {
                    match updater::restart(dir, update.package, &u) {
                        Ok(()) => {
                            let _ = launch().commands.try_send(host::Command::Quit);
                        }
                        Err(e) => update.state.set(State::Failed(e)),
                    }
                }
            }
            State::Checking | State::Downloading => {}
            _ => self.check_update(),
        }
    }

    pub(super) fn update_panel(self) -> impl IntoElement {
        view()
            .p(px(14.))
            .gap(px(10.))
            .rounded(px(20.))
            .bg(field_background)
            .child(
                row()
                    .justify_between()
                    .child(text("软件更新").text_size(px(13.)))
                    .child(
                        text(format!(
                            "{}  ·  v{}",
                            self.update.package.label(),
                            updater::CURRENT
                        ))
                        .text_size(px(12.))
                        .text_color(muted),
                    ),
            )
            .child(dynamic(move || {
                let state = self.update.state.get();
                let (title, detail, action) = match &state {
                    State::Idle => (
                        "检查新版本".into(),
                        "启动时自动检查稳定版".into(),
                        "检查更新",
                    ),
                    State::Checking => (
                        "正在检查更新".into(),
                        "正在连接 GitHub Releases…".into(),
                        "检查中",
                    ),
                    State::Current => (
                        "已是最新版本".into(),
                        "启动时自动检查稳定版".into(),
                        "再次检查",
                    ),
                    State::Available(u) => (
                        format!("新版本 {}", u.version),
                        format!("更新包 {:.1} MB · 下载后可稍后重启", u.size as f64 / 1e6),
                        "下载更新",
                    ),
                    State::Downloading => (
                        "正在下载更新".into(),
                        "下载后将校验文件，可继续翻译".into(),
                        "下载中",
                    ),
                    State::Ready(u) => (
                        format!("{} 已准备就绪", u.version),
                        if self.status.with(Status::is_running) {
                            "请等待当前翻译结束"
                        } else {
                            "重启前请保存设置，并复制需要保留的草稿"
                        }
                        .into(),
                        "重启并更新",
                    ),
                    State::Failed(e) => ("更新未完成".into(), e.clone(), "重新检查"),
                };

                let busy = matches!(state, State::Checking | State::Downloading);
                let disabled = busy
                    || (matches!(state, State::Ready(_)) && self.status.with(Status::is_running));
                let press = move || self.update_action();
                let button = if self.update.actionable() {
                    primary("software-update", action, press)
                } else {
                    controls::action("software-update", action, press)
                        .border_1()
                        .border_color(border)
                };
                row()
                    .gap(px(12.))
                    .child(
                        view()
                            .flex_1()
                            .min_w(px(0.))
                            .gap(px(3.))
                            .child(text(title).font_weight(FontWeight::SEMIBOLD))
                            .child(text(detail).text_size(px(12.)).text_color(muted)),
                    )
                    .child(button.disabled(disabled).child(control_text(action)))
            }))
    }
}
