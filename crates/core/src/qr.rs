//! QR codes: a text in dark and light dots for the camera of a phone, as in ISO/IEC 18004. Only bytes, and only the
//! twenty smallest sizes, which have room for 858 of them

/// the bytes in a code of each size, with those that guard the others
const ROOM: [usize; 20] = [26, 44, 70, 100, 134, 172, 196, 242, 292, 346, 404, 466, 532, 581, 655, 733, 815, 901, 991, 1085];
/// how well a code is guarded, from little to much: the number for it, and for each size how many bytes guard a block and how many
/// blocks there are
#[rustfmt::skip]
const LEVELS: [(usize, [(usize, usize); 20]); 4] = [
    (1, [(7, 1), (10, 1), (15, 1), (20, 1), (26, 1), (18, 2), (20, 2), (24, 2), (30, 2), (18, 4),
         (20, 4), (24, 4), (26, 4), (30, 4), (22, 6), (24, 6), (28, 6), (30, 6), (28, 7), (28, 8)]),
    (0, [(10, 1), (16, 1), (26, 1), (18, 2), (24, 2), (16, 4), (18, 4), (22, 4), (22, 5), (26, 5),
         (30, 5), (22, 8), (22, 9), (24, 9), (24, 10), (28, 10), (28, 11), (26, 13), (26, 14), (26, 16)]),
    (3, [(13, 1), (22, 1), (18, 2), (26, 2), (18, 4), (24, 4), (18, 6), (22, 6), (20, 8), (24, 8),
         (28, 8), (26, 10), (24, 12), (20, 16), (30, 12), (24, 17), (28, 16), (28, 18), (26, 21), (30, 20)]),
    (2, [(17, 1), (28, 1), (22, 2), (16, 4), (22, 4), (28, 4), (26, 5), (26, 6), (24, 8), (28, 8),
         (24, 11), (28, 11), (22, 16), (24, 16), (24, 18), (30, 16), (28, 19), (28, 21), (26, 25), (28, 25)]),
];
/// from this size on it takes two bytes to say how long the text is
const LONG: usize = 10;

/// the text can be read from it, so it has no `Debug`: there may be a password in it
#[derive(PartialEq)]
pub struct Code {
    /// dots in a row, without the light edge around them that has to be four dots wide
    pub size: usize,
    dark: Vec<bool>,
}

