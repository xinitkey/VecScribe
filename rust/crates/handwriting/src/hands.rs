//! Hands for the tests: people who write each in their own way, from neat ones to scrawls. Their letters are drawn here
//! by points and come from no font of the program: those are what the reading compares with.

use vecscribe_geometry::{Point, Stroke};

use crate::simulated::{Chance, Written};
use crate::trace::Xy;

/// Letters as they are written: strokes parted by `|`, each through its points, with a corner at those with a `!`.
/// Small letters are 10 high, capitals 18; the line is at 0 and up is more. Several ways to write a letter are parted by `/`.
const SHAPES: &str = "\
а 9,9 5,10 1,7 1,2 4,0 7,2 9,9! 8,2 10,0 12,2 / 8,8 5,10 1,6 2,1 5,0 8,3 | 8,10 8,0
б 11,18 6,17 2,10 1,3 4,0 8,2 8,8 5,10 2,7 / 9,17 3,14 1,6 3,0 7,0 9,4 7,9 2,8
в 2,3 5,12 7,17 5,18 2,10 1,2 4,0 7,3 6,7 3,8 / 1,0 1,10! 5,10 6,7 2,5! 7,4 7,0 1,0
г 1,7 3,10 5,8 2,2 4,0 7,2 / 1,0 1,10! 7,10
д 8,8 5,10 1,6 2,1 5,0 8,4 9,9! 8,-5 5,-8 3,-5 10,1 / 1,-3 1,0! 9,0! 9,-3 | 2,0 5,10! 8,10! 8,0
е 1,5 8,6 6,10 2,8 1,3 4,0 8,2 / 1,5! 8,5! 7,10 3,10 1,6 2,1 5,0 8,1
ё 1,5 8,6 6,10 2,8 1,3 4,0 8,2 | 3,13 3,14 | 6,13 6,14
ж 1,9 4,5 1,0 | 6,10 6,0 | 11,10 7,5 11,0 / 0,10 12,0 | 12,10 0,0 | 6,10 6,0
з 1,8 4,10 6,8 3,5! 7,3 5,-5 2,-8 0,-5 8,1 / 1,9 5,10 6,7 3,5! 7,3 5,0 1,1
и 1,10 1,2 3,0 7,8 8,10! 8,2 10,0 12,2 / 1,10 1,0! 8,10! 8,0
й 1,10 1,2 3,0 7,8 8,10! 8,2 10,0 12,2 | 2,14 5,12 7,14 / 1,10 1,0! 8,10! 8,0 | 3,13 6,14
к 1,10 1,0 | 7,10 2,5! 7,0 9,1 / 1,10 1,0 | 8,10 1,4 | 3,6 8,0
л 0,1 2,1 6,10! 7,1 9,0 11,2 / 0,0 2,2 3,10! 8,10! 8,0
м 0,1 2,1 5,10! 6,2! 10,10! 11,1 13,0 15,2 / 0,0 1,10! 5,2! 9,10! 10,0
н 1,10 1,0 | 1,5 8,6 | 8,10 8,0 / 1,10 1,0! 1,5 8,5! 8,10! 8,0
о 5,10 1,7 1,2 5,0 9,3 8,8 5,10 / 6,9 2,9 1,3 4,0 8,2 9,7 5,10 3,9
п 1,10 2,9 2,0! 3,7 6,10 8,7 8,1 10,0 12,2 / 1,0 1,10! 8,10! 8,0
р 1,9 2,10 1,-8! 2,6 5,10 9,7 8,2 5,0 2,2 / 1,10 1,-8 | 1,9 6,10 8,6 5,1 1,2
с 8,8 5,10 1,7 1,2 4,0 8,2
т 1,10 2,9 2,0! 3,7 5,10 7,8 7,0! 8,7 10,10 12,8 12,1 14,0 16,2 / 1,10 9,10 | 5,10 5,0
у 1,10 1,6 4,4 8,10! 6,-4 3,-8 1,-5 9,1 / 1,10 4,3 | 8,10 2,-8
ф 6,16 6,-8 | 6,8 2,9 1,3 5,1 6,3 | 6,8 10,9 11,3 7,1 6,3 / 6,9 1,8 1,1 6,1 11,1 11,8 6,9 | 6,17 6,-7
х 0,9 3,10 6,0 9,1 | 9,10 0,0 / 1,10 8,0 | 8,10 1,0
ц 1,10 1,2 3,0 7,8 8,10! 8,1 10,0! 10,-4 8,-3 / 1,10 1,0! 9,0! 9,10 | 9,0 10,0! 10,-4
ч 1,10 1,6 4,5 8,8 8,10! 8,1 10,0 12,2 / 1,10 1,5 8,5 | 8,10 8,0
ш 1,10 1,2 3,0 6,8 7,10! 7,2 9,0 12,8 13,10! 13,2 15,0 17,2 / 1,10 1,0! 12,0! 12,10 | 6.5,10 6.5,0
щ 1,10 1,2 3,0 6,8 7,10! 7,2 9,0 12,8 13,10! 13,1 15,0! 15,-4 13,-3 / 1,10 1,0! 13,0! 13,-4 | 6.5,10 6.5,0 | 12,10 12,0
ъ 0,9 3,10! 3,1 6,0 8,3 6,6 3,5 / 0,10 3,10! 3,0! 8,1 8,5 3,6
ы 1,10 1,1 4,0 6,3 4,6 1,5 | 10,10 10,1 12,0 / 1,10 1,0! 6,1 6,5 1,6 | 9,10 9,0
ь 1,10 1,1 4,0 7,3 5,6 1,5 / 1,10 1,0! 7,1 7,5 1,6
э 1,8 4,10 8,7 8,2 4,0 1,2 | 3,5 8,5
ю 1,10 1,0 | 1,5 5,5 | 9,10 5,7 5,2 9,0 13,3 12,8 9,10 / 1,10 1,0! 1,5 5,5! 5,8 9,10 13,7 12,1 8,0 5,3 5,5
я 9,10 4,10 2,7 5,5 9,5! 9,10! 9,0 | 5,5 1,0 / 0,1 2,1 5,5! 2,7 4,10 9,10! 9,1 11,0
А 0,0 6,18! 12,0 | 2,6 10,6 / 0,1 2,1 8,18! 10,0 12,1 | 3,7 10,7
Б 11,18 2,18! 2,0! 8,0 11,4 8,9 2,10 / 2,18 2,0! 9,0 11,5 8,9 2,9 | 1,18 11,18
В 2,0 2,18! 8,18 9,13 3,10! 10,9 10,1 2,0 / 2,18 2,0 | 1,17 9,17 8,11 2,10! 11,8 10,1 1,0
Г 2,0 2,18! 11,18 / 2,18 2,0 | 0,17 5,18 12,18
Д 0,-4 0,0! 12,0! 12,-4 | 2,0 6,18! 10,18! 10,0 / 5,17 4,3 2,0 0,2 8,0 12,8 9,17 3,18 0,15
Е 11,18 2,18! 2,0! 11,0 | 2,9 9,9 / 10,16 6,18 3,14 7,10! 2,7 2,1 7,0 11,3
Ё 11,18 2,18! 2,0! 11,0 | 2,9 9,9 | 4,21 4,22 | 8,21 8,22
Ж 0,18 6,9 0,0 | 7,18 7,0 | 14,18 8,9 14,0 / 0,18 14,0 | 14,18 0,0 | 7,18 7,0
З 1,16 6,18 9,14 4,10! 10,7 8,1 3,0 0,3
И 2,18 2,0! 11,18! 11,0 / 1,18 1,3 4,0 10,16 11,18! 11,3 13,0
Й 2,18 2,0! 11,18! 11,0 | 4,22 6,20 9,22 / 1,18 1,3 4,0 10,16 11,18! 11,3 13,0 | 4,21 9,22
К 2,18 2,0 | 11,18 2,8 | 4,10 11,0 / 2,18 2,0 | 11,18 3,9! 11,0 13,1
Л 0,0 3,3 4,18! 11,18! 11,0 / 0,1 3,2 8,18! 10,1 12,0
М 1,0 2,18! 7,5! 12,18! 13,0 / 0,1 2,1 5,18! 8,4! 13,18! 14,1 16,0
Н 2,18 2,0 | 11,18 11,0 | 2,9 11,9 / 2,18 2,0! 2,9 11,10! 11,18! 11,0
О 7,18 2,14 1,5 6,0 11,4 12,13 7,18 / 8,17 3,16 1,8 5,0 11,2 12,11 7,18 5,17
П 2,0 2,18! 11,18! 11,0 / 2,18 2,0 | 11,18 11,0 | 1,18 12,18
Р 2,0 2,18! 9,17 9,9 2,8 / 2,18 2,0 | 1,16 7,18 10,13 7,8 2,9
С 11,15 7,18 2,14 2,4 6,0 11,3
Т 0,18 12,18 | 6,18 6,0 / 1,17 1,2 | 6,18 6,2 | 11,18 11,1 | 0,18 12,18
У 1,18 6,8 | 11,18 4,0 1,1 / 1,18 2,11 6,9 11,18! 7,3 3,0 1,3
Ф 7,18 7,0 | 7,15 1,14 1,6 7,5 13,6 13,14 7,15
Х 1,18 11,0 | 11,18 1,0 / 0,17 3,18 8,0 12,1 | 11,18 1,0
Ц 2,18 2,0! 11,0! 11,18 | 11,0 13,0! 13,-4 / 1,18 1,3 4,0 10,14 11,18! 11,1 13,0! 12,-5
Ч 1,18 1,11 5,8 11,10 | 11,18 11,0 / 1,18 2,10 6,9 10,14 11,18! 11,2 13,0
Ш 1,18 1,0! 15,0! 15,18 | 8,18 8,0 / 1,18 1,3 4,0 8,14 9,18! 9,3 12,0 16,14 17,18! 17,2 19,0
Щ 1,18 1,0! 17,0! 17,-4 | 8,18 8,0 | 15,18 15,0 / 1,18 1,3 4,0 8,14 9,18! 9,3 12,0 16,14 17,18! 17,1 19,0! 18,-5
Ъ 0,18 4,18! 4,0! 10,1 11,6 8,9 4,9
Ы 2,18 2,0! 7,1 8,6 6,9 2,9 | 13,18 13,0
Ь 2,18 2,0! 8,1 10,5 7,9 2,9
Э 1,15 5,18 11,13 10,4 5,0 1,3 | 4,9 11,9
Ю 2,18 2,0 | 2,9 6,9 | 11,18 6,13 7,3 11,0 16,5 15,15 11,18
Я 11,0 11,18! 4,17 3,10 11,9 | 7,9 1,0 / 0,1 3,1 7,9! 3,11 4,17 11,18! 11,1 13,0
a 9,9 5,10 1,7 1,2 4,0 7,2 9,9! 8,2 10,0 12,2 / 1,9 5,10 8,7 8,0 | 8,6 3,6 1,3 3,0 8,2
b 1,18 1,0 | 1,6 5,10 9,7 8,1 4,0 1,2 / 1,3 5,13 5,18 2,14 1,2 4,0 8,3 7,9 9,8
c 8,8 5,10 1,7 1,2 4,0 8,2
d 8,8 5,10 1,6 2,1 5,0 8,4 | 8,18 8,0 / 8,8 5,10 1,6 2,1 5,0 8,4 9,18! 8,2 10,0 12,2
e 1,5 8,6 6,10 2,8 1,3 4,0 8,2
f 8,17 5,18 3,14 3,0 | 0,10 7,10 / 1,3 6,13 6,18 3,16 3,-6 5,-6 4,1 8,3
g 8,8 5,10 1,6 2,1 5,0 8,4 | 8,10 8,-5 4,-8 1,-6 / 8,8 5,10 1,6 2,1 5,0 8,4 9,9! 8,-5 5,-8 3,-5 10,1
h 1,18 1,0 | 1,6 5,10 8,7 8,0 / 1,2 5,14 4,18 2,14 1,0! 3,7 6,10 8,7 8,1 10,0
i 2,10 2,0 | 2,14 2,15 / 1,6 3,10! 3,2 5,0 7,2 | 3,14 3,15
j 4,10 4,-5 1,-8 -1,-6 | 4,14 4,15
k 1,18 1,0 | 7,10 1,4 | 3,6 8,0
l 2,18 2,0 / 1,3 6,13 5,18 2,14 2,2 5,0 7,2
m 1,10 1,0! 2,8 5,10 6,7 6,0! 7,8 10,10 12,7 12,0
n 1,10 1,0! 2,7 5,10 8,7 8,0 / 1,8 2,10 2,0! 4,8 7,10 8,7 8,1 10,0 12,2
o 5,10 1,7 1,2 5,0 9,3 8,8 5,10
p 1,10 1,-8 | 1,8 5,10 9,7 8,1 4,0 1,2
q 8,8 5,10 1,6 2,1 5,0 8,3 | 8,10 8,-8
r 1,10 1,0! 2,7 5,10 7,9
s 8,8 5,10 2,8 4,5 7,3 5,0 1,1
t 4,16 4,2 6,0 8,1 | 1,11 8,11
u 1,10 1,3 4,0 8,3 | 8,10 8,0 / 1,10 1,2 3,0 7,8 8,10! 8,2 10,0 12,2
v 1,10 4,0! 8,10
w 1,10 3,0! 6,8! 9,0! 11,10
x 1,10 8,0 | 8,10 1,0
y 1,10 4,2 | 8,10 2,-8 / 1,10 1,3 4,1 8,10! 7,-5 3,-8 1,-5
z 1,10 8,10! 1,0! 8,0
A 0,0 6,18! 12,0 | 2,6 10,6
B 2,0 2,18! 8,18 9,13 3,10! 10,9 10,1 2,0
C 11,15 7,18 2,14 2,4 6,0 11,3
D 2,18 2,0! 9,2 12,9 9,16 2,18
E 11,18 2,18! 2,0! 11,0 | 2,9 9,9
F 11,18 2,18! 2,0 | 2,9 9,9
G 11,15 7,18 2,14 2,4 6,0 11,3 11,8! 7,8
H 2,18 2,0 | 11,18 11,0 | 2,9 11,9
I 3,18 3,0 / 0,18 8,18 | 4,18 4,0 | 0,0 8,0
J 8,18 8,4 5,0 1,3
K 2,18 2,0 | 11,18 2,8 | 4,10 11,0
L 2,18 2,0! 10,0
M 1,0 2,18! 7,5! 12,18! 13,0
N 2,0 2,18! 11,0! 11,18
O 7,18 2,14 1,5 6,0 11,4 12,13 7,18
P 2,0 2,18! 9,17 9,9 2,8
Q 7,18 2,14 1,5 6,0 11,4 12,13 7,18 | 7,5 13,-1
R 2,0 2,18! 9,17 9,10 2,9! 5,9! 11,0
S 11,16 6,18 2,14 6,10 11,5 7,0 1,3
T 0,18 12,18 | 6,18 6,0
U 1,18 1,5 6,0 11,5 11,18
V 0,18 6,0! 12,18
W 0,18 4,0! 8,14! 12,0! 16,18
X 1,18 11,0 | 11,18 1,0
Y 0,18 6,9! 6,0 | 12,18 6,9
Z 1,18 11,18! 1,0! 11,0
1 1,12 6,18! 6,0 / 4,18 4,0
2 1,14 5,18 9,14 6,7 1,0! 10,0 / 1,14 5,18 9,14 5,6 1,1 4,2 10,0
3 1,16 6,18 9,14 4,10! 10,7 8,1 3,0 0,3
4 7,18 1,7! 11,7 | 8,11 8,0 / 1,18 1,9! 9,9 | 9,18 9,0
5 9,18 3,18! 2,10! 7,11 10,6 7,0 1,2 / 3,18 2,10! 7,11 10,6 7,0 1,2 | 3,18 10,18
6 9,17 3,12 1,4 5,0 9,4 7,9 2,7
7 1,18 10,18! 4,0 / 1,17 10,18! 4,0 | 3,9 10,9
8 6,10 2,14 5,18 9,14 6,10 1,5 5,0 10,4 6,10
9 9,13 5,10 1,13 4,18 9,15 8,5 3,0
0 6,18 1,13 1,5 6,0 11,5 11,13 6,18
. 2,0 2.3,0.3
, 3,1 3,0 1,-4
; 3,9 3,10 | 3,1 3,0 1,-4
: 2,1 2,2 | 2,9 2,10
! 2,18 2,5 | 2,0 2,1
? 1,14 4,18 8,14 5,9 4,5 | 4,0 4,1
- 1,6 7,6
– 0,6 11,6
— 0,6 18,6
( 5,20 1,12 1,4 5,-4
) 1,20 5,12 5,4 1,-4
« 5,10 1,6! 5,2 | 10,10 6,6! 10,2
» 1,10 5,6! 1,2 | 6,10 10,6! 6,2
\" 1,18 1,13 | 5,18 5,13
' 1,18 1,13
/ 8,20 0,-3
| 2,20 2,-4
[ 5,20 1,20! 1,-3! 5,-3
] 1,20 5,20! 5,-3! 1,-3
{ 6,20 3,17 3,11 1,8! 3,5 3,-1 6,-4
} 1,20 4,17 4,11 6,8! 4,5 4,-1 1,-4
+ 6,12 6,2 | 1,7 11,7
= 1,9 10,9 | 1,5 10,5
× 1,11 9,3 | 9,11 1,3
÷ 1,7 11,7 | 6,11 6,12 | 6,2 6,3
± 6,14 6,5 | 1,9 11,9 | 1,2 11,2
* 5,18 5,10 | 1,16 9,12 | 9,16 1,12
< 9,12 1,7! 9,2
> 1,12 9,7! 1,2
≤ 9,13 1,8! 9,4 | 1,1 9,1
≥ 1,13 9,8! 1,4 | 1,1 9,1
≠ 1,9 10,9 | 1,5 10,5 | 8,13 3,1
≈ 1,9 4,11 7,8 10,10 | 1,5 4,7 7,4 10,6
% 11,18 1,0 | 3,18 1,15 3,12 5,15 3,18 | 9,6 7,3 9,0 11,3 9,6
№ 1,0 1,18! 9,0! 9,18 | 14,10 11,8 13,5 16,7 14,10 | 11,2 16,2
° 3,18 1,16 3,14 5,16 3,18
& 11,0 3,12 5,17 8,14 1,5 3,0 8,1 11,7
@ 10,6 7,9 5,5 8,4 10,9! 11,4 14,7 12,13 5,14 1,8 3,1 9,-1 13,1
# 5,17 2,1 | 10,17 7,1 | 1,12 12,12 | 0,6 11,6
₽ 3,0 3,18! 10,17 10,10 1,9 | 1,5 8,5
$ 10,15 5,16 2,13 9,6 6,2 1,3 | 6,19 5,-1
→ 0,7 13,7 | 9,11 13,7! 9,3
~ 0,6 3,8 7,5 10,7
_ 0,-2 11,-2
";

