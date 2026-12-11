//! Numbers as shown (`Numbers`: decimal and grouping separators, percent, after the format of the system's
//! region) and weights and lengths of yarn as shown and typed (`Units`: grams and meters, or ounces and yards,
//! `Settings::measure`). The data stays metric; only the forms and the screens convert.

const GRAMS_PER_OUNCE: f64 = 28.349_523_125;
const METERS_PER_YARD: f64 = 0.9144;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Units {
    /// Ounces and yards instead of grams and meters.
    pub imperial: bool,
    /// German writes "1,5".
    pub decimal_comma: bool,
}

impl Units {
    /// Grams as shown: whole grams, or ounces with one decimal; a bit of yarn is at least "0.1" oz.
    pub fn weight(self, grams: u32) -> String {
        if !self.imperial {
            return grams.to_string();
        }
        let mut tenths = to_units(f64::from(grams) * 10.0 / GRAMS_PER_OUNCE);
        if grams > 0 {
            tenths = tenths.max(1);
        }
        self.tenths(tenths)
    }

    /// Meters as shown: whole meters or yards.
    pub fn length(self, meters: u32) -> String {
        if self.imperial {
            to_units(f64::from(meters) / METERS_PER_YARD).to_string()
        } else {
            meters.to_string()
        }
    }

    /// Grams from a typed weight up to `max` grams as shown (`weight(max)`): whole grams, or ounces with
    /// at most one decimal. Ounces just above `max` (from rounding) become `max`.
    pub fn parse_weight(self, text: &str, max: u32) -> Option<u32> {
        let n = parse_decimal(text)?;
        if !self.imperial {
            return (n.fract() == 0.0 && n <= f64::from(max)).then_some(n as u32);
        }
        let max_tenths = to_units(f64::from(max) * 10.0 / GRAMS_PER_OUNCE);
        (decimals(text) <= 1 && to_units(n * 10.0) <= max_tenths)
            .then(|| to_units(n * GRAMS_PER_OUNCE).min(max))
    }

    /// Meters from a typed length in whole meters or yards, up to `max` meters as shown.
    pub fn parse_length(self, text: &str, max: u32) -> Option<u32> {
        let n = parse_decimal(text)?;
        if n.fract() != 0.0 {
            return None;
        }
        if !self.imperial {
            return (n <= f64::from(max)).then_some(n as u32);
        }
        (n <= f64::from(to_units(f64::from(max) / METERS_PER_YARD)))
            .then(|| to_units(n * METERS_PER_YARD).min(max))
    }

    /// The typed weight in grams, or `known` exactly if the text shows it unchanged (e.g. 50 g are
    /// "1.8" oz, which would come back as 51 g).
    pub fn weight_or(self, text: &str, max: u32, known: Option<u32>) -> Option<u32> {
        match known {
            Some(grams) if text.trim() == self.weight(grams) => Some(grams),
            _ => self.parse_weight(text, max),
        }
    }

    /// The typed length in meters, or `known` exactly if the text shows it unchanged.
    pub fn length_or(self, text: &str, max: u32, known: Option<u32>) -> Option<u32> {
        match known {
            Some(meters) if text.trim() == self.length(meters) => Some(meters),
            _ => self.parse_length(text, max),
        }
    }

    fn tenths(self, tenths: u32) -> String {
        let text = if tenths.is_multiple_of(10) {
            (tenths / 10).to_string()
        } else {
            format!("{}.{}", tenths / 10, tenths % 10)
        };
        if self.decimal_comma {
            text.replace('.', ",")
        } else {
            text
        }
    }
}

/// How numbers are written: in the language picked in the app, or after the system's format locale (English with
/// region Germany writes "1.234,5" and "45 %"). Fields are filled without grouping, so what is typed back stays
/// a number (`parse_decimal`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Numbers {
    pub decimal_comma: bool,
    /// Between groups of three digits; `None` for none.
    pub grouping: Option<char>,
    /// Grouped from this many digits: 4 ("1,234"), or 5 where "1234" stays together (Spanish, Polish).
    pub group_from: usize,
    pub percent: Percent,
}

