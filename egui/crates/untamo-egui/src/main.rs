fn main() -> eframe::Result {
    if std::env::args().skip(1).any(|arg| arg == "--test-session") {
        if let Err(error) = untamo_egui::app::launch_test_session() {
            eprintln!("untamo: {error}");
            std::process::exit(1);
        }
        return Ok(());
    }
    untamo_egui::app::run_desktop()
}
