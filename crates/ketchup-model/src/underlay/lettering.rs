//! Kečup's own technical lettering after ISO 3098 type B, for texts set in
//! [`super::retext::TextFont::Technical`] or read in AutoCAD's ISOCP and ISOCT (Peťo
//! 2026-12-08, bod 10). Every letter is single strokes on a grid where a capital is
//! [`CAP_HEIGHT`] high, a small letter 7 and a descender [`DESCENT`] deep, with the type's
//! gap of two units after it. Kečup draws them itself, so the lettering needs no font file:
//! no system has one for ISO 3098, and the free ones are not free to bundle.
//!
//! Each letter is a path: `M x,y` moves the pen, `L x,y` draws to a point, and
//! `A cx,cy,rx,ry,from,to` draws an arc of the ellipse around `cx,cy` from angle `from` to
//! `to` in degrees, anticlockwise when `to` is the larger, from where the pen is.

use std::collections::HashMap;
use std::sync::OnceLock;

/// The height of a capital, in lettering units.
pub const CAP_HEIGHT: f64 = 10.0;
/// How far a descender reaches below the baseline, in lettering units.
pub const DESCENT: f64 = 3.0;
/// How far the sloped lettering leans: the tangent of ISO 3098's 15°.
pub const SLOPE: f64 = 0.267_949_19;
/// How much wider bold lettering's strokes are than type B's one unit, like AutoCAD's ISOCT
/// drawing each stroke twice side by side.
pub const BOLD_WEIGHT: f32 = 1.6;
/// The gap after every letter (ISO 3098: two tenths of a capital).
const GAP: f32 = 2.0;
/// Where the marks above a small letter start, and above a capital or a tall letter.
const MARK_LOW: f32 = 8.0;
const MARK_HIGH: f32 = 11.0;
/// Straight pieces a whole turn of an arc is drawn with.
const TURN_PIECES: f32 = 32.0;

