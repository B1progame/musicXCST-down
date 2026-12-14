#![cfg_attr(not(test), windows_subsystem = "windows")]
#![allow(deprecated)]

mod app;
mod browser;
mod engine;
mod extra;
mod fx;
mod pages;
mod settings;
mod tools;
mod update;

fn window_icon() -> egui_icon::Icon {
    egui_icon::load()
}

mod egui_icon {
    pub type Icon = eframe::egui::IconData;

    /// The app icon, decoded from the bundled .ico.
    pub fn load() -> Icon {
        let bytes = include_bytes!("../assets/icon.ico");
        match image::load_from_memory(bytes) {
            Ok(img) => {
                let rgba = img.to_rgba8();
                Icon { width: rgba.width(), height: rgba.height(), rgba: rgba.into_raw() }
            }
            Err(_) => Icon::default(),
        }
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1240.0, 860.0])
            .with_min_inner_size([940.0, 620.0])
            .with_title("MusicXCST Downloader")
            .with_icon(window_icon()),
        ..Default::default()
    };
    eframe::run_native("MusicXCST Downloader", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}
