#![cfg_attr(
    all(windows, not(debug_assertions), not(feature = "smoke")),
    windows_subsystem = "windows"
)]

mod album;
mod indexing;
mod ingest;
mod inventory;
mod library;
mod mcp;
mod media_gallery;
mod model_ops;
mod model_page;
mod player;
mod preferences;
mod preview;
mod setup;
#[cfg(feature = "smoke")]
mod smoke;
mod ui;
mod video;

use album::Lightbox;
use forge3d_core::{Library, config, scan};
use gpui_kit::{
    component::{
        Theme, ThemeMode,
        input::{InputEvent, InputState, TextareaState},
    },
    prelude::*,
    *,
};
use library::{Draft, Filter};
use media_gallery::VideoPopup;
use std::{env, ffi::OsString, io, path::PathBuf, time::Duration};

enum Scan {
    Poll,
    Refresh,
    Index,
}

struct Destination {
    id: String,
    path: Option<String>,
    notice: Option<String>,
}

struct Gallery {
    inventory: Option<Entity<inventory::InventoryView>>,
    model_dialog: Option<model_ops::ModelDialog>,
    import_dialog: Option<ingest::ImportDialog>,
    setup: Option<setup::Setup>,
    lightbox: Option<Lightbox>,
    slide: usize,
    dialog_visible: bool,
    root: PathBuf,
    library: Library,
    visible: Vec<usize>,
    filter: Filter,
    search: Entity<InputState>,
    focus: FocusHandle,
    scroll: UniformListScrollHandle,
    overview_scroll: ScrollHandle,
    columns: usize,
    show_sidebar: bool,
    show_preview: bool,
    in_detail: bool,
    sort: library::Sort,
    layout: library::Layout,
    recent: Vec<String>,
    preferences: preferences::Preferences,
    startup_error: Option<preferences::Startup>,
    pending_index: Option<indexing::PendingIndex>,
    polling: bool,
    switching: bool,
    generation: u64,
    theme: Option<ThemeMode>,
    selected: Option<usize>,
    file: Option<usize>,
    notes: Entity<TextareaState>,
    draft: Option<Draft>,
    video_popup: Option<VideoPopup>,
    video_offset: usize,
    image_offset: usize,
    cache: preview::Cache,
    busy: bool,
    saving: bool,
    notice: Option<String>,
    zh: bool,
}