/// The letters drawn: the character, how wide its strokes stand and its path.
const SHAPES: &[(char, f32, &str)] = &[
    (' ', 4.0, ""),
    ('A', 6.0, "M0,0 L3,10 L6,0 M0.9,3 L5.1,3"),
    (
        'B',
        6.0,
        "M0,0 L0,10 L4,10 A4,7.5,1.7,2.5,90,-90 L0,5 M4,5 A4,2.5,2,2.5,90,-90 L0,0",
    ),
    ('C', 6.0, "A3,7,3,3,30,180 L0,3 A3,3,3,3,180,330"),
    (
        'D',
        6.0,
        "M0,0 L0,10 L3,10 A3,7,3,3,90,0 L6,3 A3,3,3,3,0,-90 L0,0",
    ),
    ('E', 6.0, "M6,10 L0,10 L0,0 L6,0 M0,5 L4.5,5"),
    ('F', 6.0, "M6,10 L0,10 L0,0 M0,5 L4.5,5"),
    (
        'G',
        6.0,
        "A3,7,3,3,30,180 L0,3 A3,3,3,3,180,360 L6,5 L3.5,5",
    ),
    ('H', 6.0, "M0,0 L0,10 M6,0 L6,10 M0,5 L6,5"),
    ('I', 0.0, "M0,0 L0,10"),
    ('J', 5.0, "M5,10 L5,3 A2.5,3,2.5,3,0,-180"),
    ('K', 6.0, "M0,0 L0,10 M6,10 L0,4 M2,6 L6,0"),
    ('L', 5.0, "M0,10 L0,0 L5,0"),
    ('M', 7.0, "M0,0 L0,10 L3.5,3 L7,10 L7,0"),
    ('N', 6.0, "M0,0 L0,10 L6,0 L6,10"),
    ('O', 6.0, "A3,7,3,3,0,180 L0,3 A3,3,3,3,180,360 L6,7"),
    ('P', 6.0, "M0,0 L0,10 L3.5,10 A3.5,7.5,2.5,2.5,90,-90 L0,5"),
    (
        'Q',
        6.0,
        "A3,7,3,3,0,180 L0,3 A3,3,3,3,180,360 L6,7 M3.5,2.5 L6,0",
    ),
    (
        'R',
        6.0,
        "M0,0 L0,10 L3.5,10 A3.5,7.5,2.5,2.5,90,-90 L0,5 M3.5,5 L6,0",
    ),
    ('S', 6.0, "A3,7.5,3,2.5,20,270 A3,2.5,3,2.5,90,-160"),
    ('T', 6.0, "M0,10 L6,10 M3,10 L3,0"),
    ('U', 6.0, "M0,10 L0,3 A3,3,3,3,180,360 L6,10"),
    ('V', 6.0, "M0,10 L3,0 L6,10"),
    ('W', 8.0, "M0,10 L2,0 L4,7 L6,0 L8,10"),
    ('X', 6.0, "M0,0 L6,10 M0,10 L6,0"),
    ('Y', 6.0, "M0,10 L3,5 L6,10 M3,5 L3,0"),
    ('Z', 6.0, "M0,10 L6,10 L0,0 L6,0"),
    (
        'a',
        5.0,
        "A2.5,4.5,2.5,2.5,0,180 L0,2.5 A2.5,2.5,2.5,2.5,180,360 L5,4.5 M5,7 L5,0",
    ),
    (
        'b',
        5.0,
        "A2.5,4.5,2.5,2.5,0,180 L0,2.5 A2.5,2.5,2.5,2.5,180,360 L5,4.5 M0,10 L0,0",
    ),
    (
        'c',
        5.0,
        "A2.5,4.5,2.5,2.5,30,180 L0,2.5 A2.5,2.5,2.5,2.5,180,330",
    ),
    (
        'd',
        5.0,
        "A2.5,4.5,2.5,2.5,0,180 L0,2.5 A2.5,2.5,2.5,2.5,180,360 L5,4.5 M5,10 L5,0",
    ),
    (
        'e',
        5.0,
        "M0,3.5 L5,3.5 L5,4.5 A2.5,4.5,2.5,2.5,0,180 L0,2.5 A2.5,2.5,2.5,2.5,180,320",
    ),
    ('f', 4.0, "M1.5,0 L1.5,8 A3.5,8,2,2,180,60 M0,7 L4,7"),
    (
        'g',
        5.0,
        "A2.5,4.5,2.5,2.5,0,180 L0,2.5 A2.5,2.5,2.5,2.5,180,360 L5,4.5 M5,7 L5,-1 \
         A2.5,-1,2.5,2,0,-160",
    ),
    ('h', 5.0, "M0,10 L0,0 M0,4.5 A2.5,4.5,2.5,2.5,180,0 L5,0"),
    ('i', 0.0, "M0,0 L0,7 M0,9 L0,10"),
    ('ı', 0.0, "M0,0 L0,7"),
    ('j', 2.5, "M2.5,9 L2.5,10 M2.5,7 L2.5,-1 A1,-1,1.5,2,0,-135"),
    ('k', 5.0, "M0,0 L0,10 M4.5,7 L0,2.5 M1.5,4 L5,0"),
    ('l', 0.0, "M0,10 L0,0"),
    (
        'm',
        7.0,
        "M0,0 L0,7 M0,5 A1.75,5,1.75,2,180,0 L3.5,0 M3.5,5 A5.25,5,1.75,2,180,0 L7,0",
    ),
    ('n', 5.0, "M0,0 L0,7 M0,4.5 A2.5,4.5,2.5,2.5,180,0 L5,0"),
    (
        'o',
        5.0,
        "A2.5,4.5,2.5,2.5,0,180 L0,2.5 A2.5,2.5,2.5,2.5,180,360 L5,4.5",
    ),
    (
        'p',
        5.0,
        "A2.5,4.5,2.5,2.5,0,180 L0,2.5 A2.5,2.5,2.5,2.5,180,360 L5,4.5 M0,7 L0,-3",
    ),
    (
        'q',
        5.0,
        "A2.5,4.5,2.5,2.5,0,180 L0,2.5 A2.5,2.5,2.5,2.5,180,360 L5,4.5 M5,7 L5,-3",
    ),
    ('r', 4.0, "M0,0 L0,7 M0,4.5 A2.5,4.5,2.5,2.5,180,60"),
    (
        's',
        5.0,
        "A2.5,5.25,2.3,1.75,20,270 A2.5,1.75,2.5,1.75,90,-160",
    ),
    (
        't',
        4.0,
        "M1.5,10 L1.5,1.5 A3,1.5,1.5,1.5,180,300 M0,7 L4,7",
    ),
    ('u', 5.0, "M0,7 L0,2.5 A2.5,2.5,2.5,2.5,180,360 M5,7 L5,0"),
    ('v', 5.0, "M0,7 L2.5,0 L5,7"),
    ('w', 7.0, "M0,7 L1.75,0 L3.5,5 L5.25,0 L7,7"),
    ('x', 5.0, "M0,0 L5,7 M0,7 L5,0"),
    ('y', 5.0, "M0,7 L2.6,0.4 M5,7 L1.4,-3"),
    ('z', 5.0, "M0,7 L5,7 L0,0 L5,0"),
    (
        '0',
        5.0,
        "A2.5,7.5,2.5,2.5,0,180 L0,2.5 A2.5,2.5,2.5,2.5,180,360 L5,7.5",
    ),
    ('1', 3.0, "M0,7 L3,10 L3,0"),
    ('2', 5.0, "A2.5,7.5,2.5,2.5,150,-40 L0,0 L5,0"),
    ('3', 5.0, "M0,10 L5,10 L2,6 A2.5,3,2.5,3,100,-150"),
    ('4', 5.0, "M3.5,0 L3.5,10 L0,3 L5,3"),
    (
        '5',
        5.0,
        "M4.5,10 L0.5,10 L0.2,5.6 L1.25,5.6 A2.5,3,2.5,3,120,-150",
    ),
    (
        '6',
        5.0,
        "A2.5,7.5,2.5,2.5,45,180 L0,2.5 A2.5,2.5,2.5,2.5,180,540",
    ),
    ('7', 5.0, "M0,10 L5,10 L1.5,0"),
    ('8', 5.0, "A2.5,7.6,2.2,2.4,-90,270 A2.5,2.6,2.5,2.6,90,450"),
    (
        '9',
        5.0,
        "A2.5,7.5,2.5,2.5,0,360 L5,2.5 A2.5,2.5,2.5,2.5,0,-135",
    ),
    ('.', 0.0, "M0,0 L0,1"),
    (',', 0.5, "M0.5,1 L0,-1.5"),
    (':', 0.0, "M0,0 L0,1 M0,6 L0,7"),
    (';', 0.5, "M0.5,1 L0,-1.5 M0.5,6 L0.5,7"),
    ('-', 4.0, "M0,4 L4,4"),
    ('–', 6.0, "M0,4 L6,4"),
    ('+', 5.0, "M0,4 L5,4 M2.5,1.5 L2.5,6.5"),
    ('=', 5.0, "M0,3 L5,3 M0,5.5 L5,5.5"),
    ('/', 4.0, "M0,0 L4,10"),
    ('\\', 4.0, "M0,10 L4,0"),
    ('|', 0.0, "M0,-1 L0,11"),
    ('(', 3.0, "A5,4.5,5,6.5,115,245"),
    (')', 3.0, "A-2,4.5,5,6.5,65,-65"),
    ('[', 2.5, "M2.5,11 L0,11 L0,-1 L2.5,-1"),
    (']', 2.5, "M0,11 L2.5,11 L2.5,-1 L0,-1"),
    (
        '%',
        5.0,
        "M0,0 L5,10 M2,8.5 A1,8.5,1,1.5,0,360 M5,1.5 A4,1.5,1,1.5,0,360",
    ),
    ('°', 2.0, "M2,8.5 A1,8.5,1,1.5,0,360"),
    ('±', 5.0, "M0,5 L5,5 M2.5,2.5 L2.5,7.5 M0,0.5 L5,0.5"),
    ('×', 5.0, "M0.5,1.5 L4.5,5.5 M0.5,5.5 L4.5,1.5"),
    ('⌀', 6.0, "M6,4 A3,4,3,3,0,360 M-0.5,-0.5 L6.5,8.5"),
    (
        'Ø',
        6.0,
        "A3,7,3,3,0,180 L0,3 A3,3,3,3,180,360 L6,7 M0,-0.5 L6,10.5",
    ),
    (
        'ø',
        5.0,
        "A2.5,4.5,2.5,2.5,0,180 L0,2.5 A2.5,2.5,2.5,2.5,180,360 L5,4.5 M0,-0.5 L5,7.5",
    ),
    ('\'', 0.0, "M0,10 L0,7.5"),
    ('"', 1.5, "M0,10 L0,7.5 M1.5,10 L1.5,7.5"),
    ('_', 5.0, "M0,-1.5 L5,-1.5"),
    ('!', 0.0, "M0,3 L0,10 M0,0 L0,1"),
    (
        '?',
        5.0,
        "A2.5,7.5,2.5,2.5,160,-60 L2.5,4 L2.5,3 M2.5,0 L2.5,1",
    ),
    (
        '#',
        6.0,
        "M1.5,0 L2.5,10 M3.5,0 L4.5,10 M0,3 L5.5,3 M0.5,7 L6,7",
    ),
    (
        '*',
        5.0,
        "M2.5,4.5 L2.5,9.5 M0.3,5.75 L4.7,8.25 M0.3,8.25 L4.7,5.75",
    ),
    ('<', 5.0, "M5,8 L0,4.5 L5,1"),
    ('>', 5.0, "M0,8 L5,4.5 L0,1"),
    (
        '&',
        6.0,
        "M6,0 L1.44,6.59 A2.5,8,1.5,2,225,-45 L0.34,3.75 A2.5,2.5,2.5,2.5,150,345 L6,4",
    ),
    (
        '@',
        7.0,
        "A3.3,4.5,1.5,1.8,0,360 M4.8,6.3 L4.8,3.3 A5.8,3.3,1,1,180,360 \
         A3.5,4.5,3.5,4.5,15,300",
    ),
    // Micro, the sign (U+00B5) and the Greek letter (U+03BC): a u with a descender.
    (
        'µ',
        5.0,
        "M0,7 L0,-3 M0,2.5 A2.5,2.5,2.5,2.5,180,360 M5,7 L5,0",
    ),
    (
        'μ',
        5.0,
        "M0,7 L0,-3 M0,2.5 A2.5,2.5,2.5,2.5,180,360 M5,7 L5,0",
    ),
    // Slovak and Czech quotes „…“ and the English ones.
    ('„', 2.0, "M0.5,1 L0,-1.5 M2,1 L1.5,-1.5"),
    ('“', 2.0, "M0.5,7.5 L0,10 M2,7.5 L1.5,10"),
    ('”', 2.0, "M0,7.5 L0.5,10 M1.5,7.5 L2,10"),
    ('‚', 0.5, "M0.5,1 L0,-1.5"),
    ('‘', 0.5, "M0.5,7.5 L0,10"),
    ('’', 0.5, "M0,7.5 L0.5,10"),
    ('—', 10.0, "M0,4 L10,4"),
    ('…', 4.0, "M0,0 L0,1 M2,0 L2,1 M4,0 L4,1"),
    ('·', 0.0, "M0,4 L0,5"),
    ('~', 5.0, "A1.25,4,1.25,1,180,0 A3.75,4,1.25,1,180,360"),
    ('^', 4.0, "M0,7 L2,10 L4,7"),
    (
        '{',
        3.0,
        "M3,11 L2,10.5 L1.5,9.5 L1.5,6 L0,5 L1.5,4 L1.5,0.5 L2,-0.5 L3,-1",
    ),
    (
        '}',
        3.0,
        "M0,11 L1,10.5 L1.5,9.5 L1.5,6 L3,5 L1.5,4 L1.5,0.5 L1,-0.5 L0,-1",
    ),
    (
        '§',
        5.0,
        "A2.5,8.5,2.5,1.5,20,270 A2.5,5.5,2.5,1.5,90,-90 \
         M2.5,7 A2.5,5.5,2.5,1.5,90,270 A2.5,2.5,2.5,1.5,90,-160",
    ),
    (
        '€',
        6.5,
        "A3.5,7,3,3,30,180 L0.5,3 A3.5,3,3,3,180,330 M-0.5,6 L4,6 M-0.5,4 L4,4",
    ),
];

