use crate::{
    preview::render_image,
    ui::{Palette, icon, row, stack},
    video::Decoder,
};
use forge3d_core::{FileEntry, Model};
use gpui_kit::{
    component::{
        slider::{Slider, SliderEvent, SliderState},
        tooltip::Tooltip,
    },
    prelude::*,
    *,
};
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

pub struct Player {
    pub duration: f64,
    pub position: f64,
    pub frame: Option<Arc<RenderImage>>,
    pub failure: bool,
    pub zh: bool,
    slider: Entity<SliderState>,
    playing: bool,
    dirty: bool,
    last_tick: Instant,
    serial: u64,
    // Dropping the dialog cancels the decode loop and releases the file handle.
    _playback: Task<()>,
}

pub(crate) fn timestamp(t: f64) -> String {
    let seconds = t.floor() as u64;
    if seconds < 3600 {
        format!("{}:{:02}", seconds / 60, seconds % 60)
    } else {
        format!(
            "{}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )
    }
}

impl Player {
    pub fn new(
        root: PathBuf,
        model: Model,
        file: FileEntry,
        zh: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let slider = cx.new(|_| SliderState::new().min(0.).max(1.).step(0.001));
        cx.subscribe(&slider, |this, _, event, cx| {
            if let SliderEvent::Change(value) = event {
                this.seek(value.start() as f64);
                cx.notify();
            }
        })
        .detach();
        cx.on_release(|this, cx| {
            if let Some(image) = this.frame.take() {
                cx.drop_image(image, None);
            }
        })
        .detach();
        let open = cx.background_spawn(async move {
            let handle =
                forge3d_core::image::open_asset(&root, &model, &file).map_err(|e| e.message)?;
            Decoder::open(handle)
        });
        let playback = cx.spawn_in(window, async move |this, cx| {
            let mut decoder = match open.await {
                Ok(decoder) => decoder,
                Err(_) => {
                    let _ = this.update(cx, |p, cx| {
                        p.playing = false;
                        p.failure = true;
                        cx.notify();
                    });
                    return;
                }
            };
            let duration = decoder.duration();
            if this.update(cx, |p, _| p.duration = duration).is_err() {
                return;
            }
            loop {
                // One decode in flight at most. A new seek invalidates the old
                // frame, and slow decodes skip ahead instead of queueing work.
                let Ok(request) = this.update(cx, |p, _| p.next_frame()) else {
                    break;
                };
                let start = Instant::now();
                if let Some((target, serial)) = request {
                    let (next, result) = cx
                        .background_spawn(async move {
                            let frame = decoder.frame(target).map(render_image);
                            (decoder, frame)
                        })
                        .await;
                    decoder = next;
                    let keep_decoding = this
                        .update_in(cx, |p, window, cx| {
                            if serial != p.serial {
                                return true;
                            }
                            if let Ok(frame) = result {
                                if let Some(old) = p.frame.replace(frame) {
                                    cx.drop_image(old, Some(window));
                                }
                                p.slider.update(cx, |s, cx| {
                                    s.set_value((target / duration) as f32, window, cx)
                                });
                            } else {
                                p.playing = false;
                                p.failure = true;
                            }
                            cx.notify();
                            !p.failure
                        })
                        .unwrap_or(false);
                    if !keep_decoding {
                        break;
                    }
                }
                let wait = if request.is_none() {
                    Duration::from_millis(65)
                } else {
                    Duration::from_millis(33).saturating_sub(start.elapsed())
                };
                cx.background_executor().timer(wait).await;
            }
        });
        Self {
            duration: 0.,
            position: 0.,
            frame: None,
            failure: false,
            zh,
            slider,
            playing: true,
            dirty: true,
            last_tick: Instant::now(),
            serial: 0,
            _playback: playback,
        }
    }

    fn next_frame(&mut self) -> Option<(f64, u64)> {
        if !self.playing && !self.dirty {
            return None;
        }
        if self.playing && !self.dirty {
            self.position =
                (self.position + self.last_tick.elapsed().as_secs_f64()).min(self.duration);
            if self.position >= self.duration {
                self.playing = false;
            }
        }
        self.last_tick = Instant::now();
        self.dirty = false;
        Some((self.position, self.serial))
    }

    pub fn seek(&mut self, fraction: f64) {
        self.position = fraction.clamp(0., 1.) * self.duration;
        self.serial += 1;
        self.dirty = true;
    }

    pub(crate) fn is_playing(&self) -> bool {
        self.playing
    }

    pub fn toggle(&mut self) {
        if self.failure {
            return;
        }
        if self.duration > 0. && self.position >= self.duration {
            self.seek(0.);
            self.playing = true;
        } else {
            self.playing = !self.playing;
        }
        self.last_tick = Instant::now();
    }
}

impl Render for Player {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::new(cx);
        let (symbol, action) = if self.is_playing() {
            ("pause", if self.zh { "暂停" } else { "Pause" })
        } else if self.position >= self.duration {
            ("rotate-ccw", if self.zh { "重播" } else { "Replay" })
        } else {
            ("play", if self.zh { "播放" } else { "Play" })
        };
        let muted = if self.zh {
            "无声预览"
        } else {
            "Silent preview"
        };
        let video = row()
            .id("video-frame")
            .w_full()
            .flex_1()
            .min_h_0()
            .justify_center()
            .bg(black())
            .text_color(white());
        let video = if self.failure {
            video.child(
                stack().gap_2().px_4().items_center()
                    .child(icon("video-off", 32.))
                    .child(if self.zh { "无法播放此视频" } else { "Unable to play this video" })
                    .child(div().text_size(px(13.)).text_color(rgb(0xbbbfc8)).child(if self.zh {
                        "请检查文件是否可用。当前仅支持非分片的 H.264 MP4 视频。"
                    } else {
                        "Check that the file is available. Only non-fragmented H.264 MP4 videos are supported."
                    })),
            )
        } else if let Some(frame) = self.frame.clone() {
            video
                .cursor_pointer()
                .on_click(cx.listener(|p, _, _, cx| {
                    p.toggle();
                    cx.notify();
                }))
                .child(img(frame).size_full().object_fit(ObjectFit::Contain))
        } else {
            video.child(if self.zh {
                "正在读取视频…"
            } else {
                "Opening video…"
            })
        };

        stack()
            .size_full()
            .min_h_0()
            .rounded_lg()
            .overflow_hidden()
            .bg(p.surface)
            .text_color(p.ink)
            .child(video)
            .when(!self.failure && self.duration > 0., |el| {
                el.child(
                    row()
                        .flex_shrink_0()
                        .h(px(44.))
                        .px_3()
                        .gap_3()
                        .child(
                            p.tool("toggle-play", symbol, action, true)
                                .on_click(cx.listener(|p, _, _, cx| {
                                    p.toggle();
                                    cx.notify();
                                })),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(Slider::new(&self.slider).horizontal()),
                        )
                        .child(div().flex_shrink_0().text_size(px(12.)).child(format!(
                            "{} / {}",
                            timestamp(self.position),
                            timestamp(self.duration)
                        )))
                        .child(
                            row()
                                .id("muted")
                                .text_color(p.muted)
                                .tooltip(move |window, cx| Tooltip::new(muted).build(window, cx))
                                .child(icon("volume-x", 16.)),
                        ),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::timestamp;

    #[test]
    fn video_times_use_elapsed_seconds_and_include_hours_for_long_prints() {
        assert_eq!(timestamp(0.), "0:00");
        assert_eq!(timestamp(62.99), "1:02");
        assert_eq!(timestamp(3599.95), "59:59");
        assert_eq!(timestamp(3723.), "1:02:03");
    }
}
