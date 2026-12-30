use super::*;
#[cfg(windows)]
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
#[cfg(windows)]
use windows_sys::Win32::{Foundation::POINT, Graphics::Gdi::*};

// Blend increasingly soft samples of the lower part of the artwork.
// Reflect the texture at the bottom edge so the colours continue seamlessly.
pub fn haze(pic: &image::RgbImage) -> image::RgbaImage {
    use image::imageops::{FilterType, fast_blur, resize};
    let small = resize(pic, 124, 124, FilterType::Triangle);
    let layers = [
        small.clone(),
        fast_blur(&small, 3.),
        fast_blur(&small, 10.),
        fast_blur(&small, 24.),
    ];
    image::RgbaImage::from_fn(124, 106, |x, y| {
        let row = 83 + y;
        let sample = if row < 124 { row } else { 247 - row };
        let level = (y as f32 / 35.).sqrt() * 1.7;
        let i = level.floor() as usize;
        let a = layers[i].get_pixel(x, sample).0;
        let b = layers[i + 1].get_pixel(x, sample).0;
        let mut out = [0; 4];
        for c in 0..3 {
            out[c] = (a[c] as f32 + (b[c] as f32 - a[c] as f32) * level.fract()).round() as u8;
        }
        out[3] = (255. * (y as f32 / 39.).min(1.)).round() as u8;
        image::Rgba(out)
    })
}

#[cfg(windows)]
pub fn install(ui: &Player, smoke: bool) -> slint::Timer {
    let weak = ui.as_weak();
    let timer = slint::Timer::default();
    let start = Instant::now();
    let mut last = start;
    let mut leave = None;
    let mut phase = 1f32;
    let mut region = None;
    let mut styled = None;
    let mut flight = None;
    let mut offset = (312. * ui.window().scale_factor()).round() as i32;
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(16),
        move || {
            let p = weak.unwrap();
            let provider = p.window().window_handle();
            let Ok(handle) = provider.window_handle() else {
                return;
            };
            let RawWindowHandle::Win32(handle) = handle.as_raw() else {
                return;
            };
            let hwnd = handle.hwnd.get() as windows_sys::Win32::Foundation::HWND;
            if styled != Some(hwnd) {
                // winit retains WS_CAPTION even without decorations. Region changes
                // can expose a native tool caption for one frame.
                crate::tray::install(hwnd, smoke);
                unsafe {
                    let base = GetWindowLongW(hwnd, GWL_STYLE) as u32;
                    SetWindowLongW(hwnd, GWL_STYLE, crate::tray::frameless(base) as i32);
                    let old = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
                    let style = (old | WS_EX_TOOLWINDOW)
                        & !(WS_EX_APPWINDOW
                            | WS_EX_WINDOWEDGE
                            | WS_EX_CLIENTEDGE
                            | WS_EX_DLGMODALFRAME);
                    SetWindowLongW(hwnd, GWL_EXSTYLE, style as i32);
                    SetWindowPos(
                        hwnd,
                        std::ptr::null_mut(),
                        0,
                        0,
                        0,
                        0,
                        SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                    let actual = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
                    if smoke {
                        assert_eq!(
                            actual & (WS_EX_TOOLWINDOW | WS_EX_APPWINDOW),
                            WS_EX_TOOLWINDOW
                        );
                        assert_ne!(actual & WS_EX_TOPMOST, 0);
                    }
                }
                styled = Some(hwnd);
            }
            if smoke {
                let style = unsafe { GetWindowLongW(hwnd, GWL_STYLE) } as u32;
                assert_eq!(style & (WS_CAPTION | WS_SYSMENU | WS_THICKFRAME), 0);
                assert_ne!(style & WS_POPUP, 0);
            }
            crate::tray::check_relaunch(hwnd);
            let scale = p.window().scale_factor();
            let pos = p.window().position();
            if !p.get_panel_visible() && !p.get_moving() {
                p.set_panel_right(
                    (pos.x + offset) >= 0 && ((pos.x + offset) as f32) < 312. * scale,
                );
            }
            let shift = if !p.get_panel_right() {
                (312. * scale).round() as i32
            } else {
                0
            };
            if shift != offset {
                p.window()
                    .set_position(PhysicalPosition::new(pos.x + offset - shift, pos.y));
                offset = shift;
            }
            let now = Instant::now();
            let dt = (now - last).as_secs_f32();
            last = now;
            let mut pt = POINT::default();
            if unsafe { GetCursorPos(&mut pt) } != 0 {
                let x = ((pt.x - p.window().position().x - offset) as f32
                    / p.window().scale_factor())
                .clamp(0., 248.);
                if x != p.get_light() {
                    p.set_light(x);
                }
            }
            let over = if smoke {
                (2200..7750).contains(&start.elapsed().as_millis())
            } else {
                unsafe { WindowFromPoint(pt) == hwnd }
            };
            if p.get_moving() {
                let (begin, from, to) = *flight.get_or_insert_with(|| {
                    let mut target = destination(&p, !p.get_top());
                    if p.get_panel_right() {
                        target.x += (312. * scale).round() as i32;
                    }
                    (now, p.window().position(), target)
                });
                let t = ((now - begin).as_secs_f32() / 0.30).min(1.);
                let (head, tail, ribbon) = stretch(t);
                let dy = (to.y - from.y) as f32;
                let scale = p.window().scale_factor();
                p.set_extension(dy.abs() * (head - tail) / scale);
                p.set_ribbon(ribbon);
                p.window().set_position(PhysicalPosition::new(
                    from.x + ((to.x - from.x) as f32 * (head + tail) * 0.5).round() as i32,
                    from.y + (dy * if dy < 0. { head } else { tail }).round() as i32,
                ));
                phase = 1.;
                leave = None;
                if t >= 1. {
                    p.set_top(!p.get_top());
                    p.set_moving(false);
                    flight = None;
                }
            } else if p.get_setup() {
                phase = 1.;
                leave = None;
            } else if over || p.get_dragging() {
                leave = None;
                phase = (phase + dt / 0.36).min(1.);
            } else if leave.get_or_insert(now).elapsed() > Duration::from_millis(240) {
                phase = (phase - dt / 0.31).max(0.);
            }
            let reveal = 1. - (1. - phase).powi(4) * (1. + 4. * phase);
            let s = p.window().scale_factor();
            let height = ((68. + 310. * reveal + p.get_extension()) * s).round() as i32;
            let y = if p.get_top() || p.get_moving() {
                0
            } else {
                (378. * s).round() as i32 - height
            };
            let inset = (105. * p.get_ribbon() * s).round() as i32;
            let width = 560.;
            let hidden = if p.get_panel_visible() {
                (312. * s * (1. - p.get_slide())).round() as i32
            } else {
                (312. * s).round() as i32
            };
            let key = (y, height, s, inset, width, hidden, p.get_panel_right());
            if p.get_reveal() != reveal {
                p.set_reveal(reveal);
            }
            if region == Some(key) {
                return;
            }

            // Keep the native hit region in sync with the animated Slint clip.
            unsafe {
                let d = (40. * s) as i32;
                let mask = CreateRoundRectRgn(
                    inset + if p.get_panel_right() { 0 } else { hidden },
                    y,
                    (width * s).round() as i32 + 1
                        - inset
                        - if p.get_panel_right() { hidden } else { 0 },
                    y + height + 1,
                    d,
                    d,
                );
                if !mask.is_null() {
                    if SetWindowRgn(hwnd, mask, 1) == 0 {
                        DeleteObject(mask);
                    } else {
                        region = Some(key);
                    }
                }
            }
        },
    );
    timer
}