impl Code {
    /// the smallest one with this text (None: it is too long)
    pub fn new(text: &str) -> Option<Code> {
        // A few more say what follows, how long it is and where it ends
        let fits = |version: usize, level: usize| {
            let (guards, blocks) = LEVELS[level].1[version - 1];
            text.len() + if version < LONG { 2 } else { 3 } <= ROOM[version - 1] - guards * blocks
        };
        let version = (1..=ROOM.len()).find(|v| fits(*v, 0))?;
        // Room that is left makes it safer
        let level = (0..LEVELS.len()).rev().find(|l| fits(version, *l))?;
        let size = version * 4 + 17;
        let bits: Vec<bool> = bytes(text, version, level).into_iter().flat_map(|b| (0..8).rev().map(move |i| b >> i & 1 == 1)).collect();
        let free: Vec<_> = way(size).filter(|(x, y)| fixed(version, 0, *x, *y).is_none()).collect();
        let masked = |mask: usize| {
            let form = sealed(LEVELS[level].0 << 3 | mask, 10, 0x537) ^ 0x5412;
            let mut dark: Vec<_> = (0..size * size).map(|i| fixed(version, form, i % size, i / size) == Some(true)).collect();
            // In some sizes a few dots are left at the end
            for ((x, y), bit) in free.iter().zip(bits.iter().chain(std::iter::repeat(&false))) {
                dark[y * size + x] = *bit != turned(mask, *x, *y);
            }
            Code { size, dark }
        };
        (0..8).map(masked).min_by_key(Code::trouble)
    }
    /// which dots are dark, from the top to the bottom
    pub fn rows(&self) -> impl Iterator<Item = &[bool]> {
        self.dark.chunks(self.size)
    }
    /// how this code comes out of another one (None: out of nothing). For every pixel, `dot` of them to a dot and with one light
    /// dot around them all, it says whether that was dark and when it becomes what it is now, from 0 to 1. The three corners open
    /// first, then a wave runs from the middle to the edges. In it each dot grows out of its own middle, or shrinks into it
    pub fn change(&self, from: Option<&Code>, dot: usize) -> Vec<(bool, f32)> {
        /// for how long a dot grows
        const GROWS: f32 = 0.14;
        // Dots of another size have other places
        let from = from.filter(|c| c.size == self.size);
        let start = if from.is_some() { 0.0 } else { 0.12 };
        let n = self.size + 2;
        let middle = (n - 1) as f32 / 2.0;
        let pixel = |i: usize| {
            let at = (i % (n * dot), i / (n * dot));
            let (x, y) = (at.0 / dot, at.1 / dot);
            let was = from.is_some_and(|c| x.min(y) > 0 && x.max(y) <= c.size && c.dark(x - 1, y - 1));
            // From the middle of a dot (0) to the edge of what is so many dots wide around it (1)
            let out = |(x, y): (usize, usize), wide: usize| {
                let off = |at: usize, dots: usize| (2 * at + 1).abs_diff((2 * dots + 1) * dot);
                off(at.0, x).max(off(at.1, y)) as f32 / (wide * dot) as f32
            };
            if let Some((i, out)) = [(4, 4), (n - 5, 4), (4, n - 5)].iter().map(|c| out(*c, 7)).enumerate().find(|c| c.1 < 1.0) {
                return (was, i as f32 * 0.05 + out * 0.3);
            }
            let way = (x as f32 - middle).hypot(y as f32 - middle) / middle.hypot(middle);
            // A few are ahead and others behind, or it would be a ring
            let strewn = ((x * 31 + y * 17 + x * y * 7) % 23) as f32 / 23.0;
            let out = out((x, y), 1);
            (was, start + (way * 0.9 + strewn * 0.1) * (1.0 - GROWS - start) + if was { 1.0 - out } else { out } * GROWS)
        };
        (0..(n * dot).pow(2)).map(pixel).collect()
    }
    fn dark(&self, x: usize, y: usize) -> bool {
        self.dark[y * self.size + x]
    }
    /// how much in it could confuse a reader, by the rules of the standard
    fn trouble(&self) -> usize {
        const CORNER: [bool; 11] = [true, false, true, true, true, false, true, false, false, false, false];
        let n = self.size;
        let mut sum = 0;
        for i in 0..n {
            for line in [(0..n).map(|k| self.dark(k, i)).collect::<Vec<_>>(), (0..n).map(|k| self.dark(i, k)).collect()] {
                sum += line.chunk_by(|a, b| a == b).filter(|same| same.len() > 4).map(|same| same.len() - 2).sum::<usize>();
                sum += 40 * line.windows(11).filter(|w| **w == CORNER || w.iter().rev().eq(&CORNER)).count();
            }
        }
        let same = |i: &usize| {
            let (x, y) = (i % n, i / n);
            x > 0 && y > 0 && [(x - 1, y), (x, y - 1), (x - 1, y - 1)].iter().all(|o| self.dark(o.0, o.1) == self.dark[*i])
        };
        let dark = self.dark.iter().filter(|d| **d).count();
        sum + 3 * (0..n * n).filter(same).count() + 10 * ((dark * 20).abs_diff(n * n * 10) / (n * n))
    }
}

/// the text with everything that belongs to it, in the order in which it is written down
fn bytes(text: &str, version: usize, level: usize) -> Vec<u8> {
    let (guards, blocks) = LEVELS[level].1[version - 1];
    let room = ROOM[version - 1];
    // The sign for bytes, how many there are, the bytes and the sign for the end: all of it comes in halves of a byte
    let many = &(text.len() as u16).to_be_bytes()[(version < LONG) as usize..];
    let halves: Vec<u8> = [4].into_iter().chain(many.iter().copied().chain(text.bytes()).flat_map(|b| [b >> 4, b & 15])).chain([0]).collect();
    let mut data: Vec<u8> = halves.as_chunks().0.iter().map(|[a, b]| a << 4 | b).collect();
    data.extend([0xec, 0x11].into_iter().cycle().take(room - guards * blocks - data.len()));
    // The last blocks are one byte longer if it does not come out even
    let short = blocks - room % blocks;
    let mut rest = data.as_slice();
    let all: Vec<_> = (0..blocks)
        .map(|i| {
            let (block, more) = rest.split_at(room / blocks - guards + (i >= short) as usize);
            rest = more;
            (block, guard(block, guards))
        })
        .collect();
    let longest = room / blocks - guards + 1;
    let texts = (0..longest).flat_map(|i| all.iter().filter_map(move |(block, _)| block.get(i)));
    texts.chain((0..guards).flat_map(|i| all.iter().map(move |(_, guards)| &guards[i]))).copied().collect()
}

