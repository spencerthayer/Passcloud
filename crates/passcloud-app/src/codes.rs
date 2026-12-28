//! Display components that are drawn (data architecture 3): QR codes, barcodes, strength meters and charts.
//! All are made here, on the device. Each also reads as text, for the terminal.

use qrcodegen::{QrCode, QrCodeEcc};
use serde::Serialize;

/// Modules of blank around a QR code, and of a barcode.
const QR_QUIET: i32 = 4;
const BAR_QUIET: usize = 10;

/// The widths of bar, space, bar, space, bar, space of each Code 128 symbol: 0 to 102 are values, 103 to 105
/// start the code sets, and the last is the stop, with one more bar.
const CODE128: [&str; 107] = [
    "212222", "222122", "222221", "121223", "121322", "131222", "122213", "122312", "132212", "221213", "221312",
    "231212", "112232", "122132", "122231", "113222", "123122", "123221", "223211", "221132", "221231", "213212",
    "223112", "312131", "311222", "321122", "321221", "312212", "322112", "322211", "212123", "212321", "232121",
    "111323", "131123", "131321", "112313", "132113", "132311", "211313", "231113", "231311", "112133", "112331",
    "132131", "113123", "113321", "133121", "313121", "211331", "231131", "213113", "213311", "213131", "311123",
    "311321", "331121", "312113", "312311", "332111", "314111", "221411", "431111", "111224", "111422", "121124",
    "121421", "141122", "141221", "112214", "112412", "122114", "122411", "142112", "142211", "241211", "221114",
    "413111", "241112", "134111", "111242", "121142", "121241", "114212", "124112", "124211", "411212", "421112",
    "421211", "212141", "214121", "412121", "111143", "111341", "131141", "114113", "114311", "411113", "411311",
    "113141", "114131", "311141", "411131", "211412", "211214", "211232", "2331112",
];
const START_B: usize = 104;

/// A QR code or barcode: rows of `1` for dark and `0` for light, the blank margin included. A barcode has one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Code {
    pub kind: &'static str,
    pub rows: Vec<String>,
}

impl Drop for Code {
    fn drop(&mut self) {
        self.rows.iter_mut().for_each(zeroize::Zeroize::zeroize);
    }
}

impl Code {
    /// `None` for text too long to fit.
    pub fn qr(text: &str) -> Option<Self> {
        let code = QrCode::encode_text(text, QrCodeEcc::Medium).ok()?;
        let rows = (-QR_QUIET..code.size() + QR_QUIET)
            .map(|y| {
                (-QR_QUIET..code.size() + QR_QUIET).map(|x| if code.get_module(x, y) { '1' } else { '0' }).collect()
            })
            .collect();
        Some(Self { kind: "qr", rows })
    }

    /// Code 128, set B: printable ASCII, up to 64 characters.
    pub fn barcode(text: &str) -> Option<Self> {
        let values: Vec<usize> =
            text.bytes().map(|b| (b' '..=b'~').contains(&b).then(|| usize::from(b - b' '))).collect::<Option<_>>()?;
        if values.is_empty() || values.len() > 64 {
            return None;
        }
        let check = values.iter().enumerate().fold(START_B, |sum, (at, v)| sum + (at + 1) * v) % 103;
        let mut row = "0".repeat(BAR_QUIET);
        for symbol in std::iter::once(START_B).chain(values).chain([check, CODE128.len() - 1]) {
            for (at, width) in CODE128[symbol].bytes().enumerate() {
                let module = if at % 2 == 0 { "1" } else { "0" };
                row.push_str(&module.repeat(usize::from(width - b'0')));
            }
        }
        row.push_str(&"0".repeat(BAR_QUIET));
        Some(Self { kind: "barcode", rows: vec![row] })
    }

    /// The code in block characters, two rows of modules to a line of a QR code. The light modules are the
    /// filled ones, which is how it looks right on a dark terminal.
    pub fn lines(&self) -> Vec<String> {
        if self.kind == "barcode" {
            let line: String = self.rows[0].chars().map(|c| if c == '1' { ' ' } else { '█' }).collect();
            return vec![line; 3];
        }
        self.rows
            .chunks(2)
            .map(|pair| {
                let low = pair.get(1).map(|row| row.as_bytes());
                pair[0]
                    .bytes()
                    .enumerate()
                    .map(|(x, top)| match (top == b'1', low.is_some_and(|row| row[x] == b'1')) {
                        (false, false) => '█',
                        (false, true) => '▀',
                        (true, false) => '▄',
                        (true, true) => ' ',
                    })
                    .collect()
            })
            .collect()
    }
}