/// A mark over a letter.
#[derive(Clone, Copy)]
enum Mark {
    Acute,
    Caron,
    Umlaut,
    Circumflex,
    Ring,
    /// The caron of ď, ľ, ť and Ľ: a short stroke right of the letter's stem, at this x.
    Hook(f32),
}

/// The accented letters drawn: each as its letter with a mark.
const ACCENTED: &[(char, char, Mark)] = &[
    ('á', 'a', Mark::Acute),
    ('ä', 'a', Mark::Umlaut),
    ('č', 'c', Mark::Caron),
    ('ď', 'd', Mark::Hook(6.5)),
    ('é', 'e', Mark::Acute),
    ('ě', 'e', Mark::Caron),
    ('í', 'ı', Mark::Acute),
    ('ĺ', 'l', Mark::Acute),
    ('ľ', 'l', Mark::Hook(1.5)),
    ('ň', 'n', Mark::Caron),
    ('ó', 'o', Mark::Acute),
    ('ô', 'o', Mark::Circumflex),
    ('ö', 'o', Mark::Umlaut),
    ('ŕ', 'r', Mark::Acute),
    ('ř', 'r', Mark::Caron),
    ('š', 's', Mark::Caron),
    ('ť', 't', Mark::Hook(3.0)),
    ('ú', 'u', Mark::Acute),
    ('ů', 'u', Mark::Ring),
    ('ü', 'u', Mark::Umlaut),
    ('ý', 'y', Mark::Acute),
    ('ž', 'z', Mark::Caron),
    ('Á', 'A', Mark::Acute),
    ('Ä', 'A', Mark::Umlaut),
    ('Č', 'C', Mark::Caron),
    ('Ď', 'D', Mark::Caron),
    ('É', 'E', Mark::Acute),
    ('Ě', 'E', Mark::Caron),
    ('Í', 'I', Mark::Acute),
    ('Ĺ', 'L', Mark::Acute),
    ('Ľ', 'L', Mark::Hook(1.5)),
    ('Ň', 'N', Mark::Caron),
    ('Ó', 'O', Mark::Acute),
    ('Ô', 'O', Mark::Circumflex),
    ('Ö', 'O', Mark::Umlaut),
    ('Ŕ', 'R', Mark::Acute),
    ('Ř', 'R', Mark::Caron),
    ('Š', 'S', Mark::Caron),
    ('Ť', 'T', Mark::Caron),
    ('Ú', 'U', Mark::Acute),
    ('Ů', 'U', Mark::Ring),
    ('Ü', 'U', Mark::Umlaut),
    ('Ý', 'Y', Mark::Acute),
    ('Ž', 'Z', Mark::Caron),
];