/// Where the percent sign goes.
// Only Android reads the system's format (`from_samples`); the desktop follows the language.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Percent {
    /// "45%"
    After,
    /// "45 %", with a no-break space.
    Spaced,
    /// "%45" (Turkish)
    Before,
}

impl Numbers {
    pub const ENGLISH: Numbers = Numbers {
        decimal_comma: false,
        grouping: Some(','),
        group_from: 4,
        percent: Percent::After,
    };
    pub const GERMAN: Numbers = Numbers {
        decimal_comma: true,
        grouping: Some('.'),
        group_from: 4,
        percent: Percent::Spaced,
    };

    /// The format from samples of the system (Android: ICU for the format locale): its decimal and grouping
    /// separators, and how it writes 1234, 12345 and 45 %. Digits other than ASCII (Arabic) give English,
    /// since the app shows ASCII digits.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub fn from_samples(
        decimal: char,
        grouping: char,
        four: &str,
        five: &str,
        percent: &str,
    ) -> Numbers {
        if !(decimal == '.' || decimal == ',') || !five.contains("12") || !percent.contains("45") {
            return Numbers::ENGLISH;
        }
        // A space of any width becomes a no-break space, which every font has.
        let grouping = if grouping.is_whitespace() {
            '\u{a0}'
        } else {
            grouping
        };
        let grouped = |sample: &str| {
            sample.chars().count() > sample.chars().filter(char::is_ascii_digit).count()
        };
        let percent = percent.trim();
        Numbers {
            decimal_comma: decimal == ',',
            grouping: (grouped(five) && grouping != decimal).then_some(grouping),
            group_from: if grouped(four) { 4 } else { 5 },
            percent: if percent.starts_with('%') {
                Percent::Before
            } else if percent.trim_end_matches('%').ends_with(char::is_whitespace) {
                Percent::Spaced
            } else {
                Percent::After
            },
        }
    }

    /// A number as shown, from one as typed ("4950" or "1,5"): with the grouping separator in its whole part,
    /// e.g. "4,950" or "4.950".
    pub fn group(self, number: &str) -> String {
        let Some(separator) = self.grouping else {
            return number.to_string();
        };
        let end = number
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(number.len());
        let (whole, rest) = number.split_at(end);
        if whole.len() < self.group_from {
            return number.to_string();
        }
        let mut text = String::new();
        for (i, digit) in whole.chars().enumerate() {
            if i > 0 && (whole.len() - i).is_multiple_of(3) {
                text.push(separator);
            }
            text.push(digit);
        }
        text + rest
    }

    pub fn percent(self, n: i32) -> String {
        match self.percent {
            Percent::After => format!("{n}%"),
            Percent::Spaced => format!("{n}\u{a0}%"),
            Percent::Before => format!("%{n}"),
        }
    }
}

/// A number as typed, with a point or a comma; not negative.
pub fn parse_decimal(text: &str) -> Option<f64> {
    let n: f64 = text.trim().replace(',', ".").parse().ok()?;
    (n.is_finite() && (0.0..=1e7).contains(&n)).then_some(n)
}

/// Digits after the decimal point or comma.
pub fn decimals(text: &str) -> usize {
    text.trim()
        .split_once(['.', ','])
        .map_or(0, |(_, d)| d.trim().len())
}

