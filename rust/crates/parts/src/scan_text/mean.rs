//! The mean, calculated exactly and rounded once.

/// Bits of a limb.
const BITS: usize = 32;
/// Bits below the least float, so that the quotient can be rounded.
const SPARE: usize = 64;
/// All bits of a float, the spare ones, and those of a sum.
const LIMBS: usize = (SPARE + 1074 + 1024) / BITS + 2;
/// The bits of a mantissa.
const MANTISSA: usize = 53;

/// `statistics.mean` of finite numbers.
pub(super) fn mean(values: &[f64]) -> Option<f64> {
    let count = u32::try_from(values.len()).ok().filter(|&count| count > 0)?;
    let mut limbs = [0_i64; LIMBS];
    for &value in values {
        add(&mut limbs, value);
    }
    let (negative, limbs) = magnitude(limbs);
    let mut quotient = [0_u32; LIMBS];
    let mut rest = 0;
    for (limb, out) in limbs.iter().zip(&mut quotient).rev() {
        let value = rest << BITS | u64::from(*limb);
        *out = low(value / u64::from(count));
        rest = value % u64::from(count);
    }
    let value = rounded(&quotient, rest > 0);
    Some(if negative { -value } else { value })
}

/// Adds a number to the sum; its least bit stands [`SPARE`] bits above the lowest.
fn add(limbs: &mut [i64; LIMBS], value: f64) {
    let bits = value.to_bits();
    let exponent = usize::try_from(bits >> 52 & 0x7ff).unwrap_or(0);
    let fraction = bits & ((1 << 52) - 1);
    let mantissa = if exponent > 0 { fraction | 1 << 52 } else { fraction };
    let at = SPARE + exponent.saturating_sub(1);
    let mut shifted = u128::from(mantissa) << (at % BITS);
    for limb in &mut limbs[at / BITS..] {
        if shifted == 0 {
            break;
        }
        let part = i64::from(shifted as u32);
        *limb += if value.is_sign_negative() { -part } else { part };
        shifted >>= BITS;
    }
}

/// Whether the sum is below nought, and its bits without the sign.
fn magnitude(limbs: [i64; LIMBS]) -> (bool, [u32; LIMBS]) {
    let carried = |sign: i64| {
        let mut carry = 0;
        let out = limbs.map(|limb| {
            let sum = sign * limb + carry;
            carry = sum >> BITS;
            sum as u32
        });
        (carry < 0, out)
    };
    let (negative, out) = carried(1);
    (negative, if negative { carried(-1).1 } else { out })
}

/// The nearest float, halves to the even one; `more`: there is something behind the lowest bit.
fn rounded(limbs: &[u32; LIMBS], more: bool) -> f64 {
    let bit = |at: usize| limbs[at / BITS] >> (at % BITS) & 1;
    let Some(top) = limbs.iter().rposition(|&limb| limb > 0) else { return 0.0 };
    let length = top * BITS + (u32::BITS - limbs[top].leading_zeros()) as usize;
    let lowest = length.saturating_sub(MANTISSA).max(SPARE);
    let mut mantissa = (lowest..length.max(lowest)).rev().fold(0_u64, |value, at| value << 1 | u64::from(bit(at)));
    let sticky = more || (0..lowest - 1).any(|at| bit(at) == 1);
    if bit(lowest - 1) == 1 && (sticky || mantissa & 1 == 1) {
        mantissa += 1;
    }
    let exponent = (lowest - SPARE) as u64;
    // a mantissa that has overflown carries into the exponent
    let bits = if mantissa < 1 << 52 { mantissa } else { (exponent << 52) + mantissa };
    f64::from_bits(bits)
}