/// Small raised figures, drawn as their figure at this size and this far up.
const RAISED: &[(char, char)] = &[('²', '2'), ('³', '3')];
const RAISED_SCALE: f32 = 0.6;
const RAISED_SHIFT: f32 = 4.5;

/// One letter of the lettering.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Letter {
    /// How far along the baseline the next letter starts, in lettering units.
    pub advance: f32,
    /// Its straight pieces, each from its first point to its second, in lettering units
    /// from where it stands on the baseline.
    pub strokes: Vec<[[f32; 2]; 2]>,
}

/// Every letter of the lettering, by number.
#[derive(Debug)]
pub struct Lettering {
    letters: Vec<Letter>,
    numbers: HashMap<char, u16>,
    /// The number of `?`, which a character the lettering lacks is drawn as.
    missing: u16,
}

impl Lettering {
    /// The number of the letter `character` is drawn as: its own, else `?`'s.
    #[must_use]
    pub fn number(&self, character: char) -> u16 {
        self.numbers
            .get(&character)
            .copied()
            .unwrap_or(self.missing)
    }

    /// Letter `number` of [`Self::number`]; an empty one for a number it never gave.
    #[must_use]
    pub fn letter(&self, number: u16) -> &Letter {
        static NONE: Letter = Letter {
            advance: 0.0,
            strokes: Vec::new(),
        };
        self.letters.get(usize::from(number)).unwrap_or(&NONE)
    }

