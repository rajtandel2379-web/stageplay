#![windows_subsystem = "windows"]
mod catalog;
mod test_media;
mod ui;
mod update;
mod vlc;
fn main() {
    if std::env::args().any(|a| a == "--check-at-boot") {
        update::boot_check();
        return;
    }
    if std::env::args().any(|a| a == "--self-test") {
        let result = ui::self_test();
        let _ = std::fs::write("stageplay-self-test.txt", &result);
        return;
    }
    if let Err(e) = ui::run() {
        ui::error(&e);
    }
}