#[test]
fn opacity_reaches_full_before_seam() {
    let pixels = haze(&image::RgbImage::from_pixel(
        248,
        248,
        image::Rgb([90, 120, 170]),
    ));
    assert_eq!(pixels[(0, 0)][3], 0);
    assert_eq!(pixels[(0, 40)][3], 255);
    assert!(pixels.pixels().all(|p| p[0].abs_diff(90) < 3));
}

pub fn image(pic: &image::RgbaImage) -> Image {
    Image::from_rgba8(SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
        pic.as_raw(),
        pic.width(),
        pic.height(),
    ))
}

// Rounded lens: the normal bends the album texture near the rim.
// A broad transmitted layer and a sharper reflection share the same normal.
pub fn lens(pic: &image::RgbImage, w: u32, h: u32, r: f32) -> image::RgbaImage {
    use image::imageops::{FilterType, fast_blur, resize};
    let src = resize(pic, 128, 128, FilterType::Triangle);
    let soft = fast_blur(&src, 6.);
    let sharp = fast_blur(&src, 1.3);
    image::RgbaImage::from_fn(w * 2, h * 2, |i, j| {
        let x = (i as f32 + 0.5) / 2.;
        let y = (j as f32 + 0.5) / 2.;
        let dx = x - x.clamp(r, w as f32 - r);
        let dy = y - y.clamp(r, h as f32 - r);
        let d = dx.hypot(dy).max(0.001);
        let edge = r - d;
        if edge < -0.5 {
            return image::Rgba([0; 4]);
        }
        let (nx, ny) = (dx / d, dy / d);
        let bend = (1. - edge / 10.).clamp(0., 1.).powi(3);
        let u = ((x - nx * bend * 17.) / w as f32 * 127.).clamp(0., 127.) as u32;
        let v = (35. + (y - ny * bend * 15.) / h as f32 * 83.).clamp(0., 127.) as u32;
        let sample = soft[(u, v)];
        let reflection = sharp[(u, v)];
        let light = (-0.48 * nx - 0.88 * ny).abs();
        let spec = light.powi(3) * (145. * (-edge.max(0.) * 1.6).exp() + 26. * bend);
        let mut out = [0; 4];
        for c in 0..3 {
            let base = sample[c] as f32 * (0.50 - 0.28 * bend) + reflection[c] as f32 * 0.44 * bend;
            out[c] = (base + spec + 13. + (1. - y / h as f32) * 12.) as u8;
        }
        out[3] = (245. * (edge + 0.5).clamp(0., 1.)) as u8;
        image::Rgba(out)
    })
}