/// so many bytes by which a reader puts right what it has misread (Reed-Solomon)
fn guard(block: &[u8], n: usize) -> Vec<u8> {
    let mut by = vec![0; n];
    by[n - 1] = 1;
    let mut root = 1;
    for _ in 0..n {
        for i in 0..n {
            by[i] = times(by[i], root) ^ by.get(i + 1).unwrap_or(&0);
        }
        root = times(root, 2);
    }
    let mut rest = vec![0; n];
    for b in block {
        let k = b ^ rest[0];
        rest.rotate_left(1);
        rest[n - 1] = 0;
        rest.iter_mut().zip(&by).for_each(|(r, b)| *r ^= times(*b, k));
    }
    rest
}
/// a product among the 256 numbers these codes count with
fn times(a: u8, b: u8) -> u8 {
    (0..8).rev().fold(0, |sum: u8, i| (sum << 1) ^ if sum > 127 { 0x1d } else { 0 } ^ if b >> i & 1 == 1 { a } else { 0 })
}
/// a number and `n` bits after it, by which a reader puts it right
fn sealed(number: usize, n: usize, by: usize) -> usize {
    let rest = (0..n).fold(number, |r, _| (r << 1) ^ ((r >> (n - 1)) * by));
    (number << n) | rest
}

/// the dots that do not depend on the text (None: those that do). `form` says how the others are guarded and turned around
fn fixed(version: usize, form: usize, x: usize, y: usize) -> Option<bool> {
    let size = version * 4 + 17;
    let ring = |a: usize, b: usize| x.abs_diff(a).max(y.abs_diff(b));
    // Three corners tell where the code is and how it is turned
    if let Some(r) = [(3, 3), (size - 4, 3), (3, size - 4)].iter().map(|m| ring(m.0, m.1)).find(|r| *r < 5) {
        return Some(r != 2 && r != 4);
    }
    // Smaller marks tell how it is bent. They stand in rows with the same way between them, only the first one is always at 6.
    // The three corners have no room for one
    let (far, gaps) = (size - 7, version / 7 + 1);
    let step = (version * 8 + gaps * 3 + 8) / (gaps * 4) * 2;
    let near = |a: usize| (0..=gaps).map(|i| if i == 0 { 6 } else { far - (gaps - i) * step }).find(|m| m.abs_diff(a) < 3);
    if let (Some(a), Some(b)) = (near(x), near(y)) {
        if version > 1 && ![(6, 6), (6, far), (far, 6)].contains(&(a, b)) {
            return Some(ring(a, b) != 1);
        }
    }
    // Two lines with every other dot tell how large the dots are
    if x == 6 || y == 6 {
        return Some((x + y) % 2 == 0);
    }
    // Both numbers are there twice
    let (form_bit, end) = (|i: usize| Some(form >> i & 1 == 1), size - 11);
    match (x, y) {
        (8, 0..=8) => form_bit(y - (y > 6) as usize),
        (0..=7, 8) => form_bit(if x == 7 { 8 } else { 14 - x }),
        (_, 8) if x + 8 >= size => form_bit(size - 1 - x),
        (8, _) if y + 8 == size => Some(true),
        (8, _) if y + 8 > size => form_bit(y + 15 - size),
        _ if version > 6 && x.min(y) < 6 && (end..end + 3).contains(&x.max(y)) => Some(sealed(version, 12, 0x1f25) >> (x.min(y) * 3 + x.max(y) - end) & 1 == 1),
        _ => None,
    }
}
/// all dots in the order of the text: two columns up, two columns down, from the right to the left
fn way(size: usize) -> impl Iterator<Item = (usize, usize)> {
    (0..size / 2).flat_map(move |n| {
        // One of the lines with every other dot has a column of its own
        let right = size - 1 - 2 * n - (size - 1 - 2 * n < 7) as usize;
        (0..size * 2).map(move |i| (right - i % 2, if n % 2 == 0 { size - 1 - i / 2 } else { i / 2 }))
    })
}
/// does this mask swap dark and light here? (one of the eight always makes a code that is easy to read)
fn turned(mask: usize, x: usize, y: usize) -> bool {
    let product = x * y;
    0 == match mask {
        0 => (x + y) % 2,
        1 => y % 2,
        2 => x % 3,
        3 => (x + y) % 3,
        4 => (x / 3 + y / 2) % 2,
        5 => product % 2 + product % 3,
        6 => (product % 2 + product % 3) % 2,
        _ => ((x + y) % 2 + product % 3) % 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// how many bytes fit by the table of the standard, for each level and size
    const FIT: [[usize; 20]; 4] = [
        [17, 32, 53, 78, 106, 134, 154, 192, 230, 271, 321, 367, 425, 458, 520, 586, 644, 718, 792, 858],
        [14, 26, 42, 62, 84, 106, 122, 152, 180, 213, 251, 287, 331, 362, 412, 450, 504, 560, 624, 666],
        [11, 20, 32, 46, 60, 74, 86, 108, 130, 151, 177, 203, 241, 258, 292, 322, 364, 394, 442, 482],
        [7, 14, 24, 34, 44, 58, 64, 84, 98, 119, 137, 155, 177, 194, 220, 250, 280, 310, 338, 382],
    ];
    /// where the small marks are, by the same table
    const MARKS: [&[usize]; 20] = [
        &[],
        &[6, 18],
        &[6, 22],
        &[6, 26],
        &[6, 30],
        &[6, 34],
        &[6, 22, 38],
        &[6, 24, 42],
        &[6, 26, 46],
        &[6, 28, 50],
        &[6, 30, 54],
        &[6, 32, 58],
        &[6, 34, 62],
        &[6, 26, 46, 66],
        &[6, 26, 48, 70],
        &[6, 26, 50, 74],
        &[6, 30, 54, 78],
        &[6, 30, 56, 82],
        &[6, 30, 58, 86],
        &[6, 34, 62, 90],
    ];

    /// reads the text and the level from the dots as a phone does, only that nothing may be wrong with them. It knows the places
    /// of everything from the drawings in the standard, not from the code above
    fn read(c: &Code) -> (String, usize) {
        let (n, version) = (c.size, (c.size - 17) / 4);
        let number = |at: Vec<(usize, usize)>| at.iter().fold(0, |v, (x, y)| (v << 1) | c.dark(*x, *y) as usize);
        let whole = |v: usize, by: usize| (0..8).rev().fold(v, |v, i| if v >> (i + by.ilog2()) & 1 == 1 { v ^ (by << i) } else { v }) == 0;
        let form = number((0..9).filter(|x| *x != 6).map(|x| (x, 8)).chain((0..8).rev().filter(|y| *y != 6).map(|y| (8, y))).collect());
        assert_eq!(form, number((1..8).map(|i| (8, n - i)).chain((n - 8..n).map(|x| (x, 8))).collect()), "it is there twice");
        let form = form ^ 0b101010000010010;
        assert!(whole(form, 0b10100110111));
        let (level, mask) = ([1, 0, 3, 2][form >> 13], form >> 10 & 7);
        if version > 6 {
            let places: Vec<_> = (0..6).rev().flat_map(|a| (n - 11..n - 8).rev().map(move |b| (a, b))).collect();
            let size = number(places.iter().map(|(a, b)| (*b, *a)).collect());
            assert_eq!((size >> 12, size), (version, number(places)));
            assert!(whole(size, 0b1111100100101));
        }

        let marks = MARKS[version - 1];
        let corner = |x: usize, y: usize| x < 9 && (y < 9 || y >= n - 8) || x >= n - 8 && y < 9;
        let mark = |x: usize, y: usize| marks.iter().any(|a| marks.iter().any(|b| !corner(*a, *b) && x.abs_diff(*a) < 3 && y.abs_diff(*b) < 3));
        let size = |x: usize, y: usize| version > 6 && (x < 6 && y >= n - 11 || y < 6 && x >= n - 11);
        let (mut x, mut up, mut bits) = (n - 1, true, vec![]);
        loop {
            for k in 0..n {
                let i = if up { n - 1 - k } else { k };
                for j in [x, x - 1].into_iter().filter(|j| !(corner(*j, i) || mark(*j, i) || size(*j, i) || *j == 6 || i == 6)) {
                    let both = i * j;
                    let masks = [(i + j) % 2, i % 2, j % 3, (i + j) % 3, (i / 2 + j / 3) % 2, both % 2 + both % 3, (both % 2 + both % 3) % 2, ((i + j) % 2 + both % 3) % 2];
                    bits.push(c.dark(j, i) != (masks[mask] == 0));
                }
            }
            if x == 1 {
                break;
            }
            (x, up) = (if x == 8 { 5 } else { x - 2 }, !up);
        }

        let all: Vec<u8> = bits.as_chunks::<8>().0.iter().map(|b| b.iter().fold(0, |v, b| (v << 1) | *b as u8)).collect();
        assert_eq!((all.len(), bits.len() % 8), (ROOM[version - 1], [0, 7, 0, 3][(version > 1) as usize + (version > 6) as usize + (version > 13) as usize]));
        let (guards, blocks) = LEVELS[level].1[version - 1];
        let mut parts = vec![vec![]; blocks];
        let (even, texts) = ((all.len() / blocks - guards) * blocks, all.len() - guards * blocks);
        for (i, b) in all.iter().enumerate() {
            let block = match i {
                _ if i < even => i % blocks,
                // Only the last ones have one more
                _ if i < texts => i + blocks - texts,
                _ => (i - texts) % blocks,
            };
            parts[block].push(*b);
        }
        for p in &mut parts {
            let mut root = 1;
            for _ in 0..guards {
                assert_eq!(p.iter().fold(0, |v, b| times(v, root) ^ b), 0);
                root = times(root, 2);
            }
            p.truncate(p.len() - guards);
        }
        let halves: Vec<u8> = parts.concat().iter().flat_map(|b| [b >> 4, b & 15]).collect();
        assert_eq!(halves[0], 4, "bytes come next");
        let text: Vec<u8> = halves[1..].as_chunks().0.iter().map(|[a, b]| a << 4 | b).collect();
        let (long, text) = if version < LONG { (text[0] as usize, &text[1..]) } else { (text[0] as usize * 256 + text[1] as usize, &text[2..]) };
        (String::from_utf8(text[..long].into()).unwrap(), level)
    }

    #[test]
    fn a_text_is_the_same_when_it_is_read() {
        for n in FIT.into_iter().flatten().flat_map(|n| [n, n + 1]).filter(|n| *n <= 858) {
            let text: String = ('!'..='~').cycle().skip(n % 90).take(n).collect();
            let c = Code::new(&text).unwrap();
            let size = FIT[0].iter().position(|most| n <= *most).unwrap();
            let level = (0..4).rev().find(|l| n <= FIT[*l][size]).unwrap();
            assert_eq!((c.size, read(&c)), (21 + size * 4, (text, level)), "as small as can be, and then as safe as can be");
        }
        assert_eq!(read(&Code::new("Bücher im Café, 電波").unwrap()).0, "Bücher im Café, 電波");
        assert!(Code::new(&"x".repeat(859)).is_none());
    }

    #[test]
    fn a_code_comes_out_of_the_one_before() {
        let code = |s: &str| Code::new(s).unwrap();
        let (old, new, long) = (code("WIFI:T:WPA;S:Boat;P:red-boat;;"), code("WIFI:T:WPA;S:Boat;P:new-boat;;"), code(&"x".repeat(99)));
        // With one light dot around it
        let side = (new.size + 2) * 5;
        let edge = |i: usize| i / 5 == 0 || i / 5 > new.size;
        for from in [None, Some(&old)] {
            let all = new.change(from, 5);
            assert_eq!(all.len(), side * side);
            for (i, (was, when)) in all.into_iter().enumerate() {
                let (x, y) = (i % side, i / side);
                assert_eq!(was, !edge(x) && !edge(y) && from.is_some_and(|c| c.dark(x / 5 - 1, y / 5 - 1)), "{x}, {y}");
                assert!((0.0..=1.0).contains(&when));
            }
        }
        assert!(long.change(Some(&new), 2) == long.change(None, 2), "its dots have other places");
    }

    #[test]
    fn corners_come_first_and_then_a_wave() {
        let (old, new) = (Code::new("WIFI:T:WPA;S:Boat;P:red-boat;;").unwrap(), Code::new("WIFI:T:WPA;S:Boat;P:new-boat;;").unwrap());
        let n = new.size;
        let mark = |x: usize, y: usize| x < 7 && (y < 7 || y > n - 8) || x > n - 8 && y < 7;
        for from in [None, Some(&old)] {
            let all = new.change(from, 5);
            let when = |x: usize, y: usize, px: usize| all[((y + 1) * 5 + px) * (n + 2) * 5 + (x + 1) * 5 + px].1;
            assert_eq!([(3, 3), (n - 4, 3), (3, n - 4)].map(|c| when(c.0, c.1, 2)), [0.0, 0.05, 0.1]);
            let (mut near, mut far) = (0f32, 1f32);
            for (x, y) in (0..n * n).map(|i| (i % n, i / n)).filter(|(x, y)| !mark(*x, *y)) {
                let (middle, corner) = (when(x, y, 2), when(x, y, 0));
                assert_eq!(middle < corner, !from.is_some_and(|c| c.dark(x, y)), "it grows out of its middle or shrinks into it");
                let way = x.abs_diff(n / 2).pow(2) + y.abs_diff(n / 2).pow(2);
                if way < 10 {
                    near = corner.max(middle).max(near);
                } else if way > 100 {
                    far = corner.min(middle).min(far);
                }
            }
            assert!(near < far, "{near} and {far}");
        }
    }

    #[test]
    fn examples_of_the_standard() {
        assert_eq!(guard(&[16, 32, 12, 86, 97, 128, 236, 17, 236, 17, 236, 17, 236, 17, 236, 17], 10), [165, 36, 212, 193, 237, 54, 199, 135, 44, 85]);
        assert_eq!(sealed(0b00101, 10, 0x537) ^ 0x5412, 0b100000011001110);
        assert_eq!(sealed(7, 12, 0x1f25), 0b000111110010010100);
    }

    #[test]
    fn another_program_makes_the_same_code() {
        // ZXing, which many phones use
        let boat = [
            "█▀▀▀▀▀█ ▄▀▄███ ██ █▀▀▀▀▀█",
            "█ ███ █ ▀▄  █▄█▄▄ █ ███ █",
            "█ ▀▀▀ █ █▀▄▀▀█▄██ █ ▀▀▀ █",
            "▀▀▀▀▀▀▀ █ █▄█ ▀▄█ ▀▀▀▀▀▀▀",
            "▀█▄▀ ▄▀█▄▄ ▀▄▀▄ █▄▀▀▀ ▀█ ",
            "▀▀ ██▄▀▀ ▄▄  ▄█ █▄▀██ ▀█▀",
            "▀▄▀▄▀ ▀ █ ▀ █▀▄▀▀ ██▀▄▀▄ ",
            "▀▄▄ █▀▀▀█▄▄▀▄█  ▀▀▄▀▀█▀ █",
            "▀▀   ▀▀ ▄▄███▄▄▄█▀▀▀████▀",
            "█▀▀▀▀▀█ ▀█▀ ▀ ▄ █ ▀ █ ▄██",
            "█ ███ █ ▄▀▄▀██▀▄█▀▀▀▀▀▀  ",
            "█ ▀▀▀ █ ▄▀▄ ▄█▄ █▀▀▄▀▄  ▀",
            "▀▀▀▀▀▀▀ ▀▀▀▀▀▀▀ ▀▀   ▀ ▀▀",
        ];
        let c = Code::new("WIFI:T:WPA;S:Boat;P:red-boat;;").unwrap();
        let rows: Vec<_> = c.rows().collect();
        for (two, line) in rows.chunks(2).zip(boat) {
            let dots = |x: usize| [" ", "▀", "▄", "█"][two[0][x] as usize + 2 * two.get(1).is_some_and(|r| r[x]) as usize];
            assert_eq!((0..c.size).map(dots).collect::<String>(), line);
        }
    }
}
