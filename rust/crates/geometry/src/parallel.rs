//! Work shared by the processors.

use std::sync::atomic::{AtomicUsize, Ordering};

/// `work` of 0 to `n`, shared by all the processors there are; the answers in their order. Each thread takes the next
/// number when it is done with its last one, so that a few long ones do not hold up the rest.
///
/// # Panics
///
/// When `work` panics.
pub fn in_parallel<T: Send>(n: usize, work: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let workers = std::thread::available_parallelism().map_or(1, std::num::NonZero::get).min(n);
    if workers <= 1 {
        return (0..n).map(work).collect();
    }
    let next = AtomicUsize::new(0);
    let mut done: Vec<(usize, T)> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        if i >= n {
                            return mine;
                        }
                        mine.push((i, work(i)));
                    }
                })
            })
            .collect();
        workers.into_iter().flat_map(|w| w.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))).collect()
    });
    done.sort_by_key(|(i, _)| *i);
    done.into_iter().map(|(_, t)| t).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answers_come_in_order_whoever_made_them() {
        for n in [0, 1, 2, 7, 500] {
            let slow_first = |i: usize| {
                if i.is_multiple_of(5) {
                    std::thread::sleep(std::time::Duration::from_micros(200));
                }
                i * i
            };
            assert_eq!(in_parallel(n, slow_first), (0..n).map(|i| i * i).collect::<Vec<_>>());
        }
    }

    #[test]
    #[should_panic(expected = "the seventh")]
    fn a_panic_is_passed_on() {
        in_parallel(20, |i| assert!(i != 7, "the seventh"));
    }
}
