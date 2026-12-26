//! Draft photos keep their original indices until a single revision-checked save.
use super::*;
use forge3d_core::filaments::sample;
use gpui_kit::component::tooltip::Tooltip;

impl InventoryView {
    pub(in crate::inventory) fn choose_images(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy() || self.stale() {
            return;
        }
        if !self.stock.indexed {
            self.pending = Some(Pending::Pick);
            cx.notify();
            return;
        }
        let dialog = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(self.t("添加示例图", "Add samples").into()),
        });
        self.saving = true;
        let product = self.selected.clone();
        cx.spawn_in(window, async move |this, cx| {
            let paths = dialog.await;
            let _ = this.update_in(cx, |v, w, cx| {
                v.saving = false;
                match paths {
                    Ok(Ok(Some(paths))) if !paths.is_empty() => {
                        if let Some(draft) = &mut v.draft {
                            if draft.images.len() + paths.len() > sample::MAX_FILES {
                                v.notice = Some(AppError::new(
                                    "FILE_TOO_LARGE",
                                    "Choose up to 16 images per upload.",
                                    "每次最多添加 16 张图片。",
                                ));
                            } else {
                                v.notice = None;
                                v.thumbnails.get_mut().forget_picked(cx);
                                draft.images.extend(paths);
                            }
                        } else if v.selected == product {
                            v.apply(
                                Change::Edit(Target::Product(product), json!({}), paths),
                                w,
                                cx,
                            );
                        }
                    }
                    Ok(Ok(_)) => {}
                    _ => {
                        v.notice = Some(AppError::new(
                            "PICKER_ERROR",
                            "Could not open the file picker.",
                            "无法打开文件选择器。",
                        ))
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn image_tile(
        &self,
        draft: &Draft,
        product: Option<&Product>,
        i: usize,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let picked = product.is_none();
        let removed = !picked && draft.removed.contains(&i);
        let photo = match product {
            Some(product) => Photo::stored(product, i),
            None => Photo::Picked(draft.images[i].clone()),
        };
        let preview = self.thumbnail(photo.clone(), cx);
        let failed = preview.is_none() && self.thumbnails.borrow().failed(&photo);
        let name = if picked {
            draft.images[i]
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        } else {
            format!("{} {}", self.t("示例图", "Sample"), i + 1)
        };
        let editable = picked || matches!(draft.mode, Mode::Product);
        let hint = if failed {
            format!("{} · {name}", self.t("无法读取图片", "Image unavailable"))
        } else if editable {
            let action = if removed {
                self.t("恢复", "Restore")
            } else if picked {
                self.t("取消添加", "Deselect")
            } else {
                self.t("移除", "Remove")
            };
            format!("{action} · {name}")
        } else {
            name
        };
        row()
            .id((
                if picked {
                    "picked-sample"
                } else {
                    "saved-sample"
                },
                i,
            ))
            .relative()
            .size(px(68.))
            .flex_shrink_0()
            .rounded_md()
            .overflow_hidden()
            .justify_center()
            .bg(p.canvas)
            .border_1()
            .border_color(if picked { p.accent } else { p.border })
            .when(failed, |el| el.bg(p.warning))
            .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
            .when(preview.is_none(), |el| {
                el.child(p.muted().child(if failed {
                    self.t("不可用", "Invalid").to_owned()
                } else {
                    format!("#{}", i + 1)
                }))
            })
            .when_some(preview, |el, image| {
                el.child(
                    img(image)
                        .size_full()
                        .object_fit(ObjectFit::Cover)
                        .when(removed, |el| el.opacity(0.25)),
                )
            })
            .when(editable, |el| {
                el.cursor_pointer()
                    .hover(move |s| s.border_color(p.accent))
                    .child(
                        row()
                            .absolute()
                            .top_1()
                            .right_1()
                            .size(px(21.))
                            .rounded_full()
                            .justify_center()
                            .bg(if removed { p.accent } else { rgb(0x303644) })
                            .text_color(white())
                            .child(icon(if removed { "refresh-cw" } else { "x" }, 14.)),
                    )
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if !v.busy()
                            && let Some(d) = &mut v.draft
                        {
                            if picked {
                                if i < d.images.len() {
                                    d.images.remove(i);
                                }
                            } else if !d.removed.remove(&i) {
                                d.removed.insert(i);
                            }
                            cx.notify();
                        }
                    }))
            })
    }

    pub(super) fn image_editor(&self, draft: &Draft, p: Palette, cx: &mut Context<Self>) -> Div {
        let mut panel = stack().gap_2();
        let product = draft.shared_product(&self.stock, &self.selected, cx);
        if let Some(product) = product.filter(|p| !p.images.is_empty()) {
            const PAGE: usize = 8;
            let pages = product.images.len().div_ceil(PAGE);
            let page = draft.page.min(pages - 1);
            let start = PAGE * page;
            let count = product.images.len() - draft.removed.len();
            panel =
                panel
                    .child(
                        row()
                            .gap_1()
                            .child(p.muted().flex_1().child(format!(
                                "{} · {count}",
                                self.t("共享图片", "Shared photos")
                            )))
                            .when(!draft.removed.is_empty(), |el| {
                                el.child(
                                    p.button("restore-samples")
                                        .px_2()
                                        .child(format!(
                                            "{} ({})",
                                            self.t("恢复", "Restore"),
                                            draft.removed.len()
                                        ))
                                        .on_click(cx.listener(|v, _, _, cx| {
                                            if !v.busy()
                                                && let Some(d) = &mut v.draft
                                            {
                                                d.removed.clear();
                                                cx.notify();
                                            }
                                        })),
                                )
                            })
                            .when(pages > 1, |el| {
                                el.child(
                                    p.tool(
                                        "sample-page-prev",
                                        "chevron-left",
                                        self.t("上一页", "Previous page"),
                                        false,
                                    )
                                    .on_click(cx.listener(
                                        move |v, _, _, cx| {
                                            if let Some(d) = &mut v.draft {
                                                d.page = (page + pages - 1) % pages;
                                                cx.notify();
                                            }
                                        },
                                    )),
                                )
                                .child(p.muted().child(format!("{} / {pages}", page + 1)))
                                .child(
                                    p.tool(
                                        "sample-page-next",
                                        "chevron-right",
                                        self.t("下一页", "Next page"),
                                        false,
                                    )
                                    .on_click(cx.listener(
                                        move |v, _, _, cx| {
                                            if let Some(d) = &mut v.draft {
                                                d.page = (page + 1) % pages;
                                                cx.notify();
                                            }
                                        },
                                    )),
                                )
                            }),
                    )
                    .child(
                        row().gap_2().flex_wrap().children(
                            (start..(start + PAGE).min(product.images.len()))
                                .map(|i| self.image_tile(draft, Some(product), i, p, cx)),
                        ),
                    );
        }
        panel
            .child(
                row()
                    .gap_2()
                    .child(
                        p.button("stock-pick")
                            .child(icon("image-plus", 15.))
                            .child(self.t("添加示例图", "Add samples"))
                            .on_click(cx.listener(|v, _, w, cx| v.choose_images(w, cx))),
                    )
                    .when(!draft.images.is_empty(), |el| {
                        el.child(p.muted().child(format!("+{}", draft.images.len())))
                            .child(
                                p.tool(
                                    "stock-clear",
                                    "x",
                                    self.t("清空已选图片", "Clear selection"),
                                    false,
                                )
                                .on_click(cx.listener(
                                    |v, _, _, cx| {
                                        if !v.busy()
                                            && let Some(d) = &mut v.draft
                                        {
                                            d.images.clear();
                                            v.thumbnails.get_mut().forget_picked(cx);
                                            cx.notify();
                                        }
                                    },
                                )),
                            )
                    }),
            )
            .child(p.muted().child(self.t(
                "JPEG、PNG 或 WebP，每张 ≤ 16 MiB，每批 ≤ 16 张、共 64 MiB。",
                "JPEG, PNG or WebP, up to 16 MiB each. Up to 16 images and 64 MiB total.",
            )))
            .when(!draft.images.is_empty(), |el| {
                el.child(row().gap_2().flex_wrap().children(
                    (0..draft.images.len()).map(|i| self.image_tile(draft, None, i, p, cx)),
                ))
            })
    }
}
