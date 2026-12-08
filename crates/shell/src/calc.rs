//! Tiny arithmetic evaluator for the launcher's inline calculator.
//!
//! Supports `+ - * / % ^`, parentheses, unary minus, decimals and the
//! constants `pi` and `e`. No variables or functions: input is untrusted text
//! typed into the launcher, and evaluation must stay trivially bounded.

/// Evaluate `input`, or `None` when it is not a complete expression.
pub fn eval(input: &str) -> Option<f64> {
    if input.len() > 256 {
        return None;
    }
    let tokens = tokenize(input)?;
    let mut parser = Parser {
        tokens,
        pos: 0,
        depth: 0,
    };
    let value = parser.expr()?;
    (parser.pos == parser.tokens.len() && value.is_finite()).then_some(value)
}

/// True when `input` looks like arithmetic rather than an app name: it has a
/// digit and an operator, so "2048" or "steam" never become calculations.
pub fn looks_like_math(input: &str) -> bool {
    let t = input.trim();
    t.chars().any(|c| c.is_ascii_digit())
        && t.chars().any(|c| "+-*/%^()".contains(c))
        && t.chars()
            .all(|c| c.is_ascii_digit() || " .+-*/%^()epi".contains(c))
}

/// A converted quantity: value plus its (short) unit label.
#[derive(Debug, Clone, PartialEq)]
pub struct Conversion {
    pub value: f64,
    pub unit: String,
}

/// Unit categories with a base-unit factor; temperature is affine instead.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Category {
    Length,
    Mass,
    Data,
    Time,
    Temperature,
}

fn unit_info(raw: &str) -> Option<(Category, f64, &'static str)> {
    // (category, factor to base, canonical label); temperature factor unused.
    let u = raw.trim().to_ascii_lowercase();
    let info = match u.as_str() {
        // Length, base metre.
        "mm" | "millimetre" | "millimeters" | "millimetere" => (Category::Length, 0.001, "mm"),
        "cm" | "centimetre" | "centimeters" | "centimeter" => (Category::Length, 0.01, "cm"),
        "m" | "metre" | "meter" | "metres" | "meters" => (Category::Length, 1.0, "m"),
        "km" | "kilometre" | "kilometer" | "kilometres" | "kilometers" => {
            (Category::Length, 1000.0, "km")
        }
        "in" | "inch" | "inches" => (Category::Length, 0.0254, "in"),
        "ft" | "foot" | "feet" => (Category::Length, 0.3048, "ft"),
        "yd" | "yard" | "yards" => (Category::Length, 0.9144, "yd"),
        "mi" | "mile" | "miles" => (Category::Length, 1609.344, "mi"),
        // Mass, base gram.
        "g" | "gram" | "grams" => (Category::Mass, 1.0, "g"),
        "kg" | "kilogram" | "kilograms" => (Category::Mass, 1000.0, "kg"),
        "lb" | "lbs" | "pound" | "pounds" => (Category::Mass, 453.59237, "lb"),
        "oz" | "ounce" | "ounces" => (Category::Mass, 28.349523125, "oz"),
        // Data, base byte (decimal SI and binary IEC kept distinct).
        "b" | "byte" | "bytes" => (Category::Data, 1.0, "B"),
        "kb" | "kilobyte" | "kilobytes" => (Category::Data, 1_000.0, "KB"),
        "mb" | "megabyte" | "megabytes" => (Category::Data, 1_000_000.0, "MB"),
        "gb" | "gigabyte" | "gigabytes" => (Category::Data, 1_000_000_000.0, "GB"),
        "tb" | "terabyte" | "terabytes" => (Category::Data, 1_000_000_000_000.0, "TB"),
        "kib" | "kibibyte" | "kibibytes" => (Category::Data, 1024.0, "KiB"),
        "mib" | "mebibyte" | "mebibytes" => (Category::Data, 1_048_576.0, "MiB"),
        "gib" | "gibibyte" | "gibibytes" => (Category::Data, 1_073_741_824.0, "GiB"),
        "tib" | "tebibyte" | "tebibytes" => (Category::Data, 1_099_511_627_776.0, "TiB"),
        // Time, base second.
        "s" | "sec" | "secs" | "second" | "seconds" => (Category::Time, 1.0, "s"),
        "min" | "mins" | "minute" | "minutes" => (Category::Time, 60.0, "min"),
        "h" | "hr" | "hrs" | "hour" | "hours" => (Category::Time, 3600.0, "h"),
        "day" | "days" | "d" => (Category::Time, 86_400.0, "d"),
        "week" | "weeks" | "wk" | "wks" => (Category::Time, 604_800.0, "wk"),
        // Temperature handled affinely below; factor is a sentinel.
        "c" | "celsius" | "centigrade" => (Category::Temperature, 0.0, "°C"),
        "f" | "fahrenheit" => (Category::Temperature, 0.0, "°F"),
        "k" | "kelvin" => (Category::Temperature, 0.0, "K"),
        _ => return None,
    };
    Some(info)
}

