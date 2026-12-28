//! KMAC256 and KMACXOF256 of NIST SP 800-185, section 4.
//!
//! The permutation and cSHAKE256 are RustCrypto's `cshake`. What is here is only the standard's framing
//! of the key and the output length, checked against NIST's sample values below.

use cshake::{
    CShake256, CShake256Reader,
    digest::{ExtendableOutput, Update, XofReader},
};
use zeroize::Zeroizing;

const RATE: usize = 136;

/// A number as its big-endian bytes without leading zeros, and the count of them, as `left_encode` and
/// `right_encode` need. Zero is one byte.
fn encode(value: u64) -> ([u8; 9], usize) {
    let length = (8 - value.leading_zeros() as usize / 8).max(1);
    let mut out = [0; 9];
    out[..8].copy_from_slice(&value.to_be_bytes());
    (out, length)
}

fn left_encode(hasher: &mut CShake256, value: u64) -> usize {
    let (bytes, length) = encode(value);
    hasher.update(&[length as u8]);
    hasher.update(&bytes[8 - length..8]);
    1 + length
}

fn right_encode(hasher: &mut CShake256, value: u64) {
    let (bytes, length) = encode(value);
    hasher.update(&bytes[8 - length..8]);
    hasher.update(&[length as u8]);
}

fn reader(key: &[u8], data: &[u8], customization: &str, output_bits: u64) -> CShake256Reader {
    let mut hasher = CShake256::new_with_function_name(b"KMAC", customization.as_bytes());
    // bytepad(encode_string(key), RATE)
    let mut written = left_encode(&mut hasher, RATE as u64);
    written += left_encode(&mut hasher, key.len() as u64 * 8);
    hasher.update(key);
    written += key.len();
    hasher.update(&[0; RATE][..written.next_multiple_of(RATE) - written]);
    hasher.update(data);
    right_encode(&mut hasher, output_bits);
    hasher.finalize_xof()
}

/// `KMAC256(key, data, N * 8, customization)`.
pub(crate) fn kmac256<const N: usize>(key: &[u8], data: &[u8], customization: &str) -> Zeroizing<[u8; N]> {
    let mut out = Zeroizing::new([0; N]);
    reader(key, data, customization, N as u64 * 8).read(&mut *out);
    out
}

/// `KMACXOF256(key, data, ∞, customization)`: as many bytes as are asked for.
pub(crate) fn kmacxof256(key: &[u8], data: &[u8], customization: &str) -> CShake256Reader {
    reader(key, data, customization, 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TAG: &str = "My Tagged Application";

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02X}")).collect()
    }

    /// NIST's key for every sample, and the data of samples 4 and of 5 and 6.
    fn inputs() -> ([u8; 32], [u8; 4], [u8; 200]) {
        (std::array::from_fn(|i| 0x40 + i as u8), [0, 1, 2, 3], std::array::from_fn(|i| i as u8))
    }

    /// <https://csrc.nist.gov/CSRC/media/Projects/Cryptographic-Standards-and-Guidelines/documents/examples/KMAC_samples.pdf>
    #[test]
    fn nist_kmac256_samples_4_to_6() {
        let (key, short, long) = inputs();
        for (data, s, want) in [
            (
                &short[..],
                TAG,
                "20C570C31346F703C9AC36C61C03CB64C3970D0CFC787E9B79599D273A68D2F7F69D4CC3DE9D104A351689F27CF6F5951F0103F33F4F24871024D9C27773A8DD",
            ),
            (
                &long[..],
                "",
                "75358CF39E41494E949707927CEE0AF20A3FF553904C86B08F21CC414BCFD691589D27CF5E15369CBBFF8B9A4C2EB17800855D0235FF635DA82533EC6B759B69",
            ),
            (
                &long[..],
                TAG,
                "B58618F71F92E1D56C1B8C55DDD7CD188B97B4CA4D99831EB2699A837DA2E4D970FBACFDE50033AEA585F1A2708510C32D07880801BD182898FE476876FC8965",
            ),
        ] {
            assert_eq!(hex(&*kmac256::<64>(&key, data, s)), want);
        }
    }

    /// <https://csrc.nist.gov/CSRC/media/Projects/Cryptographic-Standards-and-Guidelines/documents/examples/KMACXOF_samples.pdf>
    #[test]
    fn nist_kmacxof256_samples_4_to_6() {
        let (key, short, long) = inputs();
        for (data, s, want) in [
            (
                &short[..],
                TAG,
                "1755133F1534752AAD0748F2C706FB5C784512CAB835CD15676B16C0C6647FA96FAA7AF634A0BF8FF6DF39374FA00FAD9A39E322A7C92065A64EB1FB0801EB2B",
            ),
            (
                &long[..],
                "",
                "FF7B171F1E8A2B24683EED37830EE797538BA8DC563F6DA1E667391A75EDC02CA633079F81CE12A25F45615EC89972031D18337331D24CEB8F8CA8E6A19FD98B",
            ),
            (
                &long[..],
                TAG,
                "D5BE731C954ED7732846BB59DBE3A8E30F83E77A4BFF4459F2F1C2B4ECEBB8CE67BA01C62E8AB8578D2D499BD1BB276768781190020A306A97DE281DCC30305D",
            ),
        ] {
            let mut out = [0; 64];
            // Read in two parts: the length is not part of the input, unlike KMAC256.
            let mut stream = kmacxof256(&key, data, s);
            stream.read(&mut out[..13]);
            stream.read(&mut out[13..]);
            assert_eq!(hex(&out), want);
        }
    }

    #[test]
    fn a_shorter_kmac_is_not_a_prefix_of_a_longer_one() {
        let (key, data, _) = inputs();
        assert_ne!(kmac256::<32>(&key, &data, "")[..], kmac256::<64>(&key, &data, "")[..32]);
    }
}
