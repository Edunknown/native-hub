//! Controller input on Linux / Steam Deck. In game mode there is no mouse: the Deck's
//! controls (or any controller) arrive here through gilrs and go to the interface as
//! `gamepad` events ("up", "down", "left", "right", "a", "b", "x", "y", "lb", "rb", "start",
//! "select"), which move the focus between buttons and links.
//!
//! Only while NATIVE HUB's window has the focus, so playing a game opened from here never
//! moves anything in NATIVE HUB behind it.

use std::time::{Duration, Instant};

use gilrs::{Axis, Button, EventType, Gilrs};
use tauri::{AppHandle, Emitter, Manager};

/// First repeat of a held direction, and the rest.
const REPEAT_FIRST: Duration = Duration::from_millis(380);
const REPEAT_NEXT: Duration = Duration::from_millis(110);
/// How far the stick has to move to count as a direction.
const STICK: f32 = 0.6;

fn button_name(b: Button) -> Option<&'static str> {
    Some(match b {
        Button::DPadUp => "up",
        Button::DPadDown => "down",
        Button::DPadLeft => "left",
        Button::DPadRight => "right",
        Button::South => "a",
        Button::East => "b",
        Button::West => "x",
        Button::North => "y",
        Button::LeftTrigger => "lb",
        Button::RightTrigger => "rb",
        Button::Start => "start",
        Button::Select => "select",
        _ => return None,
    })
}

pub fn start(app: AppHandle) {
    std::thread::Builder::new()
        .name("gamepad".into())
        .spawn(move || {
            let mut gilrs = match Gilrs::new() {
                Ok(g) => g,
                Err(e) => {
                    log::warn!("controller support not available: {e}");
                    return;
                }
            };
            for (_, g) in gilrs.gamepads() {
                log::info!("controller: {}", g.name());
            }
            // Held direction (from the D-pad or the stick) and when it repeats next.
            let mut held: Option<(&'static str, Instant)> = None;
            let mut stick: Option<&'static str> = None;
            let focused = |app: &AppHandle| app.get_webview_window("main").and_then(|w| w.is_focused().ok()).unwrap_or(false);
            let emit = |app: &AppHandle, b: &str| {
                if focused(app) {
                    let _ = app.emit("gamepad", b);
                }
            };
            loop {
                while let Some(ev) = gilrs.next_event() {
                    match ev.event {
                        EventType::ButtonPressed(b, _) => {
                            if let Some(name) = button_name(b) {
                                emit(&app, name);
                                if matches!(name, "up" | "down" | "left" | "right") {
                                    held = Some((name, Instant::now() + REPEAT_FIRST));
                                }
                            }
                        }
                        EventType::ButtonReleased(b, _) => {
                            if held.is_some_and(|(h, _)| Some(h) == button_name(b)) {
                                held = None;
                            }
                        }
                        EventType::AxisChanged(Axis::LeftStickX | Axis::LeftStickY, _, _) => {
                            let g = gilrs.gamepad(ev.id);
                            let x = g.value(Axis::LeftStickX);
                            let y = g.value(Axis::LeftStickY);
                            let dir = if x.abs() < STICK && y.abs() < STICK {
                                None
                            } else if x.abs() > y.abs() {
                                Some(if x > 0.0 { "right" } else { "left" })
                            } else {
                                Some(if y > 0.0 { "up" } else { "down" })
                            };
                            if dir != stick {
                                stick = dir;
                                match dir {
                                    Some(d) => {
                                        emit(&app, d);
                                        held = Some((d, Instant::now() + REPEAT_FIRST));
                                    }
                                    None => held = None,
                                }
                            }
                        }
                        EventType::Connected => log::info!("controller connected: {}", gilrs.gamepad(ev.id).name()),
                        _ => {}
                    }
                }
                if let Some((d, at)) = held
                    && Instant::now() >= at
                {
                    emit(&app, d);
                    held = Some((d, Instant::now() + REPEAT_NEXT));
                }
                std::thread::sleep(Duration::from_millis(16));
            }
        })
        .ok();
}
