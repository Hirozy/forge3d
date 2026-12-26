use crate::{preview::render_image, ui::icon, video::Decoder};
use forge3d_core::{FileEntry, Model};
use gpui_kit::{
    component::slider::{Slider, SliderEvent, SliderState},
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
}

fn timestamp(t: f64) -> String {
    let seconds = t.floor() as u64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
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
        cx.spawn_in(window, async move |this, cx| {
            let mut decoder = match open.await {
                Ok(decoder) => decoder,
                Err(_) => {
                    let _ = this.update(cx, |p, cx| {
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
                    let failed = result.is_err();
                    if this
                        .update_in(cx, |p, window, cx| {
                            if serial != p.serial {
                                return;
                            }
                            if let Ok(frame) = result {
                                if let Some(old) = p.frame.replace(frame) {
                                    cx.drop_image(old, Some(window));
                                }
                                p.slider.update(cx, |s, cx| {
                                    s.set_value((target / duration) as f32, window, cx)
                                });
                            } else {
                                p.failure = true;
                            }
                            cx.notify();
                        })
                        .is_err()
                        || failed
                    {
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
        })
        .detach();
        Self {
            duration: 0.,
            position: 0.,
            frame: None,
            failure: false,
            zh,
            slider,
            playing: false,
            dirty: true,
            last_tick: Instant::now(),
            serial: 0,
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

    pub fn toggle(&mut self) {
        if self.position >= self.duration {
            self.seek(0.);
        }
        self.playing = !self.playing;
        self.last_tick = Instant::now();
    }
}

impl Render for Player {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let label = if self.failure {
            if self.zh {
                "无法解码，请选择 H.264 MP4 视频"
            } else {
                "Cannot decode. Select an H.264 MP4."
            }
        } else if self.zh {
            "正在读取视频…"
        } else {
            "Opening video…"
        };
        div()
            .w_full()
            .rounded_lg()
            .overflow_hidden()
            .bg(rgb(0x182130))
            .text_color(white())
            .child(
                div()
                    .h(px(176.))
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when_some(self.frame.clone(), |el, frame| {
                        el.child(img(frame).size_full().object_fit(ObjectFit::Contain))
                    })
                    .when(self.frame.is_none() || self.failure, |el| el.child(label)),
            )
            .when(!self.failure && self.duration > 0., |el| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .px_3()
                        .gap_2()
                        .h(px(38.))
                        .child(
                            div()
                                .id("toggle-play")
                                .cursor_pointer()
                                .on_click(cx.listener(|p, _, _, cx| {
                                    p.toggle();
                                    cx.notify();
                                }))
                                .child(icon(if self.playing { "pause" } else { "play" }, 17.)),
                        )
                        .child(div().flex_1().child(Slider::new(&self.slider).horizontal()))
                        .child(div().text_xs().child(format!(
                            "{} / {}",
                            timestamp(self.position),
                            timestamp(self.duration)
                        ))),
                )
            })
    }
}