    /// Whether `character` has a letter of its own, not `?`'s.
    #[must_use]
    pub fn has(&self, character: char) -> bool {
        self.numbers.contains_key(&character)
    }
}

/// The lettering, made once.
#[must_use]
pub fn lettering() -> &'static Lettering {
    static LETTERING: OnceLock<Lettering> = OnceLock::new();
    LETTERING.get_or_init(make)
}

fn make() -> Lettering {
    let mut letters = Vec::new();
    let mut numbers = HashMap::new();
    let mut add = |character: char, letter: Letter| {
        if let Ok(number) = u16::try_from(letters.len()) {
            numbers.insert(character, number);
            letters.push(letter);
        }
    };
    let mut shapes = HashMap::new();
    for &(character, width, path) in SHAPES {
        if let Some(strokes) = strokes(path) {
            let letter = Letter {
                advance: width + GAP,
                strokes,
            };
            shapes.insert(character, letter.clone());
            add(character, letter);
        }
    }
    for &(character, base, mark) in ACCENTED {
        if let Some(base) = shapes.get(&base) {
            add(character, marked(base, mark));
        }
    }
    for &(character, figure) in RAISED {
        if let Some(figure) = shapes.get(&figure) {
            add(
                character,
                Letter {
                    advance: (figure.advance - GAP) * RAISED_SCALE + GAP,
                    strokes: figure
                        .strokes
                        .iter()
                        .map(|stroke| {
                            stroke.map(|[x, y]| [x * RAISED_SCALE, y * RAISED_SCALE + RAISED_SHIFT])
                        })
                        .collect(),
                },
            );
        }
    }
    let missing = numbers.get(&'?').copied().unwrap_or(0);
    Lettering {
        letters,
        numbers,
        missing,
    }
}

