//! A QR code from bytes (ISO/IEC 18004): byte mode, error correction M,
//! the smallest version that holds them, and the mask the standard's
//! penalties pick. It is all a Wi-Fi code needs.

/// Codewords of error correction in each block, by version, at level M.
const CORRECTION: [usize; 41] = [
    0, 10, 16, 26, 18, 24, 16, 18, 22, 22, 26, 30, 22, 22, 24, 24, 28, 28, 26, 26, 26, 26, 28, 28,
    28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28,
];
/// Blocks, by version, at level M.
const BLOCKS: [usize; 41] = [
    0, 1, 1, 1, 2, 2, 4, 4, 4, 5, 5, 5, 8, 9, 9, 10, 10, 11, 13, 14, 16, 17, 17, 18, 20, 21, 23,
    25, 26, 28, 29, 31, 33, 35, 37, 38, 40, 43, 45, 47, 49,
];

/// A code: `size` modules to a side, `true` for a dark one.
#[derive(Clone, PartialEq, Eq)]
pub struct Code {
    pub size: usize,
    dark: Vec<bool>,
    /// Modules that carry a pattern, not data.
    fixed: Vec<bool>,
}

impl Code {
    /// The code for `data`; None when it is longer than any version holds.
    pub fn of(data: &[u8]) -> Option<Self> {
        let version = (1..=40).find(|&version| {
            let header = 4 + if version < 10 { 8 } else { 16 };
            header + data.len() * 8 <= capacity(version) * 8
        })?;
        let mut code = Code::blank(version);
        code.fill(&interleaved(version, &codewords(version, data)));
        let best = (0..8)
            .min_by_key(|&mask| {
                let mut masked = code.clone();
                masked.mask(mask);
                masked.penalty()
            })
            .unwrap_or(0);
        code.mask(best);
        Some(code)
    }

    pub fn dark(&self, x: usize, y: usize) -> bool {
        self.dark[y * self.size + x]
    }

    fn fix(&mut self, x: usize, y: usize, dark: bool) {
        self.dark[y * self.size + x] = dark;
        self.fixed[y * self.size + x] = true;
    }

    /// A version's patterns, with no data yet.
    fn blank(version: usize) -> Self {
        let size = version * 4 + 17;
        let mut code = Code {
            size,
            dark: vec![false; size * size],
            fixed: vec![false; size * size],
        };
        for at in 0..size {
            code.fix(6, at, at % 2 == 0);
            code.fix(at, 6, at % 2 == 0);
        }
        // The three finders with the light line around each.
        for (left, top) in [(0, 0), (size - 7, 0), (0, size - 7)] {
            for y in top.saturating_sub(1)..(top + 8).min(size) {
                for x in left.saturating_sub(1)..(left + 8).min(size) {
                    let away = (x + 4).abs_diff(left + 7).max((y + 4).abs_diff(top + 7));
                    code.fix(x, y, away != 2 && away != 4);
                }
            }
        }
        let aligned = alignments(version);
        let last = aligned.len().saturating_sub(1);
        for (row, &y) in aligned.iter().enumerate() {
            for (column, &x) in aligned.iter().enumerate() {
                // Not where the finders are.
                if matches!((row, column), (0, 0))
                    || (row, column) == (0, last)
                    || (row, column) == (last, 0)
                {
                    continue;
                }
                for (down, right) in (0..5).flat_map(|down| (0..5).map(move |right| (down, right)))
                {
                    let away = usize::abs_diff(down, 2).max(usize::abs_diff(right, 2));
                    code.fix(x + right - 2, y + down - 2, away != 1);
                }
            }
        }
        if version >= 7 {
            let bits = version_bits(version);
            for at in 0..18 {
                let dark = bits >> at & 1 == 1;
                let (long, short) = (size - 11 + at % 3, at / 3);
                code.fix(long, short, dark);
                code.fix(short, long, dark);
            }
        }
        // Keeps the format's place free; `mask` writes it.
        code.format(0);
        code
    }