pub fn to_units(n: f64) -> u32 {
    n.round().clamp(0.0, f64::from(u32::MAX)) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    const METRIC: Units = Units {
        imperial: false,
        decimal_comma: false,
    };
    const US: Units = Units {
        imperial: true,
        decimal_comma: false,
    };

    #[test]
    fn metric_stays_as_it_is() {
        assert_eq!(
            (METRIC.weight(50), METRIC.length(125)),
            ("50".into(), "125".into())
        );
        assert_eq!(METRIC.parse_weight("50", 1000), Some(50));
        assert_eq!(METRIC.parse_weight("50.5", 1000), None);
        assert_eq!(METRIC.parse_weight("1001", 1000), None);
        assert_eq!(METRIC.parse_length("125", 5000), Some(125));
    }

    #[test]
    fn ounces_have_one_decimal_and_yards_none() {
        // A US label: "7 oz / 198 g · 364 yds / 333 m".
        assert_eq!(US.weight(198), "7");
        assert_eq!(US.length(333), "364");
        assert_eq!(US.weight(50), "1.8");
        assert_eq!(US.weight(1), "0.1", "a bit of yarn isn't nothing");
        assert_eq!(US.weight(0), "0");
        let german = Units {
            imperial: true,
            decimal_comma: true,
        };
        assert_eq!(german.weight(50), "1,8");
        assert_eq!(US.parse_weight("7", 1000), Some(198));
        assert_eq!(german.parse_weight("1,8", 1000), Some(51));
        assert_eq!(US.parse_weight("1.75", 1000), None, "one decimal");
        assert_eq!(US.parse_length("364", 5000), Some(333));
        assert_eq!(US.parse_length("364.5", 5000), None);
    }

    #[test]
    fn the_limit_as_shown_can_be_typed() {
        // 1000 g are 35.27 oz, shown as "35.3".
        assert_eq!(US.weight(1000), "35.3");
        assert_eq!(US.parse_weight("35.3", 1000), Some(1000));
        assert_eq!(US.parse_weight("35.4", 1000), None);
        assert_eq!(US.length(5000), "5468");
        assert_eq!(US.parse_length("5468", 5000), Some(5000));
        assert_eq!(US.parse_length("5469", 5000), None);
    }

    #[test]
    fn unchanged_values_keep_their_exact_amount() {
        assert_eq!(US.weight_or("1.8", 1000, Some(50)), Some(50));
        assert_eq!(US.weight_or("1.9", 1000, Some(50)), Some(54));
        assert_eq!(US.weight_or("1.8", 1000, None), Some(51));
        assert_eq!(US.length_or("137", 5000, Some(125)), Some(125));
        assert_eq!(US.length_or("", 5000, Some(125)), None);
    }

    #[test]
    fn numbers_follow_the_samples_of_the_system() {
        let us = Numbers::from_samples('.', ',', "1,234", "12,345", "45%");
        assert_eq!(us, Numbers::ENGLISH);
        // English with region Germany.
        let germany = Numbers::from_samples(',', '.', "1.234", "12.345", "45\u{a0}%");
        assert_eq!(germany, Numbers::GERMAN);
        assert_eq!(
            (germany.group("4950"), germany.group("174,6")),
            ("4.950".into(), "174,6".into())
        );
        assert_eq!(germany.group("1234567"), "1.234.567");
        assert_eq!(
            (germany.percent(45), us.percent(45)),
            ("45\u{a0}%".into(), "45%".into())
        );
        // Spanish: "1234", but "12.345".
        let spain = Numbers::from_samples(',', '.', "1234", "12.345", "45 %");
        assert_eq!(
            (spain.group("4950"), spain.group("12345")),
            ("4950".into(), "12.345".into())
        );
        // French: a narrow no-break space becomes a no-break space.
        let france = Numbers::from_samples(
            ',',
            '\u{202f}',
            "1\u{202f}234",
            "12\u{202f}345",
            "45\u{a0}%",
        );
        assert_eq!(france.group("4950"), "4\u{a0}950");
        // Turkish puts the sign first.
        let turkey = Numbers::from_samples(',', '.', "1.234", "12.345", "%45");
        assert_eq!(turkey.percent(45), "%45");
        // Swiss German groups with an apostrophe.
        let swiss = Numbers::from_samples('.', '’', "1’234", "12’345", "45%");
        assert_eq!(swiss.group("4950"), "4’950");
        // Arabic digits: the app shows ASCII ones, so English.
        assert_eq!(
            Numbers::from_samples('٫', '٬', "١٬٢٣٤", "١٢٬٣٤٥", "٤٥٪"),
            Numbers::ENGLISH
        );
        assert_eq!(us.group("999"), "999");
    }
}
