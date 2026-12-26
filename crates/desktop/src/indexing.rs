//! A deferred edit belongs to the exact model and ordered files shown at click time.
use super::*;
use crate::ui::{Palette, primary, row, stack};
use forge3d_core::{AppError, Model, Result as CoreResult};

type Resume = Box<dyn FnOnce(&mut Gallery, &mut Window, &mut Context<Gallery>)>;

pub struct PendingIndex {
    target: Option<Model>,
    file: Option<usize>,
    error: Option<AppError>,
    resume: Resume,
}

fn same_target(before: &Model, after: &Model) -> bool {
    fn fingerprint(f: &forge3d_core::FileEntry) -> (&str, &str, &str, u64) {
        (&f.path, &f.group, &f.modified, f.size)
    }
    !after.read_only
        && before.dir == after.dir
        && !before.id.is_empty()
        && before.id == after.id
        && before.revision == after.revision
        && before
            .files
            .iter()
            .map(fingerprint)
            .eq(after.files.iter().map(fingerprint))
}

pub fn build(root: &std::path::Path) -> CoreResult<Library> {
    verify(scan::scan(root, true)?)
}

fn verify(library: Library) -> CoreResult<Library> {
    if !library.indexed {
        return Err(AppError::new(
            "INDEX_REQUIRED",
            library
                .warnings
                .first()
                .map(String::as_str)
                .unwrap_or("The index could not be built."),
            library
                .zh_warnings
                .first()
                .map(String::as_str)
                .unwrap_or("未能建立索引。"),
        ));
    }
    Ok(library)
}

impl Gallery {
    pub fn defer_edit(
        &mut self,
        target: Option<usize>,
        cx: &mut Context<Self>,
        resume: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        if !self.busy && self.can_leave(cx) {
            self.request_index(target, cx, resume);
        }
    }

    // The database can also disappear while a form is already open.
    // Keep the underlying draft and its original revision through the retry.
    pub fn request_index(
        &mut self,
        target: Option<usize>,
        cx: &mut Context<Self>,
        resume: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        self.library.indexed = false;
        self.pending_index = Some(PendingIndex {
            target: target.map(|i| self.library.models[i].clone()),
            file: self.file,
            error: None,
            resume: Box::new(resume),
        });
        cx.notify();
    }

    pub fn index_prompt(&self, cx: &mut Context<Self>) -> Div {
        let p = Palette::new(cx);
        let error = self
            .pending_index
            .as_ref()
            .and_then(|request| request.error.clone());
        stack().w(px(460.)).bg(p.surface).rounded_xl().p_5().gap_4().shadow_lg()
            .child(div().font_weight(FontWeight::BOLD).text_size(px(18.))
                .child(self.t("建立模型库索引？","Build the library index?")))
            .child(p.muted().child(self.t("编辑前需要建立本地索引。完成后将继续刚才的操作，原始文件保持不变。","Editing requires a local index. Forge3D will continue your action once it is ready. Original files stay intact.")))
            .child(p.muted().child(self.root.display().to_string()))
            .when_some(error,|el,error|el.child(p.muted().bg(p.warning).p_2().child(error.localized(self.zh).message)))
            .child(row().justify_end().gap_2()
                .child(p.button("cancel-index").child(self.t("取消","Cancel"))
                    .on_click(cx.listener(|v,_,w,cx| v.dismiss(w,cx))))
                .child(primary("confirm-index").child(if self.saving {self.t("正在建立索引…","Indexing…")} else {self.t("建立索引并继续","Build index and continue")})
                    .on_click(cx.listener(|v,_,w,cx| v.confirm_index(w,cx)))))
    }

    pub fn confirm_index(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.saving || self.pending_index.is_none() {
            return;
        }
        self.saving = true;
        self.generation += 1;
        let root = self.root.clone();
        let job = cx.background_spawn(async move { build(&root) });
        cx.spawn_in(w, async move |this, cx| {
            let result = job.await;
            let _ = this.update_in(cx, |v, w, cx| {
                v.saving = false;
                let Some(mut request) = v.pending_index.take() else {
                    return;
                };
                match result {
                    Err(e) => {
                        request.error = Some(e);
                        v.pending_index = Some(request);
                    }
                    Ok(library) => {
                        v.library.indexed = true;
                        let valid = request.target.as_ref().is_none_or(|before| {
                            v.in_detail
                                && request.file == v.file
                                && v.selected.is_some_and(|i| {
                                    v.library.models[i].id == before.id
                                        && v.library.models[i].dir == before.dir
                                })
                                && library
                                    .find(&before.id)
                                    .is_ok_and(|after| same_target(before, after))
                        });
                        if valid {
                            (request.resume)(v, w, cx);
                        } else {
                            request.error = Some(AppError::new(
                                "METADATA_CONFLICT",
                                "The model or its files changed. Cancel and review the selection.",
                                "模型或文件已变化，请取消并重新核对。",
                            ));
                            v.pending_index = Some(request);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{Library, Model, same_target, verify};
    #[test]
    fn incomplete_scans_keep_the_cause_and_never_resume() {
        let library = Library {
            warnings: vec!["A folder was inaccessible".into()],
            zh_warnings: vec!["目录不可读".into()],
            ..Default::default()
        };
        let error = verify(library).unwrap_err();
        assert_eq!(error.message, "A folder was inaccessible");
        assert_eq!(error.localized(true).message, "目录不可读");
    }

    #[test]
    fn never_retarget_an_edit_when_a_scan_changes_the_selection() {
        let mut before = Model {
            id: "ad402631-f064-45b1-9059-46dfac900101".into(),
            dir: "Vase".into(),
            ..Default::default()
        };
        for path in ["working/A/One.3mf", "working/B/One.3mf"] {
            before.files.push(forge3d_core::FileEntry {
                path: path.into(),
                ..Default::default()
            });
        }
        assert!(same_target(&before, &before));
        let mut after = before.clone();
        after.id = "65c5b958-7de7-4754-8b9d-fbb7a8892301".into();
        assert!(!same_target(&before, &after));
        after = before.clone();
        after.files.reverse();
        assert!(!same_target(&before, &after));
        after.files.reverse();
        after.revision = "new".into();
        assert!(!same_target(&before, &after));
        after = before.clone();
        after.files[0].size = 1;
        assert!(!same_target(&before, &after));
    }
}
