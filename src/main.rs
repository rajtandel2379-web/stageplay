#![windows_subsystem = "windows"]
mod catalog;
mod notifications;
mod test_media;
mod ui;
mod update;
mod vlc;
fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|s| s == "--notify") {
        if let (Some(title), Some(message)) = (args.get(2), args.get(3)) {
            notifications::standalone(title, message);
        }
        return;
    }
    if args.get(1).is_some_and(|s| s == "--notify-installed") {
        notifications::standalone(
            "StagePlay update installed",
            &format!("StagePlay by Raj Tandel {} is installed.", update::VERSION),
        );
        return;
    }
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
