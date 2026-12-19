//! The codewords that mend a damaged code (Reed and Solomon).

use super::code::Level;

/// Per version: codewords of correction in a block.
const CORRECTION: [[u8; 40]; 4] = [
    [
        7, 10, 15, 20, 26, 18, 20, 24, 30, 18, 20, 24, 26, 30, 22, 24, 28, 30, 28, 28, 28, 28, 30, 30, 26, 28, 30, 30, 30, 30,
        30, 30, 30, 30, 30, 30, 30, 30, 30, 30,
    ],
    [
        10, 16, 26, 18, 24, 16, 18, 22, 22, 26, 30, 22, 22, 24, 24, 28, 28, 26, 26, 26, 26, 28, 28, 28, 28, 28, 28, 28, 28, 28,
        28, 28, 28, 28, 28, 28, 28, 28, 28, 28,
    ],
    [
        13, 22, 18, 26, 18, 24, 18, 22, 20, 24, 28, 26, 24, 20, 30, 24, 28, 28, 26, 30, 28, 30, 30, 30, 30, 28, 30, 30, 30, 30,
        30, 30, 30, 30, 30, 30, 30, 30, 30, 30,
    ],
    [
        17, 28, 22, 16, 22, 28, 26, 26, 24, 28, 24, 28, 22, 24, 24, 30, 28, 28, 26, 28, 30, 24, 30, 30, 30, 30, 30, 30, 30, 30,
        30, 30, 30, 30, 30, 30, 30, 30, 30, 30,
    ],
];

/// Per version: the number of blocks.
const BLOCKS: [[u8; 40]; 4] = [
    [
        1, 1, 1, 1, 1, 2, 2, 2, 2, 4, 4, 4, 4, 4, 6, 6, 6, 6, 7, 8, 8, 9, 9, 10, 12, 12, 12, 13, 14, 15, 16, 17, 18, 19, 19, 20,
        21, 22, 24, 25,
    ],
    [
        1, 1, 1, 2, 2, 4, 4, 4, 5, 5, 5, 8, 9, 9, 10, 10, 11, 13, 14, 16, 17, 17, 18, 20, 21, 23, 25, 26, 28, 29, 31, 33, 35, 37,
        38, 40, 43, 45, 47, 49,
    ],
    [
        1, 1, 2, 2, 4, 4, 6, 6, 8, 8, 8, 10, 12, 16, 12, 17, 16, 18, 21, 20, 23, 23, 25, 27, 29, 34, 34, 35, 38, 40, 43, 45, 48,
        51, 53, 56, 59, 62, 65, 68,
    ],
    [
        1, 1, 2, 4, 4, 4, 5, 6, 8, 8, 11, 11, 16, 16, 18, 16, 19, 21, 25, 25, 25, 34, 30, 32, 35, 37, 40, 42, 45, 48, 51, 54, 57,
        60, 63, 66, 70, 74, 77, 81,
    ],
];

/// The powers of 2 modulo x^8 + x^4 + x^3 + x^2 + 1, twice, so that two logarithms can be added.
const POWER: [u8; 512] = FIELD.0;
const LOG: [u8; 256] = FIELD.1;
const FIELD: ([u8; 512], [u8; 256]) = field();

const fn field() -> ([u8; 512], [u8; 256]) {
    let (mut power, mut log) = ([0; 512], [0; 256]);
    let mut value: u16 = 1;
    let mut i = 0;
    while i < 255 {
        power[i] = value as u8;
        power[i + 255] = value as u8;
        log[value as usize] = i as u8;
        value <<= 1;
        if value > 0xff {
            value ^= 0x11d;
        }
        i += 1;
    }
    (power, log)
}

fn times(a: u8, b: u8) -> u8 {
    if a == 0 || b == 0 {
        return 0;
    }
    POWER[usize::from(LOG[usize::from(a)]) + usize::from(LOG[usize::from(b)])]
}

fn of_version(table: &[[u8; 40]; 4], version: usize, level: Level) -> usize {
    let row = match level {
        Level::L => 0,
        Level::M => 1,
        Level::Q => 2,
        Level::H => 3,
    };
    usize::from(table[row][version - 1])
}

