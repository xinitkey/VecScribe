//! The plotter and its ports looked at away from the window. The window hears only of what has changed: each word it is
//! told builds it and draws it again, and most of the time there is nothing new.

use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::time::Duration;

use iced::Subscription;
use iced::futures::Stream;
use iced::futures::stream::unfold;
use vecscribe_device::plotter::Plotter;
use vecscribe_device::ports::PortInfo;

/// A port may have come or gone after this time.
const PORTS_EVERY: Duration = Duration::from_secs(2);

/// How the plotter is looked at.
#[derive(Clone)]
struct Watched {
    plotter: Arc<Plotter>,
    every: Duration,
    always: bool,
}

impl Hash for Watched {
    fn hash<H: Hasher>(&self, state: &mut H) {
        // a window has one plotter
        (self.every, self.always).hash(state);
    }
}

/// Says when the state of the plotter is another one, looking at it every so often; `always` each time it looks.
pub fn plotter(plotter: &Arc<Plotter>, every: Duration, always: bool) -> Subscription<()> {
    Subscription::run_with(Watched { plotter: Arc::clone(plotter), every, always }, states)
}

fn states(watched: &Watched) -> impl Stream<Item = ()> + use<> {
    unfold((watched.clone(), None), async |(watched, mut seen)| {
        loop {
            smol::Timer::after(watched.every).await;
            let now = Some(watched.plotter.status());
            if watched.always || now != seen {
                return Some(((), (watched, now)));
            }
            seen = now;
        }
    })
}

/// The list of the ports when it is another one.
pub fn ports(plotter: &Arc<Plotter>) -> Subscription<Vec<PortInfo>> {
    Subscription::run_with(Watched { plotter: Arc::clone(plotter), every: PORTS_EVERY, always: false }, lists)
}

fn lists(watched: &Watched) -> impl Stream<Item = Vec<PortInfo>> + use<> {
    unfold((watched.clone(), None), async |(watched, mut seen)| {
        loop {
            smol::Timer::after(watched.every).await;
            let plotter = Arc::clone(&watched.plotter);
            let now = Some(smol::unblock(move || plotter.ports()).await);
            if now != seen {
                return now.clone().map(|list| (list, (watched, now)));
            }
            seen = now;
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::futures::{FutureExt, StreamExt, select_biased};
    use std::pin::pin;
    use vecscribe_machine::profile::ProfileStore;

    /// Whether the stream says something within this time, ms.
    fn says<T>(stream: &mut (impl Stream<Item = T> + Unpin), within: u64) -> bool {
        smol::block_on(async {
            select_biased! {
                said = stream.next().fuse() => said.is_some(),
                _ = FutureExt::fuse(smol::Timer::after(Duration::from_millis(within))) => false,
            }
        })
    }

    #[test]
    fn the_window_hears_of_what_has_changed_and_of_nothing_else() {
        let home = std::env::temp_dir().join(format!("vecscribe-watch-{}", std::process::id()));
        let plotter = Arc::new(Plotter::new(Arc::new(ProfileStore::new(home.join("profile.json")))));
        let watched = |always| Watched { plotter: Arc::clone(&plotter), every: Duration::from_millis(10), always };
        let (mut states, mut each) = (pin!(states(&watched(false))), pin!(states(&watched(true))));
        assert!(says(&mut states, 2000), "what it is at first");
        assert!(!says(&mut states, 200), "nothing has changed");
        assert!((0..3).all(|_| says(&mut each, 2000)), "the wizard is told each time");
        plotter.connect("demo", 115_200, true).expect("the simulated plotter");
        assert!(says(&mut states, 2000), "connected");
        while says(&mut states, 1500) {} // until the board has told of itself
        plotter.disconnect().expect("disconnected");
        assert!(says(&mut states, 2000), "disconnected");
        let _ = std::fs::remove_dir_all(home);
    }
}
