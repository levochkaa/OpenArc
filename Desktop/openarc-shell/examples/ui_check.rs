//! `script/ui_journeys.py --windowless` runs this; see `openarc_shell::ui_check`. An example and not a test: AppKit
//! wants the main thread.
fn main() -> std::process::ExitCode {
    openarc_shell::ui_check::main()
}
