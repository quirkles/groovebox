// A release build on Windows opens no console window behind the app.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use groovebox::audio::device::start_audio;
use groovebox::ui::{GrooveboxApp, native_options};

/// Reports a startup failure and quits. A double-clicked app has no terminal, so the message
/// goes in a message box as well as to stderr.
fn fail(message: String) -> ! {
    eprintln!("{message}");
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("Groovebox")
        .set_description(message)
        .set_buttons(rfd::MessageButtons::Ok)
        .show();
    std::process::exit(1);
}

fn main() {
    let audio = start_audio().unwrap_or_else(|err| {
        fail(format!(
            "Groovebox couldn't start audio: {err:#}\n\nCheck that speakers or headphones are connected, then open it again."
        ))
    });
    let info = audio.info();
    eprintln!("audio: {} Hz, buffer {:?} frames", info.sample_rate, info.buffer_frames);

    let options = native_options(std::env::var_os("GROOVEBOX_SNAPSHOT").is_some());
    let result = eframe::run_native("Groovebox", options, Box::new(|cc| Ok(Box::new(GrooveboxApp::new(cc, audio)))));
    if let Err(err) = result {
        fail(format!("Groovebox couldn't open its window: {err}"));
    }
}
