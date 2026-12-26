//! The GUI displays only the file plan from core. A confirmation reuses the
//! exact mode, executable and revision the user reviewed.
use super::*;
use crate::ui::{Palette, icon, primary, row, stack};
use forge3d_core::{Result as CoreResult, agent};
use serde::Deserialize;
use std::path::Path;

#[derive(Deserialize)]
struct Change {
    path: String,
    status: String,
}

#[derive(Deserialize)]
struct Plan {
    workspace: PathBuf,
    root: PathBuf,
    executable: PathBuf,
    force: bool,
    revision: String,
    files: Vec<Change>,
}

fn load(root: &Path, force: bool, confirm: Option<Plan>) -> CoreResult<Plan> {
    let report = if let Some(plan) = confirm {
        agent::init(root, &plan.revision, plan.force, &plan.executable)?
    } else {
        agent::preview(root, force, &env::current_exe()?)?
    };
    Ok(serde_json::from_value(serde_json::to_value(report)?)?)
}

pub(crate) struct Setup {
    force: bool,
    done: bool,
    plan: Option<Plan>,
    error: Option<String>,
}

impl Gallery {
    pub(crate) fn agent_setup(
        &mut self,
        force: bool,
        apply: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.saving || self.busy || (self.setup.is_none() && !self.can_leave(cx)) {
            return;
        }
        let confirm = if apply {
            let Some(plan) = self.setup.as_mut().and_then(|s| s.plan.take()) else {
                return;
            };
            Some(plan)
        } else {
            None
        };
        self.setup = Some(Setup {
            force,
            done: false,
            plan: None,
            error: None,
        });
        self.saving = true;
        let root = self.root.clone();
        let job = cx.background_spawn(async move { load(&root, force, confirm) });
        cx.spawn_in(window, async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |view, cx| {
                view.saving = false;
                if let Some(state) = view.setup.as_mut() {
                    match result {
                        Ok(plan) => {
                            state.done = apply;
                            state.plan = Some(plan);
                        }
                        Err(e) => state.error = Some(e.localized(view.zh).message),
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn setup_dialog(&self, cx: &mut Context<Self>) -> Div {
        let state = self.setup.as_ref().unwrap();
        let p = Palette::new(cx);
        let force = state.force;
        let apply = state.plan.as_ref().is_some_and(|plan| {
            plan.files
                .iter()
                .any(|f| matches!(f.status.as_str(), "create" | "update"))
        });
        let mut card = stack().w(px(500.)).bg(p.surface).rounded_xl().shadow_lg().p_5().gap_3()
            .child(row().gap_2().text_size(px(18.)).font_weight(FontWeight::BOLD)
                .child(icon("bot",20.)).child(self.t("配置 Agent", "Set up agents")))
            .child(p.muted().child(self.t("在模型库中配置 Codex 和 Claude Code，使用当前应用运行 MCP。", "Set up Codex and Claude Code in this library. This application runs the MCP server.")));
        if let Some(plan) = &state.plan {
            for (label, path) in [
                (self.t("工作目录", "Workspace"), &plan.workspace),
                (self.t("模型库", "Library"), &plan.root),
                (self.t("程序", "Executable"), &plan.executable),
            ] {
                let path = path.display().to_string();
                card = card.child(
                    row()
                        .gap_2()
                        .child(p.muted().w(px(78.)).child(label))
                        .child(
                            p.muted()
                                .id(label)
                                .flex_1()
                                .truncate()
                                .child(path.clone())
                                .tooltip(move |window, cx| {
                                    gpui_kit::component::tooltip::Tooltip::new(path.clone())
                                        .build(window, cx)
                                }),
                        ),
                );
            }
            card = card.child(p.line());
            for file in &plan.files {
                let label = match file.status.as_str() {
                    "create" => self.t("新建", "Create"),
                    "update" => self.t("更新", "Update"),
                    "created" => self.t("已新建", "Created"),
                    "updated" => self.t("已更新", "Updated"),
                    "unchanged" => self.t("无需更新", "Unchanged"),
                    _ => self.t("冲突，跳过", "Conflict, skipped"),
                };
                card = card.child(
                    row().justify_between().child(file.path.clone()).child(
                        p.muted()
                            .when(file.status == "conflict", |e| e.text_color(rgb(0xd68c22)))
                            .child(label),
                    ),
                );
            }
            card = card.child(p.line());
            if plan.force && !state.done {
                card=card.child(p.muted().bg(p.warning).p_2().rounded_md().child(self.t(
                    "将覆盖 Forge3D 管理的说明和同名 MCP 配置中的手动修改。其他内容会保留。",
                    "Manual edits to Forge3D instructions and MCP entries will be overwritten. Unrelated content is preserved."
                )));
            }
        }
        card.when_some(state.error.clone(), |e, error| {
            e.child(div().bg(p.warning).rounded_md().p_2().child(error))
        })
        .when(self.saving, |e| {
            e.child(p.muted().child(self.t("正在处理…", "Working…")))
        })
        .when(!self.saving && !state.done, |e| {
            e.child(
                row()
                    .id("agent-force")
                    .gap_2()
                    .text_size(px(13.))
                    .cursor_pointer()
                    .child(icon(if force { "square-check" } else { "square" }, 16.))
                    .child(self.t(
                        "强制更新 Forge3D 管理的内容",
                        "Force update Forge3D-managed sections",
                    ))
                    .on_click(cx.listener(move |v, _, w, cx| v.agent_setup(!force, false, w, cx))),
            )
        })
        .child(row().gap_2().justify_end().when(!self.saving, |e| {
            e.child(
                p.button("close-setup")
                    .child(self.t("关闭", "Close"))
                    .on_click(cx.listener(|v, _, w, cx| v.dismiss(w, cx))),
            )
            .when(state.error.is_some(), |e| {
                e.child(
                    p.button("retry-setup")
                        .child(self.t("重新预览", "Review again"))
                        .on_click(
                            cx.listener(move |v, _, w, cx| v.agent_setup(force, false, w, cx)),
                        ),
                )
            })
            .when(apply && !state.done, |e| {
                e.child(
                    primary("confirm-setup")
                        .child(self.t("确认写入", "Apply changes"))
                        .on_click(
                            cx.listener(move |v, _, w, cx| v.agent_setup(force, true, w, cx)),
                        ),
                )
            })
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::load;
    #[test]
    fn preview_is_read_only_and_stale_setup_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let plan = load(root, false, None).unwrap();
        assert_eq!(plan.files.len(), 4);
        assert!(!root.join("AGENTS.md").exists());
        std::fs::write(root.join("AGENTS.md"), "Keep this").unwrap();
        assert_eq!(
            load(root, false, Some(plan)).err().unwrap().code,
            "AGENT_CONFLICT"
        );
        let next = load(root, true, None).unwrap();
        let exe = next.executable.clone();
        load(root, true, Some(next)).unwrap();
        let command = std::fs::read_to_string(root.join(".mcp.json")).unwrap();
        let file: serde_json::Value = serde_json::from_str(&command).unwrap();
        assert_eq!(
            file["mcpServers"]["forge3d"]["command"],
            exe.to_str().unwrap()
        );
        assert!(
            std::fs::read_to_string(root.join("AGENTS.md"))
                .unwrap()
                .starts_with("Keep this")
        );
    }
}
