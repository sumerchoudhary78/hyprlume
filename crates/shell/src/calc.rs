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

/// Format a result without float noise: `0.1 + 0.2` shows `0.3`.
pub fn format(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        return format!("{}", value as i64);
    }
    let text = format!("{value:.10}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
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
