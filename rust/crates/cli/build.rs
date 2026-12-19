//! The icon, the version and the manifest of the Windows program.

fn main() {
    vecscribe_resources::describe_programs(
        include_bytes!("../../packaging/vecscribe.ico"),
        "VecScribe command line",
        "VecScribe-cli.exe",
    );
}