    /// Writes level M and `mask` beside the finders, twice.
    fn format(&mut self, mask: usize) {
        let bits = format_bits(mask);
        let dark = |at: usize| bits >> at & 1 == 1;
        let size = self.size;
        for at in 0..15 {
            // Down column 8, then along row 8, around the first finder.
            let (x, y) = match at {
                0..=5 => (8, at),
                6 | 7 => (8, at + 1),
                8 => (7, 8),
                _ => (14 - at, 8),
            };
            self.fix(x, y, dark(at));
            // Along row 8 to the right edge, and down column 8 to the lower.
            let (x, y) = if at < 8 {
                (size - 1 - at, 8)
            } else {
                (8, size - 15 + at)
            };
            self.fix(x, y, dark(at));
        }
        self.fix(8, size - 8, true);
    }

    /// Lays the codewords' bits in columns of two, up and down from the
    /// lower right.
    fn fill(&mut self, words: &[u8]) {
        let mut bits = words
            .iter()
            .flat_map(|word| (0..8).rev().map(move |bit| word >> bit & 1 == 1));
        let mut up = true;
        let mut right = self.size - 1;
        while right >= 1 {
            // Column 6 is the timing pattern's.
            if right == 6 {
                right = 5;
            }
            for step in 0..self.size {
                let y = if up { self.size - 1 - step } else { step };
                for x in [right, right - 1] {
                    if !self.fixed[y * self.size + x] {
                        // What is left over stays light.
                        self.dark[y * self.size + x] = bits.next().unwrap_or(false);
                    }
                }
            }
            up = !up;
            if right < 2 {
                break;
            }
            right -= 2;
        }
    }

    fn mask(&mut self, mask: usize) {
        for y in 0..self.size {
            for x in 0..self.size {
                let flips = match mask {
                    0 => (x + y) % 2 == 0,
                    1 => y % 2 == 0,
                    2 => x % 3 == 0,
                    3 => (x + y) % 3 == 0,
                    4 => (x / 3 + y / 2) % 2 == 0,
                    5 => x * y % 2 + x * y % 3 == 0,
                    6 => (x * y % 2 + x * y % 3) % 2 == 0,
                    _ => ((x + y) % 2 + x * y % 3) % 2 == 0,
                };
                let at = y * self.size + x;
                if flips && !self.fixed[at] {
                    self.dark[at] = !self.dark[at];
                }
            }
        }
        self.format(mask);
    }

    /// How hard the code is to read, by the standard's four rules.
    fn penalty(&self) -> usize {
        let size = self.size;
        let mut penalty = 0;
        for line in 0..size {
            for across in [true, false] {
                let at = |ix: usize| {
                    if across {
                        self.dark(ix, line)
                    } else {
                        self.dark(line, ix)
                    }
                };
                // Five and more of one colour in a row.
                let mut run = 1;
                for ix in 1..=size {
                    if ix < size && at(ix) == at(ix - 1) {
                        run += 1;
                        continue;
                    }
                    if run >= 5 {
                        penalty += run - 2;
                    }
                    run = 1;
                }
                // What looks like a finder, with four light modules on
                // either side.
                const FINDER: [bool; 7] = [true, false, true, true, true, false, true];
                for start in 0..=size - 7 {
                    if (0..7).any(|ix| at(start + ix) != FINDER[ix]) {
                        continue;
                    }
                    let light = |from: isize| {
                        (from..from + 4)
                            .all(|ix| usize::try_from(ix).map_or(true, |ix| ix >= size || !at(ix)))
                    };
                    let start = start as isize;
                    if light(start - 4) || light(start + 7) {
                        penalty += 40;
                    }
                }
            }
        }
        for y in 1..size {
            for x in 1..size {
                let dark = self.dark(x, y);
                if dark == self.dark(x - 1, y)
                    && dark == self.dark(x, y - 1)
                    && dark == self.dark(x - 1, y - 1)
                {
                    penalty += 3;
                }
            }
        }
        let dark = self.dark.iter().filter(|dark| **dark).count();
        let off = (dark * 20).abs_diff(size * size * 10);
        penalty + off / (size * size) * 10
    }
}

/// Codewords a version holds for data at level M.
fn capacity(version: usize) -> usize {
    raw(version) - CORRECTION[version] * BLOCKS[version]
}