/// `base` with `mark` over it, wider where the mark reaches past it.
fn marked(base: &Letter, mark: Mark) -> Letter {
    let width = base.advance - GAP;
    let tall = base
        .strokes
        .iter()
        .flatten()
        .any(|point| point[1] > MARK_LOW - 0.5);
    let y = if tall { MARK_HIGH } else { MARK_LOW };
    let x = width / 2.0;
    let path = match mark {
        Mark::Acute => format!("M{},{y} L{},{}", x - 0.5, x + 1.0, y + 2.0),
        Mark::Caron => format!(
            "M{},{} L{x},{y} L{},{}",
            x - 1.25,
            y + 2.0,
            x + 1.25,
            y + 2.0
        ),
        Mark::Umlaut => format!(
            "M{left},{low} L{left},{high} M{right},{low} L{right},{high}",
            left = x - 1.25,
            right = x + 1.25,
            low = y + 0.5,
            high = y + 1.5
        ),
        Mark::Circumflex => format!("M{},{y} L{x},{} L{},{y}", x - 1.25, y + 2.0, x + 1.25),
        Mark::Ring => format!("M{},{} A{x},{},1,1,0,360", x + 1.0, y + 1.0, y + 1.0),
        Mark::Hook(at) => format!("M{at},10 L{},8", at - 0.5),
    };
    let mut letter = base.clone();
    if let Some(mark) = strokes(&path) {
        letter.strokes.extend(mark);
    }
    let reach = letter
        .strokes
        .iter()
        .flatten()
        .map(|point| point[0])
        .fold(width, f32::max);
    letter.advance = reach + GAP;
    letter
}

