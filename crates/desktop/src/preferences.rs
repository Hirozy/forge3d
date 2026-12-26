//! User preferences stay outside model metadata and the MCP process.
use super::*;
use crate::ui::{Palette, primary, stack};
use forge3d_core::config::desktop;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path, sync::mpsc};

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    zh: Option<bool>,
    dark: Option<bool>,
    pub layout: library::Layout,
    pub sort: library::Sort,
    pub after: model_ops::After,
    bounds: Option<[f32; 4]>,
    recent: BTreeMap<PathBuf, Vec<String>>,
    #[serde(skip)]
    writer: Option<mpsc::Sender<Write>>,
}

enum Write {
    Save(Vec<u8>),
    Flush(tokio::sync::oneshot::Sender<()>),
}

fn writer(save: impl Fn(&[u8]) + Send + 'static) -> mpsc::Sender<Write> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        while let Ok(message) = rx.recv() {
            let mut data = None;
            let mut flush = None;
            // Coalesce a burst of resize events, but flush immediately on quit.
            let end = std::time::Instant::now() + Duration::from_millis(80);
            let mut next = Some(message);
            while let Some(message) = next {
                match message {
                    Write::Save(bytes) => data = Some(bytes),
                    Write::Flush(signal) => {
                        flush = Some(signal);
                        break;
                    }
                }
                next = rx
                    .recv_timeout(end.saturating_duration_since(std::time::Instant::now()))
                    .ok();
            }
            if let Some(data) = data {
                save(&data);
            }
            if let Some(signal) = flush {
                let _ = signal.send(());
            }
        }
    });
    tx
}

impl Preferences {
    fn parse(data: &[u8]) -> Option<Self> {
        let mut prefs: Self = serde_json::from_slice(data).ok()?;
        for history in prefs.recent.values_mut() {
            history.retain(|id| forge3d_core::model_uuid(id).is_some());
        }
        Some(prefs)
    }

    pub fn load() -> Self {
        if cfg!(feature = "smoke") {
            return Self {
                zh: Some(true),
                ..Default::default()
            };
        }
        let mut prefs = desktop::load_preferences()
            .ok()
            .flatten()
            .and_then(|data| Self::parse(&data))
            .unwrap_or_default();
        prefs.writer = Some(writer(|data| {
            if let Err(error) = desktop::save_preferences(data) {
                eprintln!("Could not save desktop preferences: {error}");
            }
        }));
        prefs
    }

    pub fn flush_on_quit(&self, cx: &App) {
        let Some(tx) = self.writer.clone() else {
            return;
        };
        cx.on_app_quit(move |_| {
            let (signal, done) = tokio::sync::oneshot::channel();
            let _ = tx.send(Write::Flush(signal));
            async move {
                let _ = done.await;
            }
        })
        .detach();
    }

    pub fn chinese(&self) -> bool {
        self.zh.unwrap_or_else(|| {
            sys_locale::get_locale().is_some_and(|l| l.to_ascii_lowercase().starts_with("zh"))
        })
    }

    pub fn theme(&self) -> Option<ThemeMode> {
        self.dark.map(|dark| {
            if dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            }
        })
    }

    pub fn recent(&self, root: &Path) -> Vec<String> {
        self.recent.get(root).cloned().unwrap_or_default()
    }

    pub fn bounds(&self, cx: &App) -> Bounds<Pixels> {
        if let Some([x, y, w, h]) = self.bounds
            && (940.0..=32768.0).contains(&w)
            && (640.0..=32768.0).contains(&h)
        {
            for display in cx.displays() {
                let b = display.bounds();
                let (left, top) = (f32::from(b.origin.x), f32::from(b.origin.y));
                let (width, height) = (f32::from(b.size.width), f32::from(b.size.height));
                if x + w >= left + 100.
                    && x <= left + width - 100.
                    && y >= top
                    && y < top + height - 50.
                {
                    let (w, h) = (w.min(width).max(940.), h.min(height).max(640.));
                    return Bounds::new(
                        point(
                            px(x.min(left + width - w).max(left)),
                            px(y.min(top + height - h).max(top)),
                        ),
                        size(px(w), px(h)),
                    );
                }
            }
        }
        Bounds::centered(None, size(px(1260.), px(824.)), cx)
    }
}

pub struct Startup {
    pub explicit: Option<PathBuf>,
    pub error: forge3d_core::AppError,
}

impl Gallery {
    pub fn save_preferences(&mut self, _: &mut Context<Self>) {
        let prefs = &mut self.preferences;
        prefs.zh = Some(self.zh);
        prefs.dark = self.theme.map(|mode| mode.is_dark());
        prefs.layout = self.layout;
        prefs.sort = self.sort;
        if !self.recent.is_empty() && self.root.to_str().is_some() {
            prefs.recent.insert(self.root.clone(), self.recent.clone());
        }
        if let Some(tx) = &prefs.writer
            && let Ok(data) = serde_json::to_vec(prefs)
        {
            let _ = tx.send(Write::Save(data));
        }
    }

    pub fn record_open(&mut self, id: &str, cx: &mut Context<Self>) {
        if forge3d_core::model_uuid(id).is_none() {
            return;
        }
        self.recent.retain(|n| n != id);
        self.recent.insert(0, id.to_owned());
        self.recent.truncate(100);
        self.visible = self.matching_models(cx);
        self.save_preferences(cx);
    }

