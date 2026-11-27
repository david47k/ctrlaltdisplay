fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err((error, has_console)) = ctrlaltdisplay::run(&args, ctrlaltdisplay::Launcher::Console)
    {
        ctrlaltdisplay::report_error(&error, has_console);
        std::process::exit(1);
    }
}