fn temp_to_celsius(value: f64, unit: &str) -> f64 {
    match unit {
        "°C" => value,
        "°F" => (value - 32.0) * 5.0 / 9.0,
        _ => value - 273.15, // K
    }
}

fn celsius_to(value: f64, unit: &str) -> f64 {
    match unit {
        "°C" => value,
        "°F" => value * 9.0 / 5.0 + 32.0,
        _ => value + 273.15, // K
    }
}

/// Parse `<number> <unit> in|to <unit>` (e.g. `10 km in mi`, `5kg to lb`,
/// `100 fahrenheit in celsius`) and convert offline.
///
/// Currency is deliberately not handled: rates need a network fetch and are
/// out of scope for the synchronous calculator.
pub fn convert(input: &str) -> Option<Conversion> {
    let input = input.trim();
    if input.len() > 128 || input.is_empty() {
        return None;
    }
    let lower = input.to_ascii_lowercase();
    let (left, right) = [" in ", " to "].iter().find_map(|sep| {
        lower.find(sep).map(|at| {
            (
                input[..at].trim().to_owned(),
                input[at + sep.len()..].trim().to_owned(),
            )
        })
    })?;
    if right.contains(char::is_whitespace) || right.is_empty() {
        return None;
    }
    let (value, from_cat, from_factor, from_label) = amount_parts(&left)?;
    let (to_cat, to_factor, to_label) = unit_info(&right)?;
    if from_cat != to_cat {
        return None;
    }
    let result = if from_cat == Category::Temperature {
        celsius_to(temp_to_celsius(value, from_label), to_label)
    } else {
        value * from_factor / to_factor
    };
    result.is_finite().then_some(Conversion {
        value: result,
        unit: to_label.to_owned(),
    })
}

fn amount_parts(left: &str) -> Option<(f64, Category, f64, &'static str)> {
    let left = left.trim();
    let split = left
        .char_indices()
        .find(|(_, c)| c.is_ascii_alphabetic())
        .map(|(i, _)| i)?;
    let (num_text, unit_text) = left.split_at(split);
    let value: f64 = num_text.trim().parse().ok()?;
    let (cat, factor, label) = unit_info(unit_text)?;
    Some((value, cat, factor, label))
}

/// True when `input` looks like a conversion (`10 km in mi`).
pub fn looks_like_conversion(input: &str) -> bool {
    convert(input).is_some()
}

