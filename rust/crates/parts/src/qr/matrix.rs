//! Where the codewords stand, and which of the masks makes the code easiest to read.

use super::code::{Code, Level};

/// What a reader looks for: a finder pattern with a light margin on one side.
const FINDER: [bool; 11] = [true, false, true, true, true, false, true, false, false, false, false];
/// Where the timing patterns are.
const TIMING: usize = 6;

/// The finished code.
pub(super) fn drawn(words: &[u8], version: usize, level: Level) -> Code {
    let mut grid = Grid::new(version);
    grid.draw_patterns(version);
    grid.draw_words(words);
    let mut best: Option<(usize, Code)> = None;
    for (number, mask) in (0_u32..).zip(MASKS) {
        let code = grid.masked(mask, checked(format_bits(level) << 3 | number, 10, 0x537) ^ 0x5412);
        let worse = penalty(&code);
        if best.as_ref().is_none_or(|(least, _)| worse < *least) {
            best = Some((worse, code));
        }
    }
    best.map_or_else(|| Code { size: grid.size, dark: grid.dark }, |(_, code)| code)
}

/// The modules, and which of them are no data.
struct Grid {
    size: usize,
    dark: Vec<bool>,
    fixed: Vec<bool>,
}

impl Grid {
    fn new(version: usize) -> Self {
        let size = 17 + 4 * version;
        Self { size, dark: vec![false; size * size], fixed: vec![false; size * size] }
    }

    fn fix(&mut self, x: usize, y: usize, dark: bool) {
        let at = y * self.size + x;
        self.dark[at] = dark;
        self.fixed[at] = true;
    }

    fn draw_patterns(&mut self, version: usize) {
        let size = self.size;
        for i in 0..size {
            self.fix(i, TIMING, i % 2 == 0);
            self.fix(TIMING, i, i % 2 == 0);
        }
        for (x, y) in [(3, 3), (size - 4, 3), (3, size - 4)] {
            self.draw_square(x, y, 4, &[0, 1, 3]);
        }
        let marks = alignment(version);
        for &y in &marks {
            for &x in &marks {
                if ![(TIMING, TIMING), (TIMING, size - 7), (size - 7, TIMING)].contains(&(x, y)) {
                    self.draw_square(x, y, 2, &[0, 2]);
                }
            }
        }
        // the place of the format, which is written after the mask
        for i in 0..9 {
            self.fixed[i * size + 8] = true;
            self.fixed[8 * size + i] = true;
        }
        for i in size - 8..size {
            self.fixed[i * size + 8] = true;
            self.fixed[8 * size + i] = true;
        }
        if version > 6 {
            let number = checked(u32::try_from(version).unwrap_or_default(), 12, 0x1f25);
            for i in 0..18 {
                let (a, b) = (size - 11 + i % 3, i / 3);
                let dark = number >> i & 1 == 1;
                self.fix(a, b, dark);
                self.fix(b, a, dark);
            }
        }
    }

    /// Rings of dark modules around a place.
    fn draw_square(&mut self, x: usize, y: usize, reach: usize, rings: &[usize]) {
        for row in y.saturating_sub(reach)..=(y + reach).min(self.size - 1) {
            for column in x.saturating_sub(reach)..=(x + reach).min(self.size - 1) {
                let ring = row.abs_diff(y).max(column.abs_diff(x));
                self.fix(column, row, rings.contains(&ring));
            }
        }
    }

    /// Two columns at a time, up and down by turns, from the right.
    fn draw_words(&mut self, words: &[u8]) {
        let size = self.size;
        let mut bits = words.iter().flat_map(|word| (0..8).rev().map(move |i| word >> i & 1 == 1));
        let mut right = size - 1;
        while right > 0 {
            if right == TIMING {
                right -= 1;
            }
            let up = (right + 1) & 2 == 0;
            for step in 0..size {
                let y = if up { size - 1 - step } else { step };
                for x in [right, right - 1] {
                    let at = y * size + x;
                    if !self.fixed[at] {
                        self.dark[at] = bits.next().unwrap_or(false);
                    }
                }
            }
            right = right.saturating_sub(2);
        }
    }

    fn masked(&self, mask: fn(usize, usize) -> bool, format: u32) -> Code {
        let size = self.size;
        let places = (0..size).flat_map(|y| (0..size).map(move |x| (x, y)));
        let modules = places.zip(self.dark.iter().zip(&self.fixed));
        let dark = modules.map(|((x, y), (&dark, &fixed))| dark ^ (!fixed && mask(x, y))).collect();
        let mut code = Code { size, dark };
        code.write_format(format);
        code
    }
}

impl Code {
    fn write_format(&mut self, bits: u32) {
        let size = self.size;
        let mut set = |x: usize, y: usize, bit: usize| self.dark[y * size + x] = bits >> bit & 1 == 1;
        for i in 0..6 {
            set(8, i, i);
            set(i, 8, 14 - i);
        }
        set(8, 7, 6);
        set(8, 8, 7);
        set(7, 8, 8);
        for i in 0..8 {
            set(size - 1 - i, 8, i);
        }
        for i in 8..15 {
            set(8, size - 15 + i, i);
        }
        self.dark[(size - 8) * size + 8] = true;
    }
}

