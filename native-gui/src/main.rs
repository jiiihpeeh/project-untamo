fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(not(target_os = "android"))]
    if args.iter().any(|arg| arg == "--clock-test") {
        return untamo_egui::clock_preview::run();
    }
    if args.iter().any(|arg| arg == "--test-session") {
        if let Err(error) = untamo_egui::app::launch_test_session() {
            eprintln!("untamo: {error}");
            std::process::exit(1);
        }
        return Ok(());
    }
    if args.iter().any(|arg| arg == "--scheduler") {
        if let Err(error) = untamo_egui::scheduler::run() {
            eprintln!("untamo scheduler: {error}");
            std::process::exit(1);
        }
        return Ok(());
    }
    untamo_egui::app::run_desktop()
}
