use eframe::egui;
use groovebox::audio::device::start_audio;
use groovebox::ui::GrooveboxApp;

fn main() {
    let audio = match start_audio() {
        Ok(audio) => audio,
        Err(err) => {
            eprintln!("Groovebox couldn't start audio: {err:#}");
            std::process::exit(1);
        }
    };
    let info = audio.info();
    eprintln!("audio: {} Hz, buffer {:?} frames", info.sample_rate, info.buffer_frames);

    let mut viewport = egui::ViewportBuilder::default().with_inner_size([1200.0, 760.0]).with_title("Groovebox");
    if std::env::var_os("GROOVEBOX_SNAPSHOT").is_some() {
        // A snapshot run must not take keyboard focus from whatever the person is doing.
        viewport = viewport.with_active(false);
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    let result = eframe::run_native("Groovebox", options, Box::new(|cc| Ok(Box::new(GrooveboxApp::new(cc, audio)))));
    if let Err(err) = result {
        eprintln!("Groovebox window error: {err}");
        std::process::exit(1);
    }
}