    pub fn observe_desktop(
        &self,
        session: Option<desktop::Session>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.observe_window_bounds(window, |v, w, cx| {
            if let WindowBounds::Windowed(b) = w.window_bounds() {
                let bounds = [
                    b.origin.x.into(),
                    b.origin.y.into(),
                    b.size.width.into(),
                    b.size.height.into(),
                ];
                if v.preferences.bounds != Some(bounds) {
                    v.preferences.bounds = Some(bounds);
                    v.save_preferences(cx);
                }
            }
        })
        .detach();
        let Some(mut session) = session else { return };
        cx.spawn_in(window, async move |_, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                let (next, wake) = cx
                    .background_executor()
                    .spawn(async move {
                        let wake = session.take_wake().unwrap_or(false);
                        (session, wake)
                    })
                    .await;
                session = next;
                if cx
                    .update(|w, cx| {
                        if wake {
                            cx.activate(true);
                            w.activate_window();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    pub fn startup_page(&self, cx: &mut Context<Self>) -> Div {
        let p = Palette::new(cx);
        let message = self
            .startup_error
            .as_ref()
            .unwrap()
            .error
            .clone()
            .localized(self.zh)
            .message;
        stack()
            .size_full()
            .items_center()
            .justify_center()
            .bg(p.canvas)
            .text_color(p.ink)
            .track_focus(&self.focus)
            .on_action(cx.listener(|_, _: &Quit, _, cx| cx.quit()))
            .child(
                stack()
                    .w(px(550.))
                    .rounded_xl()
                    .p_6()
                    .gap_4()
                    .bg(p.surface)
                    .child(
                        div()
                            .text_size(px(21.))
                            .font_weight(FontWeight::BOLD)
                            .child(self.t(
                                "无法加载模型库配置",
                                "Could not load the library configuration",
                            )),
                    )
                    .child(div().child(message))
                    .child(p.muted().child(self.t(
                        "请修正以上配置，然后重试。",
                        "Correct the configuration and try again.",
                    )))
                    .child(
                        primary("retry-config")
                            .child(self.t("重试", "Retry"))
                            .on_click(cx.listener(|v, _, w, cx| v.retry_startup(w, cx))),
                    ),
            )
    }

    pub(crate) fn retry_startup(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(state) = &self.startup_error else {
            return;
        };
        if self.busy {
            return;
        }
        self.busy = true;
        let explicit = state.explicit.clone();
        let job = cx.background_spawn(async move { config::resolve_root(explicit) });
        cx.spawn_in(w, async move |this, cx| {
            let result = job.await;
            let _ = this.update_in(cx, |v, w, cx| {
                v.busy = false;
                match result {
                    Ok(root) => {
                        v.startup_error = None;
                        v.root = root;
                        v.recent = v.preferences.recent(&v.root);
                        v.refresh(false, w, cx);
                    }
                    Err(error) => v.startup_error.as_mut().unwrap().error = error,
                }
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{Path, Preferences, library, model_ops};
    #[test]
    fn immediate_quit_waits_for_the_latest_preference_change() {
        let (saved, received) = std::sync::mpsc::channel();
        let tx = super::writer(move |data| saved.send(data.to_owned()).unwrap());
        tx.send(super::Write::Save(vec![1])).unwrap();
        tx.send(super::Write::Save(vec![2])).unwrap();
        let (signal, done) = tokio::sync::oneshot::channel();
        tx.send(super::Write::Flush(signal)).unwrap();
        done.blocking_recv().unwrap();
        assert_eq!(received.try_iter().last().unwrap(), [2]);
    }

    #[test]
    fn old_sort_preferences_preserve_layout_and_only_keep_uuid_history() {
        let data = br#"{
            "layout":"list", "sort":"number_desc",
            "recent":{"one":["013","ad402631-f064-45b1-9059-46dfac900101",""]}
        }"#;
        let p = Preferences::parse(data).unwrap();
        assert_eq!(p.layout, library::Layout::List);
        assert_eq!(p.sort, library::Sort::NameDesc);
        assert_eq!(
            p.recent(Path::new("one")),
            ["ad402631-f064-45b1-9059-46dfac900101"]
        );
        assert_eq!(serde_json::to_value(&p).unwrap()["sort"], "name_desc");
        assert_eq!(
            Preferences::parse(br#"{"sort":"number_asc"}"#)
                .unwrap()
                .sort,
            library::Sort::Name
        );
    }

    #[test]
    fn preferences_round_trip_and_recent_models_are_per_library() {
        let mut prefs = Preferences {
            zh: Some(false),
            dark: Some(true),
            after: model_ops::After::Open(forge3d_core::Slicer::Orca),
            sort: library::Sort::Modified,
            layout: library::Layout::List,
            bounds: Some([10., 20., 1024., 768.]),
            ..Default::default()
        };
        let id = "ad402631-f064-45b1-9059-46dfac900101";
        prefs.recent.insert("one".into(), vec![id.into()]);
        let p = Preferences::parse(&serde_json::to_vec(&prefs).unwrap()).unwrap();
        assert!(!p.chinese());
        assert!(p.theme().unwrap().is_dark());
        assert_eq!(p.layout, prefs.layout);
        assert_eq!(p.sort, prefs.sort);
        assert_eq!(p.bounds, prefs.bounds);
        assert_eq!(p.after, prefs.after);
        assert_eq!(p.recent(Path::new("one")), [id]);
        assert!(p.recent(Path::new("two")).is_empty());
    }
}