fn stretch(t: f32) -> (f32, f32, f32) {
    let ease = |v: f32| {
        let v = v.clamp(0., 1.);
        1. - (1. - v).powi(4) * (1. + 4. * v)
    };
    (
        ease(t / 0.66),
        ease((t - 0.34) / 0.66),
        ease((t / 0.34).min((1. - t) / 0.70)),
    )
}

#[test]
fn ribbon_returns_to_rest() {
    for t in [0., 1.] {
        assert_eq!(stretch(t), (t, t, 0.));
    }
    let (a, b, w) = stretch(0.5);
    assert!(a - b > 0.5 && w > 0.95);
}

#[cfg(not(windows))]
pub fn install(ui: &Player, _smoke: bool) -> slint::Timer {
    use slint::winit_030::{EventResult, WinitWindowAccessor, winit::event::WindowEvent};
    use std::{cell::Cell, rc::Rc};
    let inside = Rc::new(Cell::new(false));
    let event_inside = inside.clone();
    let weak = ui.as_weak();
    ui.window().on_winit_window_event(move |window, event| {
        match event {
            WindowEvent::CursorEntered { .. } => event_inside.set(true),
            WindowEvent::CursorLeft { .. } => event_inside.set(false),
            WindowEvent::CursorMoved { position, .. } => {
                event_inside.set(true);
                if let Some(p) = weak.upgrade() {
                    p.set_light(
                        (position.x as f32 / window.scale_factor()
                            - if p.get_panel_visible() && !p.get_panel_right() {
                                312.
                            } else {
                                0.
                            })
                        .clamp(0., 248.),
                    );
                }
            }
            _ => {}
        }
        EventResult::Propagate
    });
    let weak = ui.as_weak();
    let timer = slint::Timer::default();
    let mut last = Instant::now();
    let mut phase = 1f32;
    let mut leave = None;
    let mut anchor = None;
    let mut flight = None;
    let mut initial = true;
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(16),
        move || {
            let Some(p) = weak.upgrade() else { return };
            let w = p.window();
            let scale = w.scale_factor();
            let now = Instant::now();
            let dt = (now - last).as_secs_f32();
            last = now;
            if initial || p.get_moving() || !p.get_panel_visible() {
                if let Some(Some(m)) = w.with_winit_window(|win| win.current_monitor()) {
                    let origin = m.position();
                    let size = m.size();
                    if initial {
                        w.set_position(PhysicalPosition::new(
                            origin.x + size.width as i32 - (266. * scale) as i32,
                            origin.y + size.height as i32 - (448. * scale) as i32,
                        ));
                        initial = false;
                    }
                    if !p.get_panel_visible() {
                        p.set_panel_right(w.position().x - origin.x < (312. * scale) as i32);
                    }
                    if p.get_moving() {
                        let (begin, from, to) = *flight.get_or_insert_with(|| {
                            (
                                now,
                                w.position(),
                                PhysicalPosition::new(
                                    origin.x + size.width as i32 - (266. * scale) as i32,
                                    if p.get_top() {
                                        origin.y + size.height as i32 - (448. * scale) as i32
                                    } else {
                                        origin.y + (52. * scale) as i32
                                    },
                                ),
                            )
                        });
                        let t = ((now - begin).as_secs_f32() / 0.3).min(1.);
                        let (head, tail, ribbon) = stretch(t);
                        let dy = (to.y - from.y) as f32;
                        p.set_ribbon(ribbon);
                        p.set_extension(dy.abs() * (head - tail) / scale);
                        w.set_position(PhysicalPosition::new(
                            from.x + ((to.x - from.x) as f32 * head) as i32,
                            from.y + (dy * if dy < 0. { head } else { tail }) as i32,
                        ));
                        if t >= 1. {
                            flight = None;
                            p.set_top(!p.get_top());
                            p.set_moving(false);
                        }
                        anchor = None;
                        return;
                    }
                } else if p.get_moving() {
                    p.set_moving(false);
                }
            }
            if p.get_setup() || inside.get() || p.get_dragging() {
                leave = None;
                phase = (phase + dt / 0.36).min(1.);
            } else if leave.get_or_insert(now).elapsed() > Duration::from_millis(240) {
                phase = (phase - dt / 0.31).max(0.);
            }
            let reveal = 1. - (1. - phase).powi(4) * (1. + 4. * phase);
            let x = if p.get_panel_visible() && !p.get_panel_right() {
                (312. * scale).round() as i32
            } else {
                0
            };
            let y = if p.get_top() {
                0
            } else {
                (310. * (1. - reveal) * scale).round() as i32
            };
            if let Some((old_x, old_y)) = anchor
                && (x, y) != (old_x, old_y)
            {
                let pos = w.position();
                w.set_position(PhysicalPosition::new(pos.x + old_x - x, pos.y + y - old_y));
            }
            anchor = Some((x, y));
            if p.get_reveal() != reveal {
                p.set_reveal(reveal);
            }
        },
    );
    timer
}