/// A hand: how somebody writes, always.
#[derive(Debug, Clone)]
pub(crate) struct Hand {
    /// 0 is neat, 1 is a scrawl.
    pub(crate) hasty: f64,
    seed: u64,
    /// Millimetres small letters are high.
    pub(crate) high: f64,
    /// Capitals are so much higher than they should be, and letters so much wider.
    tall: f64,
    wide: f64,
    slant: f64,
    /// Millimetres.
    pub(crate) pen: f64,
    /// What the ink gives back of the light.
    pub(crate) ink: f64,
    /// How much the pen is pressed now more, now less, a share.
    pub(crate) pressed: f64,
    /// Millimetres the hand trembles.
    trembles: f64,
}

impl Hand {
    /// Somebody who is so hasty; everybody has a number.
    pub(crate) fn of(hasty: f64, seed: u64) -> Self {
        let mut chance = Chance::new(seed.wrapping_mul(0x51_7cc1).wrapping_add(77));
        let mut between = |least: f64, most: f64| least + (most - least) * (chance.next() + 1.0) / 2.0;
        // a hasty hand is farther from the usual in everything
        let usual = 0.4 + 0.6 * hasty;
        Self {
            hasty,
            seed,
            high: between(3.6 - 1.6 * usual, 4.0 + 1.0 * usual),
            tall: between(1.0 - 0.25 * usual, 1.0 + 0.2 * usual),
            wide: between(1.0 - 0.35 * usual, 1.0 + 0.35 * usual),
            slant: between(-0.3 * usual, 0.75 * usual),
            pen: between(0.35, 0.5 + 0.35 * usual),
            ink: between(0.12, 0.3 + 0.3 * usual),
            pressed: between(0.0, 0.5 * usual),
            trembles: between(0.0, 0.13 * hasty),
        }
    }