fn low(value: u64) -> u32 {
    value as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounded_once() {
        assert_eq!(mean(&[]), None);
        assert_eq!(mean(&[1.0]), Some(1.0));
        assert_eq!(mean(&[0.1; 3]), Some(0.1));
        assert_eq!(mean(&[0.1, 0.2, 0.3]), Some(0.2));
        assert_eq!(mean(&[1e16, 1.0, -1e16]), Some(1.0 / 3.0));
        assert_eq!(mean(&[-1.0, 1.0]), Some(0.0));
        assert_eq!(mean(&[-1.5, -2.5]), Some(-2.0));
        assert_eq!(mean(&[-0.0]), Some(0.0));
    }

    /// Numbers whose mean `statistics.mean` of Python rounds otherwise than their sum divided by their count.
    const OF_PYTHON: [(&[u64], u64); 24] = [
        (
            &[0xc08dc399ea8c3a5e, 0x40819b4cfe00e164, 0x408b340cd4148e56, 0x407bae99ebd34d00, 0xc341c37937e08000],
            0xc31c6bf52633fd1c,
        ),
        (
            &[
                0x19b8cb96479a4149,
                0x3fb999999999999a,
                0x4341c37937e08000,
                0x3fd3333333333333,
                0x3ff0000000000000,
                0x3ff0000000000000,
            ],
            0x4317af4c4a80aaac,
        ),
        (
            &[
                0x3ff0000000000000,
                0xc0778524579e185c,
                0x4008000000000000,
                0x408db6e81c7d6c2a,
                0x3fc999999999999a,
                0xc08acc8192f6027e,
                0x4076d94e706ddabc,
            ],
            0x4028c9e644e3967c,
        ),
        (&[0x4084d6d75f6ef1a4, 0xa764ad061dca9187, 0x4341c37937e08000, 0x4008000000000000], 0x4321c37937e0814f),
        (
            &[
                0x40735e60d2e9a478,
                0x3fc999999999999a,
                0x0000000000000001,
                0xc0015117bc6e35ad,
                0x406d03cb11cc21b8,
                0x40667ef29074e3b0,
                0xc0854446bb0c6eb4,
            ],
            0x4016901d33d804ff,
        ),
        (&[0xc087bd6f76b543cb, 0x000059a5063db36a, 0xc076dae50630b94c], 0xc07771ebfbde6af6),
        (
            &[
                0xc08eb134bec042c9,
                0xc341c37937e08000,
                0xc08695837fa3122b,
                0x3fd3333333333333,
                0x0000000000000001,
                0x3fd3333333333333,
                0x4081e9f467706822,
            ],
            0xc3144d1cd2252719,
        ),
        (
            &[0x000008d297c245f8, 0xc029c218e1777b40, 0x3fb999999999999a, 0x3fb999999999999a, 0x84ecfa17c1e2991e],
            0xc004495b95a743e1,
        ),
        (
            &[0xc341c37937e08000, 0x40653de67a037b10, 0x40896781ad41ac14, 0x3fd3333333333333, 0x3fd3333333333333],
            0xc31c6bf52633fced,
        ),
        (
            &[0xc00d4b5567b30800, 0x015e4421f011bbc6, 0x3fd3333333333333, 0x3fd3333333333333, 0x4076a08004097cbc],
            0x4051f2cf28a959d1,
        ),
        (
            &[0x3ff0000000000000, 0xc0830e3d6fed65cd, 0x9fd5d8e4693b1995, 0x4341c37937e08000, 0x3fd3333333333333],
            0x431c6bf52633fe19,
        ),
        (
            &[0xc08235cf41f85ddf, 0x872b1193471add69, 0x4087f61d99e09bd6, 0xc341c37937e08000, 0x40671c8745038968],
            0xc31c6bf52633fed9,
        ),
        (
            &[
                0xc07f2404874f78d3,
                0xc08855e56025e1be,
                0x3fb999999999999a,
                0xb782633e3fdb1e71,
                0x3fd3333333333333,
                0xc341c37937e08000,
            ],
            0xc317af4c4a80adfe,
        ),
        (
            &[
                0x407262ffb3d1e398,
                0x2c94b34dabe5a799,
                0x4008000000000000,
                0x3fd3333333333333,
                0x008c96e723f683f9,
                0x3fd3333333333333,
            ],
            0x4048d0cc6739fc42,
        ),
        (
            &[
                0x3fc999999999999a,
                0xc055833c489b6af0,
                0x3fb999999999999a,
                0xadbff722f22e74b6,
                0xc08e7b7309088c99,
                0x4087e8e9dadb66b0,
                0x0000000000000001,
            ],
            0xc04525ce6fa98b26,
        ),
        (&[0xc061bcecd3b50998, 0x3fc999999999999a, 0x0000000000000001, 0xc082a93258f708b7], 0xc06716d3f44ab183),
        (&[0x4074b83440aabeb8, 0x4341c37937e08000, 0xc08a4402a25c8d6a, 0x407d79ff20055558], 0x4321c37937e07fed),
        (
            &[0x406cd32fcabed7a8, 0x408175edeaf1a2ba, 0xbce1938ac8608f7f, 0x3fb999999999999a, 0x3ff0000000000000],
            0x4063c2d221f1b78d,
        ),
        (&[0x000007fbd6d913a0, 0x40850a164e98c3cc, 0xc341c37937e08000], 0xc327af4c4a80a8ea),
        (
            &[0x3fb999999999999a, 0xa4ad2f268fe3c111, 0x3ff0000000000000, 0xc08984be84222352, 0x40812cbf106f86b6],
            0xc04a97087c78ff64,
        ),
        (
            &[
                0x408335233fa4dfb2,
                0x3fb999999999999a,
                0xc0726558c99b1034,
                0x3fd3333333333333,
                0x40882583a20fce30,
                0x40767cdc4c079ebc,
                0x4008000000000000,
            ],
            0x406a00eb55c8170e,
        ),
        (
            &[
                0xefa22b684ef594ff,
                0x001b3786e4bc7270,
                0x6f72aa23579b4faa,
                0x842e2df3c790a77f,
                0xef5585ee99170a72,
                0xd681a87851410e3c,
            ],
            0xef760319cbb92f27,
        ),
        (
            &[0x4341c37937e08000, 0x03107f565dd55e5a, 0x21912beb8827031c, 0xc0766f34e1013c82, 0xc077c4bbbd9d389c],
            0x431c6bf52633fdb1,
        ),
        (
            &[0x0e3ed21b69ce9c4b, 0x3ff0000000000000, 0x26099f90022cade7, 0x07a0e748d6f9683d, 0x4341c37937e08000],
            0x431c6bf526340001,
        ),
    ];

    #[test]
    fn as_python_has_it() {
        for (values, want) in OF_PYTHON {
            let values: Vec<f64> = values.iter().map(|&bits| f64::from_bits(bits)).collect();
            assert_eq!(mean(&values).map(f64::to_bits), Some(want), "{values:?}");
        }
    }

    #[test]
    fn very_large_and_very_small_ones() {
        let least = f64::from_bits(1);
        assert_eq!(mean(&[f64::MAX, f64::MAX]), Some(f64::MAX));
        assert_eq!(mean(&[f64::MAX, -f64::MAX, 3.0]), Some(1.0));
        assert_eq!(mean(&[least, least, least]), Some(least));
        // a half goes to the even one
        assert_eq!(mean(&[least, 0.0]), Some(0.0));
        assert_eq!(mean(&[least, least * 2.0]), Some(least * 2.0));
        assert_eq!(mean(&[f64::MIN_POSITIVE, f64::MIN_POSITIVE]), Some(f64::MIN_POSITIVE));
    }
}
