use crate::{
    preview::render_image,
    ui::{Palette, icon, row, stack},
    video::playback::{Playback, Request, Sample},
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
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

use tokio::sync::oneshot;

type Response = (Sample, Option<Arc<RenderImage>>);
type Job = (Request, oneshot::Sender<Response>);

pub struct Player {
    pub duration: f64,
    pub position: f64,
    pub frame: Option<Arc<RenderImage>>,
    pub failure: bool,
    pub zh: bool,
    slider: Entity<SliderState>,
    playing: bool,
    dirty: bool,
    audio: bool,
    muted: bool,
    seeking: Option<Instant>,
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
        let (send, jobs) = mpsc::channel::<Job>();
        let _ = std::thread::Builder::new()
            .name("forge3d-video".into())
            .spawn(move || {
                let Ok(handle) = forge3d_core::image::open_asset(&root, &model, &file) else {
                    return;
                };
                let mut decoder = Playback::open(handle);
                for (request, reply) in jobs {
                    if reply.is_closed() {
                        break;
                    }
                    let Some(mut sample) = decoder.poll(request) else {
                        break;
                    };
                    let image = sample.pixels.take().map(render_image);
                    if reply.send((sample, image)).is_err() {
                        break;
                    }
                }
            });
        let playback = cx.spawn_in(window, async move |this, cx| {
            loop {
                let Ok(request) = this.update(cx, |p, _| p.next_frame()) else {
                    break;
                };
                let start = Instant::now();
                if let Some(request) = request {
                    // One sample in flight. Dropping a popup closes the
                    // channel even if the player was paused or still opening.
                    let (reply, result) = oneshot::channel();
                    let _ = send.send((request, reply));
                    let result = result.await;
                    let keep_decoding = this
                        .update_in(cx, |p, window, cx| {
                            let Ok((sample, image)) = result else {
                                p.playing = false;
                                p.failure = true;
                                cx.notify();
                                return false;
                            };
                            if p.serial != request.serial || p.playing != request.playing {
                                return true;
                            }
                            p.duration = sample.duration;
                            p.audio = sample.audio;
                            // Native seeks are asynchronous. Discard the old
                            // frame and keep polling while paused until the
                            // new frame arrives. A coarse seek or the end of
                            // a clip must not leave the timeline stuck.
                            if let Some(start) = p.seeking
                                && start.elapsed() < Duration::from_millis(600)
                                && (image.is_none()
                                    || (sample.position - request.position).abs() > 0.075)
                            {
                                p.dirty = true;
                                return true;
                            }
                            p.seeking = None;
                            p.position = sample.position;
                            if let Some(frame) = image
                                && let Some(old) = p.frame.replace(frame)
                            {
                                cx.drop_image(old, Some(window));
                            }
                            if p.duration > 0. {
                                if p.position >= p.duration - 0.001 {
                                    p.position = p.duration;
                                    p.playing = false;
                                }
                                p.slider.update(cx, |s, cx| {
                                    s.set_value((p.position / p.duration) as f32, window, cx)
                                });
                            }
                            cx.notify();
                            true
                        })
                        .unwrap_or(false);
                    if !keep_decoding {
                        break;
                    }
                }
                let wait = if request.is_none() {
                    Duration::from_millis(50)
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
            audio: false,
            muted: false,
            seeking: None,
            serial: 0,
            _playback: playback,
        }
    }

    fn next_frame(&mut self) -> Option<Request> {
        if !self.playing && !self.dirty && self.frame.is_some() {
            return None;
        }
        self.dirty = false;
        Some(Request {
            position: self.position,
            playing: self.playing,
            muted: self.muted,
            serial: self.serial,
        })
    }

    pub fn seek(&mut self, fraction: f64) {
        self.position = fraction.clamp(0., 1.) * self.duration;
        self.serial += 1;
        self.seeking = Some(Instant::now());
        self.dirty = true;
    }

    pub(crate) fn is_playing(&self) -> bool {
        self.playing
    }

    pub(crate) fn has_audio(&self) -> bool {
        self.audio
    }

    pub(crate) fn is_muted(&self) -> bool {
        self.muted
    }

    pub(crate) fn toggle_mute(&mut self) {
        if self.has_audio() {
            self.muted = !self.muted;
            self.dirty = true;
        }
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
        self.dirty = true;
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
        let sound = match (self.has_audio(), self.is_muted(), self.zh) {
            (false, _, true) => "无可用音轨",
            (false, _, false) => "No playable audio track",
            (true, true, true) => "取消静音",
            (true, true, false) => "Unmute",
            (true, false, true) => "静音",
            (true, false, false) => "Mute",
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
                        "文件可能已损坏，或系统不支持其编码。可在文件管理器中查看原文件。"
                    } else {
                        "The file may be damaged or its codec unavailable. Reveal it in the file manager to check the original."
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
                        .when(self.audio, |el| {
                            let symbol = if self.muted { "volume-x" } else { "volume-2" };
                            el.child(p.tool("toggle-audio", symbol, sound, !self.muted).on_click(
                                cx.listener(|p, _, _, cx| {
                                    p.toggle_mute();
                                    cx.notify();
                                }),
                            ))
                        })
                        .when(!self.audio, |el| {
                            el.child(
                                row()
                                    .id("no-audio")
                                    .text_color(p.muted)
                                    .tooltip(move |window, cx| {
                                        Tooltip::new(sound).build(window, cx)
                                    })
                                    .child(icon("volume-x", 16.)),
                            )
                        }),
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