    /// The same hand writing larger.
    pub(crate) fn larger(self, times: f64) -> Self {
        Self { high: self.high * times, ..self }
    }

    /// The letters of a sheet, each in the middle of a room so wide.
    pub(crate) fn write(&self, places: &[(char, f64, f64)], room: f64) -> Vec<Written> {
        let mut chance = Chance::new(self.seed ^ 0xabcd);
        let mut out = Vec::new();
        for &(ch, x, stands) in places {
            let shape = SHAPES.lines().find(|l| l.starts_with(ch) && l[ch.len_utf8()..].starts_with(' '));
            let ways: Vec<&str> = shape.map(|l| l[ch.len_utf8() + 1..].split(" / ").collect()).unwrap_or_default();
            if ways.is_empty() {
                continue;
            }
            // the same letter is always written the same way by one hand
            let mut way = Chance::new(self.seed.wrapping_mul(31).wrapping_add(u64::from(u32::from(ch))));
            let way = ways[((way.next() + 1.0) / 2.0 * ways.len() as f64) as usize % ways.len()];
            let strokes: Vec<Vec<Xy>> = way.split(" | ").map(|s| self.stroke(s, &mut chance)).collect();
            out.push(self.placed(ch, strokes, (x, stands), room, &mut chance));
        }
        out
    }