impl Gallery {
    fn new(
        root: PathBuf,
        startup_error: Option<preferences::Startup>,
        preferences: preferences::Preferences,
        session: Option<config::desktop::Session>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let weak = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| {
            weak.update(cx, |view, cx| view.can_leave(cx))
                .unwrap_or(true)
        });
        let zh = preferences.chinese();
        let theme = preferences.theme();
        if let Some(mode) = theme {
            Theme::change(mode, Some(window), cx);
        } else {
            Theme::sync_system_appearance(Some(window), cx);
        }
        cx.observe_window_appearance(window, |view, window, cx| {
            if view.theme.is_none() {
                Theme::sync_system_appearance(Some(window), cx);
            }
        })
        .detach();
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(if zh { "搜索模型" } else { "Search" })
        });
        let notes = cx.new(|cx| TextareaState::new(window, cx).rows(3));
        cx.subscribe_in(&search, window, |this, _, event, window, cx| {
            if matches!(event, InputEvent::Change) {
                this.refilter(window, cx);
            }
        })
        .detach();
        cx.subscribe(&notes, |_, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        let mut view = Self {
            inventory: None,
            model_dialog: None,
            import_dialog: None,
            setup: None,
            lightbox: None,
            slide: 0,
            dialog_visible: false,
            recent: preferences.recent(&root),
            root,
            library: Library::default(),
            visible: Vec::new(),
            filter: Filter::default(),
            search,
            focus,
            scroll: UniformListScrollHandle::new(),
            overview_scroll: ScrollHandle::new(),
            columns: 0,
            show_sidebar: true,
            show_preview: true,
            in_detail: false,
            layout: preferences.layout,
            sort: preferences.sort,
            theme,
            preferences,
            pending_index: None,
            startup_error,
            polling: false,
            switching: false,
            generation: 0,
            selected: None,
            file: None,
            notes,
            draft: None,
            video_popup: None,
            video_offset: 0,
            image_offset: 0,
            cache: preview::Cache::default(),
            busy: false,
            saving: false,
            notice: None,
            zh,
        };
        view.observe_desktop(session, window, cx);
        if view.startup_error.is_none() {
            view.refresh(false, window, cx);
        }
        #[cfg(not(feature = "smoke"))]
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                if this
                    .update_in(cx, |view, window, cx| {
                        if window.is_window_active() {
                            view.poll(window, cx);
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        #[cfg(feature = "smoke")]
        smoke::start(window, cx);
        view
    }

    fn t(&self, zh: &'static str, en: &'static str) -> &'static str {
        if self.zh { zh } else { en }
    }

    fn cycle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.theme = match self.theme {
            None if Theme::global(cx).is_dark() => Some(ThemeMode::Light),
            None => Some(ThemeMode::Dark),
            Some(mode) if mode.is_dark() == ThemeMode::from(window.appearance()).is_dark() => None,
            Some(ThemeMode::Dark) => Some(ThemeMode::Light),
            Some(ThemeMode::Light) => Some(ThemeMode::Dark),
        };
        Theme::change(
            self.theme.unwrap_or_else(|| window.appearance().into()),
            Some(window),
            cx,
        );
    }

    fn toggle_preview(&mut self, cx: &mut Context<Self>) {
        self.show_preview = !self.show_preview;
        cx.notify();
    }

    fn navigate(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.in_detail
            || self.inventory.is_some()
            || self.modal_open()
            || !self.focus.is_focused(window)
            || event.keystroke.modifiers != Modifiers::default()
        {
            return;
        }
        let Some(current) = self.visible.iter().position(|&i| self.selected == Some(i)) else {
            return;
        };
        let next = match event.keystroke.key.as_str() {
            "enter" => {
                self.open_detail(window, cx);
                cx.stop_propagation();
                return;
            }
            "left" => current.saturating_sub(1),
            "right" => current + 1,
            "up" => current.saturating_sub(self.columns),
            "down" => current + self.columns,
            _ => return,
        }
        .min(self.visible.len() - 1);
        if current != next && self.can_leave(cx) {
            self.select(Some(self.visible[next]), None, window, cx);
            self.scroll
                .scroll_to_item(next / self.columns, ScrollStrategy::Nearest);
            cx.stop_propagation();
        }
    }

    fn dirty(&self, cx: &App) -> bool {
        self.draft
            .as_ref()
            .is_some_and(|d| self.notes.read(cx).value().as_ref() != d.original)
    }

    fn can_leave(&mut self, cx: &mut Context<Self>) -> bool {
        if self.saving || self.modal_open() {
            return false;
        }
        if let Some(view) = &self.inventory {
            return view.update(cx, |v, cx| v.can_leave(cx));
        }
        if self.dirty(cx) {
            self.notice = Some(
                self.t(
                    "请先保存或放弃当前备注。",
                    "Save or discard your notes first.",
                )
                .into(),
            );
            cx.notify();
            return false;
        }
        true
    }

    fn choose_root(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || !self.can_leave(cx) {
            return;
        }
        let dialog = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(self.t("选择模型库", "Choose library").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = dialog.await
                && let Some(path) = paths.into_iter().next()
            {
                let ready = this.update(cx, |view, cx| {
                    if view.busy || !view.can_leave(cx) {
                        return false;
                    }
                    view.switching = true;
                    view.generation += 1;
                    cx.notify();
                    true
                });
                if !matches!(ready, Ok(true)) {
                    return;
                }
                let result = cx
                    .background_executor()
                    .spawn(async move {
                        let library = scan::scan(&path, false)?;
                        config::save_root(&path)?;
                        Ok::<_, forge3d_core::AppError>((path, library))
                    })
                    .await;
                let _ = this.update_in(cx, |view, window, cx| {
                    view.switching = false;
                    let (path, library) = match result {
                        Ok(selection) => selection,
                        Err(error) => {
                            view.notice = Some(error.localized(view.zh).message);
                            cx.notify();
                            return;
                        }
                    };
                    view.inventory = None;
                    view.recent = view.preferences.recent(&path);
                    view.root = path;
                    view.notice = if view.zh {
                        library.zh_warnings.first().or(library.warnings.first())
                    } else {
                        library.warnings.first()
                    }
                    .cloned();
                    view.library = library;
                    view.cache.clear(cx);
                    view.scroll = UniformListScrollHandle::new();
                    view.select(None, None, window, cx);
                    view.reset_filters(window, cx);
                });
            }
        })
        .detach();
    }

    fn refresh(&mut self, index: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.scan_library(
            if index { Scan::Index } else { Scan::Refresh },
            None,
            window,
            cx,
        );
    }

    fn poll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.polling
            && self.startup_error.is_none()
            && self.inventory.is_none()
            && !self.dirty(cx)
            && !self.modal_open()
        {
            self.scan_library(Scan::Poll, None, window, cx);
        }
    }

    fn reset_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.filter = Filter::default();
        self.search.update(cx, |s, cx| s.set_value("", window, cx));
        self.refilter(window, cx);
    }

    fn rescan_after(
        &mut self,
        id: String,
        path: Option<String>,
        notice: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_preview = true;
        self.focus.focus(window, cx);
        self.scan_library(
            Scan::Refresh,
            Some(Destination { id, path, notice }),
            window,
            cx,
        );
    }

    fn scan_library(
        &mut self,
        mode: Scan,
        target: Option<Destination>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || !self.can_leave(cx) {
            return;
        }
        let automatic = matches!(mode, Scan::Poll);
        let index = matches!(mode, Scan::Index);
        if automatic {
            self.polling = true;
        } else {
            self.generation += 1;
            self.busy = true;
            self.notice = None;
        }
        let generation = self.generation;
        let root = self.root.clone();
        // An ordinary refresh is read-only, even if the library already has an index.
        let rebuild = index && self.library.indexed;
        let job = cx.background_spawn(async move {
            if rebuild {
                scan::rebuild(&root)
            } else {
                scan::scan(&root, index)
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = job.await;
            let _ = this.update_in(cx, |view, window, cx| {
                if automatic {
                    view.polling = false;
                    if generation != view.generation || view.inventory.is_some() {
                        return;
                    }
                } else {
                    view.busy = false;
                }
                // A user may have started typing while the scan was in flight.
                if view.dirty(cx) || view.saving || view.modal_open() {
                    cx.notify();
                    return;
                }
                match result {
                    Err(e) => {
                        let message = e.localized(view.zh).message;
                        view.notice = Some(match target {
                            None => message,
                            Some(t) => format!(
                                "{}{} · {}",
                                t.notice.unwrap_or_else(|| view
                                    .t("已写入，刷新失败", "Saved, refresh failed")
                                    .to_owned()),
                                t.path.map(|path| format!(" {path}")).unwrap_or_default(),
                                message
                            ),
                        });
                    }
                    Ok(library) => {
                        let prior = view.selected.map(|i| &view.library.models[i]);
                        let selection = if let Some(t) = &target {
                            library::selection(&library, &t.id)
                        } else {
                            prior.and_then(|m| library::restore_selection(&library, m))
                        };
                        let file = selection.and_then(|i| {
                            let path = if let Some(t) = &target {
                                t.path.as_deref()?
                            } else {
                                prior?.files.get(view.file?)?.path.as_str()
                            };
                            library.models[i].files.iter().position(|f| f.path == path)
                        });
                        if !selection
                            .is_some_and(|i| prior.is_some_and(|m| m.id == library.models[i].id))
                        {
                            view.in_detail = false;
                        }
                        view.library = library;
                        view.visible = view.matching_models(cx);
                        if target.is_some() && selection.is_some_and(|i| !view.visible.contains(&i))
                        {
                            view.filter = Filter::default();
                            view.search
                                .update(cx, |state, cx| state.set_value("", window, cx));
                            view.visible = view.matching_models(cx);
                        }
                        let selected = selection
                            .filter(|i| view.visible.contains(i))
                            .or_else(|| view.visible.first().copied());
                        if selection != selected {
                            view.in_detail = false;
                        }
                        let file = file.filter(|_| selection == selected);
                        if view.notice.is_none()
                            && let Some(warning) = view.library.warnings.first()
                        {
                            view.notice = Some(
                                if view.zh {
                                    view.library.zh_warnings.first().unwrap_or(warning)
                                } else {
                                    warning
                                }
                                .clone(),
                            );
                        }
                        let slide = view.slide;
                        let same_file =
                            selection == selected && file.is_some() == view.file.is_some();
                        view.select(selected, file, window, cx);
                        if let Some(t) = target {
                            if t.notice.is_some() {
                                view.notice = t.notice;
                            }
                            if let Some(pos) =
                                view.visible.iter().position(|i| Some(*i) == selected)
                            {
                                view.scroll.scroll_to_item(
                                    pos / view.columns.max(1),
                                    ScrollStrategy::Nearest,
                                );
                            }
                        } else if same_file {
                            view.slide = slide;
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn refilter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.visible = self.matching_models(cx);
        self.scroll.scroll_to_item_strict(0, ScrollStrategy::Top);
        if !self.saving
            && !self.dirty(cx)
            && !self.selected.is_some_and(|i| self.visible.contains(&i))
        {
            self.in_detail = false;
            self.select(self.visible.first().copied(), None, window, cx);
        }
        cx.notify();
    }

    fn select(
        &mut self,
        selected: Option<usize>,
        file: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if selected.is_none() {
            self.in_detail = false;
        }
        if self.selected != selected {
            self.video_offset = 0;
            self.image_offset = 0;
        }
        self.selected = selected;
        // A video upload can target a newly added clip. Don't turn it into
        // a project selection or start playback during a scan.
        self.file = selected
            .and_then(|i| file.filter(|&j| self.library.models[i].files[j].group != "video"));
        self.slide = 0;
        self.lightbox = None;
        self.video_popup = None;
        self.draft = selected.map(|i| {
            let m = &self.library.models[i];
            Draft::new(m, self.file.and_then(|n| m.files.get(n)))
        });
        let text = self
            .draft
            .as_ref()
            .map(|d| d.original.clone())
            .unwrap_or_default();
        if self.notes.read(cx).value().as_ref() != text {
            self.notes
                .update(cx, |state, cx| state.set_value(text, window, cx));
        }
        cx.notify();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.in_detail || self.modal_open() || self.busy || self.saving || !self.dirty(cx) {
            return;
        }
        let (Some(index), Some(draft)) = (self.selected, self.draft.clone()) else {
            return;
        };
        if self.library.models[index].read_only
            || draft.id.is_empty()
            || draft.id != self.library.models[index].id
        {
            return;
        }
        if !self.library.indexed {
            self.request_index(Some(index), cx, Self::save);
            return;
        }
        let text = self.notes.read(cx).value().to_string();
        let root = self.root.clone();
        self.generation += 1;
        self.saving = true;
        self.notice = None;
        let job = cx.background_spawn(async move { draft.save(&root, text) });
        cx.spawn_in(window, async move |this, cx| {
            let result = job.await;
            let _ = this.update_in(cx, |view, window, cx| {
                view.saving = false;
                match result {
                    Ok(model) => {
                        let file = view.file.and_then(|old| {
                            let path = &view.library.models[index].files[old].path;
                            model.files.iter().position(|f| &f.path == path)
                        });
                        view.library.models[index] = model;
                        view.select(Some(index), file, window, cx);
                        if !view.visible.contains(&index) {
                            view.refilter(window, cx);
                        }
                    }
                    Err(e) if e.code == "INDEX_REQUIRED" => {
                        view.request_index(Some(index), cx, Self::save)
                    }
                    Err(e) => view.notice = Some(e.localized(view.zh).message),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

gpui_kit::actions!(
    forge3d,
    [Quit, Find, SaveNotes, ToggleSidebar, TogglePreview]
);

#[derive(Debug, PartialEq)]
enum Launch {
    Desktop,
    Mcp,
}

// Keep the invocation used by existing Codex and Claude Code workspaces.
// Reject obsolete command lines before opening a window or accessing a library.
fn launch(args: &[OsString]) -> Option<(Launch, Option<PathBuf>)> {
    let (root, rest) = match args {
        [flag, path, rest @ ..] if flag == "--root" && !path.is_empty() => {
            (Some(PathBuf::from(path)), rest)
        }
        _ => (None, args),
    };
    match rest {
        [] => Some((Launch::Desktop, root)),
        [arg] if arg == "mcp" => Some((Launch::Mcp, root)),
        _ => None,
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let (mode, root) = launch(&args).ok_or("Unsupported Forge3D launch arguments.")?;
    if cfg!(feature = "smoke") && (root.is_none() || mode != Launch::Desktop) {
        return Err("Expected --root <fixture library>".into());
    }
    let resolved = config::resolve_root(root.clone());
    // MCP must use the client's pipes even when a desktop window is already open.
    // Resolve relative roots before entering the default workspace.
    if mode == Launch::Mcp {
        let root = resolved?;
        if let Err(err) = env::set_current_dir(config::home()?.join("Forge3D"))
            && err.kind() != io::ErrorKind::NotFound
        {
            return Err(err.into());
        }
        tokio::runtime::Runtime::new()?.block_on(mcp::serve(root))?;
        return Ok(());
    }
    #[cfg(feature = "smoke")]
    smoke::check_root(resolved.as_ref().map_err(Clone::clone)?)?;
    let (root, startup_error) = match resolved {
        Ok(path) => (path, None),
        Err(error) => (
            PathBuf::new(),
            Some(preferences::Startup {
                explicit: root,
                error,
            }),
        ),
    };
    let session = if cfg!(feature = "smoke") {
        None
    } else {
        match config::desktop::Session::acquire() {
            Ok(None) => return Ok(()),
            Ok(primary) => primary,
            Err(error) => {
                eprintln!("Desktop session unavailable: {error}");
                None
            }
        }
    };
    let preferences = preferences::Preferences::load();
    let app = gpui_kit::application().with_assets(gpui_kit::assets::AllAssets);
    app.on_reopen(|cx| {
        cx.activate(true);
        if let Some(handle) = cx.windows().first() {
            let _ = handle.update(cx, |_, window, _| window.activate_window());
        }
    });
    app.run(move |cx| {
        gpui_kit::init(cx);
        preferences.flush_on_quit(cx);
        #[cfg(target_os = "macos")]
        cx.bind_keys([
            KeyBinding::new("cmd-f", Find, None),
            KeyBinding::new("cmd-k", Find, None),
            KeyBinding::new("cmd-s", SaveNotes, None),
            KeyBinding::new("cmd-b", ToggleSidebar, None),
            KeyBinding::new("cmd-i", TogglePreview, None),
            KeyBinding::new("cmd-q", Quit, None),
            KeyBinding::new("cmd-w", Quit, None),
        ]);
        #[cfg(not(target_os = "macos"))]
        cx.bind_keys([
            KeyBinding::new("ctrl-f", Find, None),
            KeyBinding::new("ctrl-k", Find, None),
            KeyBinding::new("ctrl-s", SaveNotes, None),
            KeyBinding::new("ctrl-b", ToggleSidebar, None),
            KeyBinding::new("ctrl-i", TogglePreview, None),
        ]);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let bounds = preferences.bounds(cx);
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(940.), px(640.))),
                #[cfg(target_os = "macos")]
                window_background: WindowBackgroundAppearance::Blurred,
                titlebar: Some(TitlebarOptions {
                    title: Some("Forge3D".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            cx,
            move |window, cx| {
                cx.new(|cx| Gallery::new(root, startup_error, preferences, session, window, cx))
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Launch, launch};
    use std::path::PathBuf;

    #[test]
    fn desktop_and_existing_mcp_configs_share_an_executable() {
        assert_eq!(launch(&[]), Some((Launch::Desktop, None)));
        let root = PathBuf::from("My Models");
        let mut args = vec!["--root".into(), root.clone().into_os_string()];
        assert_eq!(launch(&args), Some((Launch::Desktop, Some(root.clone()))));
        args.push("mcp".into());
        assert_eq!(launch(&args), Some((Launch::Mcp, Some(root))));
        assert_eq!(launch(&["mcp".into()]), Some((Launch::Mcp, None)));
        assert_eq!(launch(&["--root".into()]), None);
        assert_eq!(launch(&["model".into(), "list".into()]), None);
        args.push("extra".into());
        assert_eq!(launch(&args), None);
    }
}