/// Codewords a version holds in all.
fn raw(version: usize) -> usize {
    let mut modules = (16 * version + 128) * version + 64;
    if version >= 2 {
        let aligned = version / 7 + 2;
        modules -= (25 * aligned - 10) * aligned - 55;
        if version >= 7 {
            modules -= 36;
        }
    }
    modules / 8
}

/// The centres of a version's alignment patterns, on both axes.
fn alignments(version: usize) -> Vec<usize> {
    if version == 1 {
        return Vec::new();
    }
    let count = version / 7 + 2;
    let step = (version * 8 + count * 3 + 5) / (count * 4 - 4) * 2;
    let end = version * 4 + 10;
    let mut centres: Vec<usize> = (0..count - 1).map(|ix| end - ix * step).collect();
    centres.push(6);
    centres.reverse();
    centres
}

/// `data` as the version's data codewords: its mode and length before it,
/// and padding after.
fn codewords(version: usize, data: &[u8]) -> Vec<u8> {
    let mut bits: Vec<bool> = Vec::new();
    let mut push = |value: usize, count: usize| {
        bits.extend((0..count).rev().map(|bit| value >> bit & 1 == 1));
    };
    push(0b0100, 4);
    push(data.len(), if version < 10 { 8 } else { 16 });
    for byte in data {
        push(usize::from(*byte), 8);
    }
    let capacity = capacity(version);
    let end = (bits.len() + 4).min(capacity * 8).next_multiple_of(8);
    bits.resize(end, false);
    let mut words: Vec<u8> = bits
        .chunks(8)
        .map(|byte| byte.iter().fold(0, |word, bit| word << 1 | u8::from(*bit)))
        .collect();
    let padding = [0xEC, 0x11].into_iter().cycle();
    words.extend(padding.take(capacity - words.len()));
    words
}

/// The data codewords in their blocks with each one's correction, taken in
/// turns from all of them.
fn interleaved(version: usize, data: &[u8]) -> Vec<u8> {
    let (count, correction) = (BLOCKS[version], CORRECTION[version]);
    let whole = raw(version);
    // The first blocks are one codeword shorter where it does not come out
    // even.
    let short = count - whole % count;
    let length = whole / count - correction;
    let divisor = divisor(correction);
    let mut blocks: Vec<(&[u8], Vec<u8>)> = Vec::new();
    let mut rest = data;
    for ix in 0..count {
        let (block, after) = rest.split_at(length + usize::from(ix >= short));
        rest = after;
        blocks.push((block, remainder(block, &divisor)));
    }
    let mut words = Vec::with_capacity(whole);
    for ix in 0..=length {
        words.extend(blocks.iter().filter_map(|(data, _)| data.get(ix)));
    }
    for ix in 0..correction {
        words.extend(blocks.iter().map(|(_, correction)| correction[ix]));
    }
    words
}

/// The product of two bytes in the field the correction works in.
fn times(a: u8, b: u8) -> u8 {
    let mut product: u16 = 0;
    for bit in (0..8).rev() {
        product = (product << 1) ^ ((product >> 7) * 0x11D);
        product ^= u16::from(b >> bit & 1) * u16::from(a);
    }
    product as u8
}

/// The polynomial `degree` codewords of correction are left over from.
fn divisor(degree: usize) -> Vec<u8> {
    let mut terms = vec![0; degree];
    terms[degree - 1] = 1;
    let mut root = 1;
    for _ in 0..degree {
        for ix in 0..degree {
            terms[ix] = times(terms[ix], root);
            if ix + 1 < degree {
                terms[ix] ^= terms[ix + 1];
            }
        }
        root = times(root, 2);
    }
    terms
}

fn remainder(data: &[u8], divisor: &[u8]) -> Vec<u8> {
    let mut left = std::collections::VecDeque::from(vec![0; divisor.len()]);
    for byte in data {
        let factor = byte ^ left.pop_front().unwrap_or(0);
        left.push_back(0);
        for (each, term) in left.iter_mut().zip(divisor) {
            *each ^= times(*term, factor);
        }
    }
    left.into()
}

/// Level M with `mask`, as 15 bits that correct themselves.
fn format_bits(mask: usize) -> usize {
    let mut left = mask;
    for _ in 0..10 {
        left = (left << 1) ^ ((left >> 9) * 0x537);
    }
    ((mask << 10) | left) ^ 0x5412
}