/// How strong a password looks, for a meter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Meter {
    /// Out of 100.
    pub percent: u8,
    pub word: &'static str,
    pub bits: u32,
    /// `ok`, `warn` or `bad`.
    pub tone: &'static str,
}

/// Bits that fill the meter.
const FULL_BITS: u32 = 128;

impl Meter {
    /// `least` is what the vault's policy asks of a password.
    pub fn of(password: &str, least: u32) -> Self {
        let bits = passcloud_core::password_bits(password) as u32;
        let (word, tone) = match bits {
            b if b < least / 2 => ("very weak", "bad"),
            b if b < least => ("weak", "bad"),
            b if b < least + 30 => ("fair", "warn"),
            b if b < FULL_BITS => ("strong", "ok"),
            _ => ("very strong", "ok"),
        };
        Self { percent: (bits.min(FULL_BITS) * 100 / FULL_BITS) as u8, word, bits, tone }
    }

    /// `██████░░░░ strong, about 90 bits`.
    pub fn line(&self) -> String {
        let full = usize::from(self.percent).div_ceil(10);
        format!("{}{} {}, about {} bits", "█".repeat(full), "░".repeat(10 - full), self.word, self.bits)
    }
}

/// Numbers to draw: a sparkline or a bar chart, each value with what it is of.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Chart {
    /// `sparkline` or `chart`.
    pub kind: &'static str,
    pub points: Vec<(String, f64)>,
}

impl Chart {
    fn range(&self) -> (f64, f64) {
        let all = self.points.iter().map(|p| p.1);
        (all.clone().fold(f64::INFINITY, f64::min), all.fold(f64::NEG_INFINITY, f64::max))
    }

    /// `▁▃▅█ 12 → 40` for a sparkline, a bar on each line for a chart.
    pub fn lines(&self) -> Vec<String> {
        let (low, high) = self.range();
        if self.kind == "sparkline" {
            let marks = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
            let line: String = self
                .points
                .iter()
                .map(|(_, v)| marks[if high > low { ((v - low) / (high - low) * 7.0).round() as usize } else { 3 }])
                .collect();
            let (first, last) = (self.points.first().map_or(0.0, |p| p.1), self.points.last().map_or(0.0, |p| p.1));
            return vec![format!("{line} {first} → {last}")];
        }
        let most = high.abs().max(low.abs()).max(f64::MIN_POSITIVE);
        self.points
            .iter()
            .map(|(label, v)| format!("{label:<10} {} {v}", "█".repeat((v.abs() / most * 20.0).round() as usize)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_128_has_its_symbols_and_check_digit() {
        // Every symbol is eleven modules wide, the stop thirteen, and no two are alike.
        let widths = |s: &str| s.bytes().map(|b| usize::from(b - b'0')).sum::<usize>();
        assert!(CODE128[..106].iter().all(|s| widths(s) == 11) && widths(CODE128[106]) == 13);
        assert_eq!(CODE128.iter().collect::<std::collections::BTreeSet<_>>().len(), 107);
        // The worked example "PJJ123C" checks as 54 after start A, and so as 55 after start B.
        let values: Vec<usize> = "PJJ123C".bytes().map(|b| usize::from(b - b' ')).collect();
        assert_eq!(values.iter().enumerate().fold(START_B, |sum, (at, v)| sum + (at + 1) * v) % 103, 55);
        let code = Code::barcode("PJJ123C").unwrap();
        assert_eq!(code.rows[0].len(), 2 * BAR_QUIET + 9 * 11 + 13);
        assert!(Code::barcode("é").is_none() && Code::barcode("").is_none());
    }

    #[test]
    fn a_qr_code_is_square_with_a_quiet_zone() {
        let code = Code::qr("otpauth://totp/x?secret=GEZDGNBV").unwrap();
        let size = code.rows.len();
        assert!(size >= 21 + 8 && code.rows.iter().all(|row| row.len() == size));
        assert!(code.rows[..4].iter().all(|row| !row.contains('1')));
        // The finder pattern in the corner.
        assert_eq!(&code.rows[4][4..11], "1111111");
        assert_eq!(code.lines().len(), size.div_ceil(2));
        assert!(Code::qr(&"x".repeat(5000)).is_none());
    }
}