/// Format a result without float noise: `0.1 + 0.2` shows `0.3`.
pub fn format(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        return format!("{}", value as i64);
    }
    let text = format!("{value:.10}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// Format a unit conversion: at most 4 decimals (`6.2137 mi`), more only
/// when the value is tiny so it never collapses to `0`.
pub fn format_conversion(value: f64) -> String {
    if value != 0.0 && value.abs() < 0.001 {
        return format(value);
    }
    let text = format!("{value:.4}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" {
        "0".to_owned()
    } else {
        text.to_owned()
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Token {
    Num(f64),
    Op(char),
    Open,
    Close,
}

fn tokenize(input: &str) -> Option<Vec<Token>> {
    let chars: Vec<char> = input.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            ' ' => i += 1,
            '0'..='9' | '.' => {
                let start = i;
                while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                    i += 1;
                }
                let text: String = chars[start..i].iter().collect();
                out.push(Token::Num(text.parse().ok()?));
            }
            '+' | '-' | '*' | '/' | '%' | '^' => {
                out.push(Token::Op(c));
                i += 1;
            }
            '(' => {
                out.push(Token::Open);
                i += 1;
            }
            ')' => {
                out.push(Token::Close);
                i += 1;
            }
            'p' if chars.get(i + 1) == Some(&'i') => {
                out.push(Token::Num(std::f64::consts::PI));
                i += 2;
            }
            'e' => {
                out.push(Token::Num(std::f64::consts::E));
                i += 1;
            }
            _ => return None,
        }
    }
    (!out.is_empty()).then_some(out)
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    depth: u32,
}

impl Parser {
    fn peek(&self) -> Option<Token> {
        self.tokens.get(self.pos).copied()
    }

    fn expr(&mut self) -> Option<f64> {
        let mut value = self.term()?;
        while let Some(Token::Op(op @ ('+' | '-'))) = self.peek() {
            self.pos += 1;
            let rhs = self.term()?;
            value = if op == '+' { value + rhs } else { value - rhs };
        }
        Some(value)
    }

    fn term(&mut self) -> Option<f64> {
        let mut value = self.power()?;
        while let Some(Token::Op(op @ ('*' | '/' | '%'))) = self.peek() {
            self.pos += 1;
            let rhs = self.power()?;
            value = match op {
                '*' => value * rhs,
                '/' => value / rhs,
                _ => value % rhs,
            };
        }
        Some(value)
    }

    /// Right-associative: `2^3^2` is `2^9`.
    fn power(&mut self) -> Option<f64> {
        let base = self.unary()?;
        if let Some(Token::Op('^')) = self.peek() {
            self.pos += 1;
            let exponent = self.power()?;
            return Some(base.powf(exponent));
        }
        Some(base)
    }

    fn unary(&mut self) -> Option<f64> {
        if let Some(Token::Op('-')) = self.peek() {
            self.pos += 1;
            return Some(-self.unary()?);
        }
        if let Some(Token::Op('+')) = self.peek() {
            self.pos += 1;
            return self.unary();
        }
        self.atom()
    }

    fn atom(&mut self) -> Option<f64> {
        match self.peek()? {
            Token::Num(n) => {
                self.pos += 1;
                Some(n)
            }
            Token::Open => {
                self.depth += 1;
                if self.depth > 64 {
                    return None;
                }
                self.pos += 1;
                let value = self.expr()?;
                if self.peek() != Some(Token::Close) {
                    return None;
                }
                self.pos += 1;
                self.depth -= 1;
                Some(value)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn conversions_round_to_four_decimals() {
        assert_eq!(format_conversion(6.213_711_922_4), "6.2137");
        assert_eq!(format_conversion(100.0), "100");
        assert_eq!(format_conversion(0.000_12), "0.00012");
        assert_eq!(format_conversion(-0.000_01 + 0.000_01), "0");
    }

    use super::*;

    #[test]
    fn evaluates_precedence_and_associativity() {
        assert_eq!(eval("2 + 3 * 4"), Some(14.0));
        assert_eq!(eval("(2 + 3) * 4"), Some(20.0));
        assert_eq!(eval("2^3^2"), Some(512.0));
        assert_eq!(eval("-3 + 5"), Some(2.0));
        assert_eq!(eval("10 % 4"), Some(2.0));
        assert_eq!(format(eval("0.1 + 0.2").unwrap()), "0.3");
        assert_eq!(format(eval("7 / 2").unwrap()), "3.5");
    }

    fn approx(input: &str, expected: f64, unit: &str) {
        let got = convert(input).unwrap_or_else(|| panic!("{input} should convert"));
        assert_eq!(got.unit, unit, "{input}");
        assert!(
            (got.value - expected).abs() < 1e-9 * expected.abs().max(1.0),
            "{input}: {} != {expected}",
            got.value
        );
    }

    #[test]
    fn converts_length_mass_data_time_and_temperature() {
        approx("10 km in mi", 6.21371192237334, "mi");
        approx("1 mi in km", 1.609344, "km");
        approx("100 cm to in", 39.37007874015748, "in");
        approx("5kg to lb", 11.023113109243878, "lb");
        approx("2 lb in g", 907.18474, "g");
        approx("1 gb in mib", 953.67431640625, "MiB");
        approx("1024 kib in mb", 1.048576, "MB");
        approx("90 minutes in hours", 1.5, "h");
        approx("2 weeks to days", 14.0, "d");
        approx("100 fahrenheit in celsius", 37.77777777777778, "°C");
        approx("0 celsius in fahrenheit", 32.0, "°F");
        approx("32 f to c", 0.0, "°C");
        approx("273.15 kelvin in celsius", 0.0, "°C");
        approx("-40 c in f", -40.0, "°F");
        // Long names and tight spacing both parse.
        approx("3miles to kilometres", 4.828032, "km");
    }

    #[test]
    fn rejects_mismatched_or_unknown_units() {
        assert_eq!(convert("10 km in lb"), None);
        assert_eq!(convert("10 furlongs in mi"), None);
        assert_eq!(convert("10 km in"), None);
        assert_eq!(convert("km in mi"), None);
        assert_eq!(convert("10 km"), None);
        assert_eq!(
            convert("50 usd to inr"),
            None,
            "currency is offline-unsupported"
        );
        assert_eq!(convert("100 celsius in km"), None);
        assert!(looks_like_conversion("10 km in mi"));
        assert!(!looks_like_conversion("firefox"));
        assert!(!looks_like_conversion("12*7"));
    }

    #[test]
    fn rejects_incomplete_or_hostile_input() {
        assert_eq!(eval("2 +"), None);
        assert_eq!(eval("(1"), None);
        assert_eq!(eval("1 / 0"), None);
        assert_eq!(eval("rm -rf"), None);
        assert_eq!(eval(&"(".repeat(200)), None);
        assert!(!looks_like_math("firefox"));
        assert!(!looks_like_math("2048"));
        assert!(looks_like_math("12*7"));
    }
}