    /// A stroke through its points, each of them missed a little.
    fn stroke(&self, points: &str, chance: &mut Chance) -> Vec<Xy> {
        let miss = 0.15 + 0.95 * self.hasty.powf(1.3);
        let mut parts: Vec<Vec<Xy>> = vec![Vec::new()];
        // the ends are missed more: rings stay open and lines run over others
        let words: Vec<&str> = points.split(' ').collect();
        for (n, word) in words.iter().enumerate() {
            let corner = word.ends_with('!');
            let (x, y) = word.trim_end_matches('!').split_once(',').expect("two numbers");
            let by = if n == 0 || n + 1 == words.len() { 1.3 * miss } else { miss };
            let by = if words.len() == 2 && word.len() < 6 && !points.contains("18") { by.min(1.0) } else { by };
            let p = (
                x.parse::<f64>().expect("a number") + by * chance.next(),
                y.parse::<f64>().expect("a number") + by * chance.next(),
            );
            parts.last_mut().expect("there is one").push(p);
            // a hasty hand does not stop at every corner
            if corner && chance.next() > 1.2 * self.hasty - 1.0 {
                parts.push(vec![p]);
            }
        }
        let mut out: Vec<Xy> = Vec::new();
        for part in parts.iter().filter(|p| p.len() > 1) {
            let at = |i: isize| part[i.clamp(0, part.len() as isize - 1) as usize];
            for i in 0..part.len() as isize - 1 {
                let (a, b, c, d) = (at(i - 1), at(i), at(i + 1), at(i + 2));
                for t in (0..8).map(|t| f64::from(t) / 8.0) {
                    let on = |a: f64, b: f64, c: f64, d: f64| {
                        b + 0.5 * t * ((c - a) + t * ((2.0 * a - 5.0 * b + 4.0 * c - d) + t * (3.0 * (b - c) + d - a)))
                    };
                    out.push((on(a.0, b.0, c.0, d.0), on(a.1, b.1, c.1, d.1)));
                }
            }
            out.push(part[part.len() - 1]);
        }
        out
    }