/// Modules that carry data and their correction.
fn raw_modules(version: usize) -> usize {
    let all = (16 * version + 128) * version + 64;
    if version == 1 {
        return all;
    }
    let marks = version / 7 + 2;
    all + 55 - (25 * marks - 10) * marks - if version > 6 { 36 } else { 0 }
}

/// Codewords of data.
pub(super) fn capacity(version: usize, level: Level) -> usize {
    raw_modules(version) / 8 - of_version(&CORRECTION, version, level) * of_version(&BLOCKS, version, level)
}

/// (x - 1)(x - 2)(x - 4)... without its highest term, highest first.
fn divisor(degree: usize) -> Vec<u8> {
    let mut out = vec![0; degree - 1];
    out.push(1);
    for root in &POWER[..degree] {
        for j in 0..degree {
            out[j] = times(out[j], *root) ^ out.get(j + 1).copied().unwrap_or(0);
        }
    }
    out
}

fn remainder(data: &[u8], divisor: &[u8]) -> Vec<u8> {
    let mut out = vec![0; divisor.len()];
    for byte in data {
        let factor = byte ^ out[0];
        out.rotate_left(1);
        if let Some(last) = out.last_mut() {
            *last = 0;
        }
        for (rest, &term) in out.iter_mut().zip(divisor) {
            *rest ^= times(factor, term);
        }
    }
    out
}

/// The codewords of all blocks, interleaved.
pub(super) fn with_correction(words: &[u8], version: usize, level: Level) -> Vec<u8> {
    let (blocks, degree) = (of_version(&BLOCKS, version, level), of_version(&CORRECTION, version, level));
    let raw = raw_modules(version) / 8;
    let (short, few) = (raw / blocks - degree, blocks - raw % blocks);
    let divisor = divisor(degree);
    let mut data = Vec::with_capacity(blocks);
    let mut rest = words;
    for i in 0..blocks {
        let (block, others) = rest.split_at(if i < few { short } else { short + 1 });
        data.push(block);
        rest = others;
    }
    let corrections: Vec<_> = data.iter().map(|block| remainder(block, &divisor)).collect();
    let mut out = Vec::with_capacity(raw);
    for i in 0..=short {
        out.extend(data.iter().filter_map(|block| block.get(i)));
    }
    for i in 0..degree {
        out.extend(corrections.iter().filter_map(|block| block.get(i)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capacities_of_the_standard() {
        for (level, most) in Level::ALL.into_iter().zip([2956, 2334, 1666, 1276]) {
            assert_eq!(capacity(40, level), most);
        }
        for (level, most) in Level::ALL.into_iter().zip([19, 16, 13, 9]) {
            assert_eq!(capacity(1, level), most);
        }
        for version in 2..=40 {
            assert!(Level::ALL.iter().all(|&level| capacity(version, level) > capacity(version - 1, level)), "{version}");
        }
    }

    #[test]
    fn the_example_of_the_standard() {
        let words = [0x10, 0x20, 0x0c, 0x56, 0x61, 0x80, 0xec, 0x11, 0xec, 0x11, 0xec, 0x11, 0xec, 0x11, 0xec, 0x11];
        let found = with_correction(&words, 1, Level::M);
        assert_eq!(found[16..], [0xa5, 0x24, 0xd4, 0xc1, 0xed, 0x36, 0xc7, 0x87, 0x2c, 0x55]);
    }

    #[test]
    fn every_block_is_divisible() {
        for version in [2, 5, 15, 40] {
            for level in Level::ALL {
                let words: Vec<u8> =
                    (0..capacity(version, level)).map(|i| u8::try_from(i * 7 % 251).expect("below 251")).collect();
                let all = with_correction(&words, version, level);
                assert_eq!(all.len(), raw_modules(version) / 8);
                let blocks = of_version(&BLOCKS, version, level);
                let degree = of_version(&CORRECTION, version, level);
                let long = all.len() - blocks * degree;
                // the first block is a short one: its words stand at every blocks-th place of the data and of the correction
                let short = all.len() / blocks - degree;
                let block = (0..short).map(|i| all[i * blocks]).chain((0..degree).map(|i| all[long + i * blocks]));
                let block: Vec<u8> = block.collect();
                for root in &POWER[..degree] {
                    assert_eq!(block.iter().fold(0, |value, word| times(value, *root) ^ word), 0, "{version} {level}");
                }
            }
        }
    }
}