/// The straight pieces of a path, `None` when it does not read.
fn strokes(path: &str) -> Option<Vec<[[f32; 2]; 2]>> {
    let mut strokes = Vec::new();
    let mut pen: Option<[f32; 2]> = None;
    let mut draw_to = |pen: &mut Option<[f32; 2]>, point: [f32; 2]| {
        if let Some(from) = *pen
            && from != point
        {
            strokes.push([from, point]);
        }
        *pen = Some(point);
    };
    for command in path.split_whitespace() {
        let mut chars = command.chars();
        let kind = chars.next()?;
        let numbers = chars
            .as_str()
            .split(',')
            .map(|number| number.parse::<f32>().ok())
            .collect::<Option<Vec<_>>>()?;
        match (kind, numbers.as_slice()) {
            ('M', &[x, y]) => pen = Some([x, y]),
            ('L', &[x, y]) => draw_to(&mut pen, [x, y]),
            ('A', &[cx, cy, rx, ry, from, to]) => {
                let needed = (to - from).abs() / 360.0 * TURN_PIECES;
                let pieces = (2..=u16::MAX)
                    .find(|pieces| f32::from(*pieces) >= needed)
                    .unwrap_or(u16::MAX);
                for step in 0..=pieces {
                    let angle =
                        (from + (to - from) * f32::from(step) / f32::from(pieces)).to_radians();
                    let point = [cx + rx * angle.cos(), cy + ry * angle.sin()];
                    if step == 0 && pen.is_none() {
                        pen = Some(point);
                    } else {
                        draw_to(&mut pen, point);
                    }
                }
            }
            _ => return None,
        }
    }
    Some(strokes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_path_reads() {
        for &(character, _, path) in SHAPES {
            assert!(strokes(path).is_some(), "{character}");
        }
        let lettering = lettering();
        assert_eq!(
            lettering.letters.len(),
            SHAPES.len() + ACCENTED.len() + RAISED.len()
        );
    }

    #[test]
    fn letters_stand_in_their_cell() {
        let lettering = lettering();
        for character in lettering.numbers.keys() {
            let letter = lettering.letter(lettering.number(*character));
            for [x, y] in letter.strokes.iter().flatten() {
                assert!(
                    (-0.6..=letter.advance).contains(x),
                    "{character}: x {x} of {}",
                    letter.advance
                );
                assert!(
                    (-DESCENT..=f64::from(MARK_HIGH) + 2.5).contains(&f64::from(*y)),
                    "{character}: y {y}"
                );
            }
            assert_eq!(letter.strokes.is_empty(), *character == ' ', "{character}");
        }
    }

    #[test]
    fn a_capital_is_cap_high_and_a_missing_character_is_a_question_mark() {
        let lettering = lettering();
        let h = lettering.letter(lettering.number('H'));
        let top = h.strokes.iter().flatten().map(|p| p[1]).fold(0.0, f32::max);
        assert!((f64::from(top) - CAP_HEIGHT).abs() < f64::EPSILON);
        assert!((h.advance - 8.0).abs() < f32::EPSILON);
        assert_eq!(lettering.number('♠'), lettering.number('?'));
        assert!(!lettering.has('♠') && lettering.has('ž') && lettering.has('Ľ'));
        for character in ['&', '@', 'µ', 'μ', '„', '“', '—', '~', '{', '}', '§', '€'] {
            assert!(lettering.has(character), "{character}");
        }
        // ď is wider than d by its hook.
        let d = lettering.letter(lettering.number('d')).advance;
        assert!(lettering.letter(lettering.number('ď')).advance > d);
    }
}
