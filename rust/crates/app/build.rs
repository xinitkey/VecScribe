//! The icon, the version and the manifest of the Windows program; and that statistics have all they need, or are off.

fn main() {
    vecscribe_resources::describe_programs(
        include_bytes!("../../packaging/vecscribe.ico"),
        "Hand-written notes on a pen plotter",
        "VecScribe.exe",
    );
    // `packaging/legal/README.md` tells of them
    let set = |name: &str| {
        println!("cargo::rerun-if-env-changed={name}");
        std::env::var(name).ok().filter(|value| !value.is_empty())
    };
    match ["URL", "OPERATOR_RU", "OPERATOR_EN"].map(|part| set(&format!("VECSCRIBE_STATS_{part}"))) {
        [None, None, None] => {}
        [Some(url), Some(_), Some(_)] => assert!(url.starts_with("https://"), "VECSCRIBE_STATS_URL must be https: {url}"),
        _ => panic!("VECSCRIBE_STATS_URL, _OPERATOR_RU and _OPERATOR_EN come together: the policy names who gets the data"),
    }
}