fn version_bits(version: usize) -> usize {
    let mut left = version;
    for _ in 0..12 {
        left = (left << 1) ^ ((left >> 11) * 0x1F25);
    }
    (version << 12) | left
}

/// What a phone's camera takes for a Wi-Fi network: joining it needs no
/// typing. `password` is None for an open one. WPA3 reads WPA too.
pub fn wifi(ssid: &[u8], password: Option<&str>, hidden: bool) -> Vec<u8> {
    let mut text = Vec::from(match password {
        Some(_) => b"WIFI:T:WPA;S:" as &[u8],
        None => b"WIFI:T:nopass;S:",
    });
    escaped(ssid, &mut text);
    if let Some(password) = password {
        text.extend(b";P:");
        escaped(password.as_bytes(), &mut text);
    }
    if hidden {
        text.extend(b";H:true");
    }
    text.extend(b";;");
    text
}

/// Signs that end or part the fields take a backslash.
fn escaped(value: &[u8], text: &mut Vec<u8>) {
    for byte in value {
        if br#"\;,":"#.contains(byte) {
            text.push(b'\\');
        }
        text.push(*byte);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_hold_what_the_standard_says() {
        // Bytes at level M, from the standard's table 7.
        for (version, bytes) in [(1, 14), (2, 26), (7, 122), (9, 180), (10, 213), (40, 2331)] {
            assert_eq!(Code::of(&vec![b'a'; bytes]).unwrap().size, version * 4 + 17);
            let next = Code::of(&vec![b'a'; bytes + 1]).map(|code| code.size);
            assert_eq!(next, (version < 40).then_some(version * 4 + 21));
        }
    }

    #[test]
    fn patterns_are_where_the_standard_has_them() {
        assert_eq!(alignments(1), Vec::<usize>::new());
        assert_eq!(alignments(2), [6, 18]);
        assert_eq!(alignments(7), [6, 22, 38]);
        assert_eq!(alignments(32), [6, 34, 60, 86, 112, 138]);
        assert_eq!(alignments(40), [6, 30, 58, 86, 114, 142, 170]);
        // Level M, masks 0 and 7, and version 7, from the standard's
        // annexes C and D.
        assert_eq!(format_bits(0), 0b101010000010010);
        assert_eq!(format_bits(7), 0b100101010100000);
        assert_eq!(version_bits(7), 0b000111110010010100);
    }

    #[test]
    fn correction_is_the_standards_example() {
        // "01234567" in version 1-M, annex I.
        let data = [
            0x10, 0x20, 0x0C, 0x56, 0x61, 0x80, 0xEC, 0x11, 0xEC, 0x11, 0xEC, 0x11, 0xEC, 0x11,
            0xEC, 0x11,
        ];
        assert_eq!(
            remainder(&data, &divisor(10)),
            [0xA5, 0x24, 0xD4, 0xC1, 0xED, 0x36, 0xC7, 0x87, 0x2C, 0x55]
        );
    }

    #[test]
    fn a_networks_name_and_password_are_escaped() {
        assert_eq!(
            wifi("Café; 5".as_bytes(), Some(r#"a\b:c,"d"#), false),
            r#"WIFI:T:WPA;S:Café\; 5;P:a\\b\:c\,\"d;;"#.as_bytes()
        );
        assert_eq!(wifi(b"Gast", None, true), b"WIFI:T:nopass;S:Gast;H:true;;");
    }

    /// Prints the code for each line of `$QR_TEXTS` as rows of 0 and 1, for
    /// a reader to check: `cargo test -- --ignored --nocapture draws_codes`.
    #[test]
    #[ignore]
    fn draws_codes() {
        let texts = std::env::var("QR_TEXTS").expect("QR_TEXTS");
        for text in texts.lines() {
            let code = Code::of(text.as_bytes()).unwrap();
            println!("CODE {text}");
            for y in 0..code.size {
                let row = (0..code.size).map(|x| if code.dark(x, y) { '1' } else { '0' });
                println!("{}", row.collect::<String>());
            }
        }
    }
}