const MASKS: [fn(usize, usize) -> bool; 8] = [
    |x, y| (x + y) % 2 == 0,
    |_, y| y % 2 == 0,
    |x, _| x % 3 == 0,
    |x, y| (x + y) % 3 == 0,
    |x, y| (x / 3 + y / 2) % 2 == 0,
    |x, y| x * y % 2 + x * y % 3 == 0,
    |x, y| (x * y % 2 + x * y % 3) % 2 == 0,
    |x, y| ((x + y) % 2 + x * y % 3) % 2 == 0,
];

/// Where the alignment patterns are, along both sides.
fn alignment(version: usize) -> Vec<usize> {
    if version == 1 {
        return Vec::new();
    }
    let (count, size) = (version / 7 + 2, 17 + 4 * version);
    let step = if version == 32 { 26 } else { (version * 8 + count * 3 + 5) / (count * 4 - 4) * 2 };
    let others = (0..count - 1).rev().map(|i| size - 7 - i * step);
    std::iter::once(TIMING).chain(others).collect()
}

fn format_bits(level: Level) -> u32 {
    match level {
        Level::L => 1,
        Level::M => 0,
        Level::Q => 3,
        Level::H => 2,
    }
}

/// The value followed by its check bits (BCH).
fn checked(value: u32, bits: u32, polynomial: u32) -> u32 {
    let rest = (0..bits).fold(value, |rest, _| (rest << 1) ^ ((rest >> (bits - 1)) * polynomial));
    value << bits | rest
}

/// How hard the code is to read.
fn penalty(code: &Code) -> usize {
    let size = code.size;
    let rows: Vec<&[bool]> = code.rows().collect();
    let across: Vec<bool> = (0..size).flat_map(|x| rows.iter().map(move |row| row[x])).collect();
    let columns: Vec<&[bool]> = across.chunks_exact(size).collect();
    let lines = || rows.iter().chain(&columns);

    let lengths = lines().flat_map(|line| line.chunk_by(|a, b| a == b)).map(<[bool]>::len);
    let runs: usize = lengths.filter(|&length| length >= 5).map(|length| length - 2).sum();
    let mut turned = FINDER;
    turned.reverse();
    let is_finder = |part: &&[bool]| *part == FINDER || *part == turned;
    let finders = lines().flat_map(|line| line.windows(FINDER.len())).filter(is_finder).count();
    let is_square = |pair: &[&[bool]], x: usize| [pair[0][x + 1], pair[1][x], pair[1][x + 1]] == [pair[0][x]; 3];
    let squares: usize = rows.windows(2).map(|pair| (0..size - 1).filter(|&x| is_square(pair, x)).count()).sum();
    let dark = code.dark.iter().filter(|&&dark| dark).count();
    runs + 40 * finders + 3 * squares + 10 * ((20 * dark).abs_diff(10 * size * size) / (size * size))
}

#[cfg(test)]
mod tests {
    use super::super::code::{LevelChoice, encode};
    use super::*;

    #[test]
    fn check_bits_of_the_standard() {
        assert_eq!(checked(0b00101, 10, 0x537) ^ 0x5412, 0b100_0000_1100_1110);
        assert_eq!(checked(0b01000, 10, 0x537) ^ 0x5412, 0b111_0111_1100_0100);
        assert_eq!(checked(7, 12, 0x1f25), 0b00_0111_1100_1001_0100);
    }

    #[test]
    fn alignment_patterns_of_the_standard() {
        assert_eq!(alignment(1), []);
        assert_eq!(alignment(2), [6, 18]);
        assert_eq!(alignment(7), [6, 22, 38]);
        assert_eq!(alignment(32), [6, 34, 60, 86, 112, 138]);
        assert_eq!(alignment(40), [6, 30, 58, 86, 114, 142, 170]);
    }

    #[test]
    fn the_first_of_the_best_masks_is_taken() {
        // masks 3 and 5 have the least penalty, 354
        let rows = [
            "#######.##..#.#######",
            "#.....#..#..#.#.....#",
            "#.###.#.#.#.#.#.###.#",
            "#.###.#.#..#..#.###.#",
            "#.###.#.###...#.###.#",
            "#.....#.......#.....#",
            "#######.#.#.#.#######",
            ".........##..........",
            "####..#.#.#..#..###.#",
            "###.....#...#..#....#",
            "#...#.#####.#####..##",
            "##.###......##...#.#.",
            "..#####.####.#..#..#.",
            "........#....#.....#.",
            "#######..#...##.##...",
            "#.....#..######...#.#",
            "#.###.#....#..##.####",
            "#.###.#.###..#.#...#.",
            "#.###.#.####.#.#..#..",
            "#.....#.#.###.##.#..#",
            "#######.#####....##..",
        ];
        let code = encode("tie 95", LevelChoice::Exactly(Level::L)).expect("it fits");
        let found: Vec<String> = code.rows().map(|row| row.iter().map(|&dark| if dark { '#' } else { '.' }).collect()).collect();
        assert_eq!(found, rows);
    }

    #[test]
    fn what_is_hard_to_read() {
        let of = |text: &str| Code { size: 11, dark: text.repeat(11).chars().map(|c| c == '#').collect() };
        // all light: 11 rows and 11 columns of 11, 100 squares, 50 % too light
        assert_eq!(penalty(&of("...........")), 22 * 9 + 3 * 100 + 10 * 10);
        // columns of one colour, the finder in every row, squares where two modules of a row are the same
        assert_eq!(penalty(&of("#.###.#....")), 11 * 9 + 11 * 40 + 3 * 10 * 5);
        assert_eq!(penalty(&of("....#.###.#")), penalty(&of("#.###.#....")));
    }
}