    fn placed(&self, ch: char, strokes: Vec<Vec<Xy>>, (x, stands): Xy, room: f64, chance: &mut Chance) -> Written {
        let hasty = self.hasty;
        let size = self.high / 10.0 * (1.0 + (0.05 + 0.2 * hasty) * chance.next());
        let (wide, slant) = (self.wide * (1.0 + 0.15 * hasty * chance.next()), self.slant + 0.15 * hasty * chance.next());
        let turn = 0.15 * hasty * chance.next();
        let tall = if ch.is_lowercase() { 1.0 } else { self.tall };
        let shaped = |&(x, y): &Xy| {
            let (x, y) = (x * wide * size + slant * y * size, -y * tall * size);
            (x * turn.cos() - y * turn.sin(), x * turn.sin() + y * turn.cos())
        };
        let mut strokes: Vec<Vec<Xy>> = strokes.iter().map(|s| s.iter().map(shaped).collect()).collect();
        let xs = || strokes.iter().flatten().map(|p| p.0);
        let (from, to) = (xs().fold(f64::INFINITY, f64::min), xs().fold(f64::NEG_INFINITY, f64::max));
        // nobody writes on over the next letter
        let narrow = ((room - 1.5) / (to - from).max(0.1)).min(1.0);
        let free = (room - (to - from) * narrow - 1.0).max(0.0) / 2.0;
        let left = x + room / 2.0 - (from + to) / 2.0 * narrow + chance.next() * free.min(0.8 + 2.5 * hasty);
        let line = stands + (0.25 + 0.8 * hasty) * chance.next();
        let (a, b, c) = (3.0 * chance.next(), 3.0 * chance.next(), 1.0 + 0.3 * chance.next());
        for p in strokes.iter_mut().flatten() {
            let (x, y) = (left + p.0 * narrow, line + p.1 * narrow);
            let shake =
                |along: f64, by: f64| self.trembles * ((3.1 * c * along + by).sin() + 0.6 * (7.3 * c * along + 2.0 * by).sin());
            *p = (x + shake(y, a), y + shake(x, b));
        }
        let strokes = strokes.into_iter().map(|s| s.into_iter().map(|(x, y)| Point::new(x, y)).collect::<Stroke>()).collect();
        Written { ch, strokes, stands: line }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Sheet;

    #[test]
    fn every_letter_of_the_sheets_can_be_written() {
        for sheet in [Sheet::Russian, Sheet::Signs, Sheet::Latin] {
            let places: Vec<(char, f64, f64)> = sheet.cells().iter().map(|c| (c.ch, 0.0, 0.0)).collect();
            let letters = Hand::of(0.0, 1).write(&places, 15.0);
            assert_eq!(letters.iter().map(|l| l.ch).collect::<String>(), sheet.characters());
        }
    }
}
