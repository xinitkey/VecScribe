//! `vecscribe-cli`: the command line of VecScribe in a console of its own (on Windows the window's program has none).

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(vecscribe_cli::run(&args));
}
