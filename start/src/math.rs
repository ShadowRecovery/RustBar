/// Evaluates arithmetic expressions, unit conversions, and number-base conversions inline.
///
/// Triggers when the query starts with `=`, contains at least one digit and an arithmetic
/// operator, or matches a `<value> (to|in|as|->) <unit/base>` conversion expression.
pub fn try_eval(query: &str) -> Option<String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return None;
    }

    let (forced, expr) = if let Some(rest) = trimmed.strip_prefix('=') {
        (true, rest.trim())
    } else {
        (false, trimmed)
    };

    if expr.is_empty() {
        return None;
    }

    if let Some(converted) = try_eval_conversion(expr) {
        return Some(converted);
    }

    if forced {
        if let Some(val) = parse_prefixed_int(expr) {
            return Some(val.to_string());
        }
    }

    if !forced {
        let has_digit = expr.bytes().any(|b| b.is_ascii_digit());
        let has_op = expr
            .bytes()
            .any(|b| matches!(b, b'+' | b'-' | b'*' | b'/' | b'^' | b'%'));
        if !has_digit || !has_op {
            return None;
        }
    }

    eval_arithmetic(expr).map(format_number)
}

fn eval_arithmetic(expr: &str) -> Option<f64> {
    let tokens = tokenize(expr)?;
    if tokens.is_empty() {
        return None;
    }

    let mut parser = Parser {
        tokens: &tokens,
        pos: 0,
    };
    let val = parser.parse_expr()?;
    if parser.pos != tokens.len() || !val.is_finite() {
        return None;
    }
    Some(val)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NumBase {
    Dec,
    Hex,
    Bin,
    Oct,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UnitKind {
    // Mass (base: kg)
    Kg,
    Lb,
    // Distance (base: m)
    Km,
    Mi,
    M,
    Ft,
    // Temperature
    Celsius,
    Fahrenheit,
    // Data size (base: bytes, binary 1024 multiples)
    Bytes,
    Kb,
    Mb,
    Gb,
    Tb,
}

impl UnitKind {
    fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "kg" | "kilogram" | "kilograms" | "kgs" => Some(Self::Kg),
            "lb" | "lbs" | "pound" | "pounds" => Some(Self::Lb),
            "km" | "kilometer" | "kilometers" | "kilometre" | "kilometres" => Some(Self::Km),
            "mi" | "mile" | "miles" => Some(Self::Mi),
            "m" | "meter" | "meters" | "metre" | "metres" => Some(Self::M),
            "ft" | "foot" | "feet" => Some(Self::Ft),
            "c" | "degc" | "celsius" => Some(Self::Celsius),
            "f" | "degf" | "fahrenheit" => Some(Self::Fahrenheit),
            "b" | "byte" | "bytes" => Some(Self::Bytes),
            "kb" | "kib" => Some(Self::Kb),
            "mb" | "mib" => Some(Self::Mb),
            "gb" | "gib" => Some(Self::Gb),
            "tb" | "tib" => Some(Self::Tb),
            _ => None,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Kg => "kg",
            Self::Lb => "lb",
            Self::Km => "km",
            Self::Mi => "mi",
            Self::M => "m",
            Self::Ft => "ft",
            Self::Celsius => "C",
            Self::Fahrenheit => "F",
            Self::Bytes => "B",
            Self::Kb => "KB",
            Self::Mb => "MB",
            Self::Gb => "GB",
            Self::Tb => "TB",
        }
    }
}

fn parse_base(s: &str) -> Option<NumBase> {
    match s.trim().to_ascii_lowercase().as_str() {
        "dec" | "decimal" | "base10" => Some(NumBase::Dec),
        "hex" | "hexadecimal" | "base16" => Some(NumBase::Hex),
        "bin" | "binary" | "base2" => Some(NumBase::Bin),
        "oct" | "octal" | "base8" => Some(NumBase::Oct),
        _ => None,
    }
}

fn parse_prefixed_int(s: &str) -> Option<i128> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    let (neg, rest) = if let Some(r) = t.strip_prefix('-') {
        (true, r.trim())
    } else if let Some(r) = t.strip_prefix('+') {
        (false, r.trim())
    } else {
        (false, t)
    };
    let clean: String = rest.chars().filter(|&c| c != '_').collect();
    let val = if let Some(hex) = clean.strip_prefix("0x").or_else(|| clean.strip_prefix("0X")) {
        if hex.is_empty() {
            return None;
        }
        i128::from_str_radix(hex, 16).ok()?
    } else if let Some(bin) = clean.strip_prefix("0b").or_else(|| clean.strip_prefix("0B")) {
        if bin.is_empty() {
            return None;
        }
        i128::from_str_radix(bin, 2).ok()?
    } else if let Some(oct) = clean.strip_prefix("0o").or_else(|| clean.strip_prefix("0O")) {
        if oct.is_empty() {
            return None;
        }
        i128::from_str_radix(oct, 8).ok()?
    } else {
        return None;
    };
    Some(if neg { -val } else { val })
}

fn parse_any_int(s: &str) -> Option<i128> {
    if let Some(v) = parse_prefixed_int(s) {
        return Some(v);
    }
    let clean: String = s.trim().chars().filter(|&c| c != '_').collect();
    clean.parse::<i128>().ok()
}

fn format_base(val: i128, base: NumBase) -> String {
    let sign = if val < 0 { "-" } else { "" };
    let mag = val.unsigned_abs();
    match base {
        NumBase::Dec => format!("{val}"),
        NumBase::Hex => format!("{sign}0x{mag:x}"),
        NumBase::Bin => format!("{sign}0b{mag:b}"),
        NumBase::Oct => format!("{sign}0o{mag:o}"),
    }
}

fn split_conversion_connector(expr: &str) -> Option<(&str, &str)> {
    if let Some((lhs, rhs)) = expr.split_once("->") {
        return Some((lhs.trim(), rhs.trim()));
    }
    let lower = expr.to_ascii_lowercase();
    for sep in [" to ", " in ", " as "] {
        if let Some(idx) = lower.rfind(sep) {
            let lhs = expr[..idx].trim();
            let rhs = expr[idx + sep.len()..].trim();
            if !lhs.is_empty() && !rhs.is_empty() {
                return Some((lhs, rhs));
            }
        }
    }
    None
}

fn try_eval_conversion(expr: &str) -> Option<String> {
    let (lhs, rhs) = split_conversion_connector(expr)?;

    if let Some(target_base) = parse_base(rhs) {
        if let Some(int_val) = parse_any_int(lhs) {
            return Some(format_base(int_val, target_base));
        }
    }

    let target_unit = UnitKind::parse(rhs)?;
    let (val, source_unit) = parse_value_and_unit(lhs)?;
    let converted = convert_unit(val, source_unit, target_unit)?;
    if !converted.is_finite() {
        return None;
    }
    Some(format!("{} {}", format_unit_number(converted), target_unit.label()))
}

fn parse_value_and_unit(lhs: &str) -> Option<(f64, UnitKind)> {
    let t = lhs.trim();
    if t.is_empty() {
        return None;
    }
    // Split trailing alphabetic unit suffix from numeric/arithmetic prefix (e.g. "10kg" or "10 kg" or "(2+3) kg")
    let unit_start = t
        .char_indices()
        .rev()
        .take_while(|(_, c)| c.is_ascii_alphabetic())
        .last()
        .map(|(idx, _)| idx)?;

    let num_part = t[..unit_start].trim();
    let unit_part = t[unit_start..].trim();
    if num_part.is_empty() || unit_part.is_empty() {
        return None;
    }

    let unit = UnitKind::parse(unit_part)?;
    let val = num_part
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .or_else(|| eval_arithmetic(num_part))?;
    Some((val, unit))
}

fn convert_unit(val: f64, from: UnitKind, to: UnitKind) -> Option<f64> {
    use UnitKind::*;
    if from == to {
        return Some(val);
    }
    match (from, to) {
        // Mass
        (Kg, Lb) => Some(val * 2.20462262185),
        (Lb, Kg) => Some(val / 2.20462262185),
        // Distance (all via meters)
        (Km | Mi | M | Ft, Km | Mi | M | Ft) => {
            let meters = match from {
                Km => val * 1000.0,
                Mi => val * 1609.344,
                M => val,
                Ft => val * 0.3048,
                _ => unreachable!(),
            };
            Some(match to {
                Km => meters / 1000.0,
                Mi => meters / 1609.344,
                M => meters,
                Ft => meters / 0.3048,
                _ => unreachable!(),
            })
        }
        // Temperature
        (Celsius, Fahrenheit) => Some(val * 9.0 / 5.0 + 32.0),
        (Fahrenheit, Celsius) => Some((val - 32.0) * 5.0 / 9.0),
        // Data sizes (1024-based)
        (Bytes | Kb | Mb | Gb | Tb, Bytes | Kb | Mb | Gb | Tb) => {
            let factor = |u: UnitKind| -> f64 {
                match u {
                    Bytes => 1.0,
                    Kb => 1024.0,
                    Mb => 1024.0 * 1024.0,
                    Gb => 1024.0 * 1024.0 * 1024.0,
                    Tb => 1024.0 * 1024.0 * 1024.0 * 1024.0,
                    _ => unreachable!(),
                }
            };
            Some(val * factor(from) / factor(to))
        }
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Tok {
    Num(f64),
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Caret,
    LParen,
    RParen,
}

fn tokenize(s: &str) -> Option<Vec<Tok>> {
    let bytes = s.as_bytes();
    let mut i = 0;
    let mut out = Vec::new();

    while i < bytes.len() {
        match bytes[i] {
            b' ' | b'\t' => i += 1,
            b'+' => {
                out.push(Tok::Plus);
                i += 1;
            }
            b'-' => {
                out.push(Tok::Minus);
                i += 1;
            }
            b'*' => {
                out.push(Tok::Star);
                i += 1;
            }
            b'/' => {
                out.push(Tok::Slash);
                i += 1;
            }
            b'%' => {
                out.push(Tok::Percent);
                i += 1;
            }
            b'^' => {
                out.push(Tok::Caret);
                i += 1;
            }
            b'(' => {
                out.push(Tok::LParen);
                i += 1;
            }
            b')' => {
                out.push(Tok::RParen);
                i += 1;
            }
            b'0'..=b'9' | b'.' => {
                let start = i;
                let mut dot_seen = false;
                while i < bytes.len() {
                    if bytes[i].is_ascii_digit() {
                        i += 1;
                    } else if bytes[i] == b'.' && !dot_seen {
                        dot_seen = true;
                        i += 1;
                    } else {
                        break;
                    }
                }
                let num_str = &s[start..i];
                if num_str == "." {
                    return None;
                }
                let num = num_str.parse::<f64>().ok()?;
                out.push(Tok::Num(num));
            }
            _ => return None,
        }
    }

    Some(out)
}

struct Parser<'a> {
    tokens: &'a [Tok],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<Tok> {
        self.tokens.get(self.pos).copied()
    }

    fn parse_expr(&mut self) -> Option<f64> {
        let mut lhs = self.parse_term()?;
        while let Some(tok) = self.peek() {
            match tok {
                Tok::Plus => {
                    self.pos += 1;
                    lhs += self.parse_term()?;
                }
                Tok::Minus => {
                    self.pos += 1;
                    lhs -= self.parse_term()?;
                }
                _ => break,
            }
        }
        Some(lhs)
    }

    fn parse_term(&mut self) -> Option<f64> {
        let mut lhs = self.parse_power()?;
        while let Some(tok) = self.peek() {
            match tok {
                Tok::Star => {
                    self.pos += 1;
                    lhs *= self.parse_power()?;
                }
                Tok::Slash => {
                    self.pos += 1;
                    let rhs = self.parse_power()?;
                    if rhs == 0.0 {
                        return None;
                    }
                    lhs /= rhs;
                }
                Tok::Percent => {
                    self.pos += 1;
                    let rhs = self.parse_power()?;
                    if rhs == 0.0 {
                        return None;
                    }
                    lhs %= rhs;
                }
                _ => break,
            }
        }
        Some(lhs)
    }

    fn parse_power(&mut self) -> Option<f64> {
        let base = self.parse_unary()?;
        if matches!(self.peek(), Some(Tok::Caret)) {
            self.pos += 1;
            let exp = self.parse_power()?;
            Some(base.powf(exp))
        } else {
            Some(base)
        }
    }

    fn parse_unary(&mut self) -> Option<f64> {
        match self.peek() {
            Some(Tok::Plus) => {
                self.pos += 1;
                self.parse_unary()
            }
            Some(Tok::Minus) => {
                self.pos += 1;
                Some(-self.parse_unary()?)
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Option<f64> {
        match self.peek()? {
            Tok::Num(n) => {
                self.pos += 1;
                Some(n)
            }
            Tok::LParen => {
                self.pos += 1;
                let inner = self.parse_expr()?;
                if !matches!(self.peek(), Some(Tok::RParen)) {
                    return None;
                }
                self.pos += 1;
                Some(inner)
            }
            _ => None,
        }
    }
}

fn format_number(val: f64) -> String {
    let val = if val.abs() < 1e-12 { 0.0 } else { val };
    if (val - val.round()).abs() < 1e-9 && val.abs() < 1e15 {
        format!("{}", val.round() as i64)
    } else {
        let s = format!("{val:.8}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

fn format_unit_number(val: f64) -> String {
    let val = if val.abs() < 1e-9 { 0.0 } else { val };
    if (val - val.round()).abs() < 1e-6 && val.abs() < 1e15 {
        format!("{}", val.round() as i64)
    } else {
        let s = format!("{val:.4}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::try_eval;

    #[test]
    fn evaluates_precedence_and_parens() {
        assert_eq!(try_eval("2 + 3 * 4"), Some("14".into()));
        assert_eq!(try_eval("(2 + 3) * 4"), Some("20".into()));
        assert_eq!(try_eval("2^10"), Some("1024".into()));
        assert_eq!(try_eval("2^3^2"), Some("512".into()));
    }

    #[test]
    fn evaluates_unary_and_decimals() {
        assert_eq!(try_eval("-5 + 12.5"), Some("7.5".into()));
        assert_eq!(try_eval("= 10 / 4"), Some("2.5".into()));
        assert_eq!(try_eval("10 % 3"), Some("1".into()));
        assert_eq!(try_eval("=42"), Some("42".into()));
    }

    #[test]
    fn ignores_non_math_and_invalid() {
        assert_eq!(try_eval("notepad"), None);
        assert_eq!(try_eval("win32-app"), None);
        assert_eq!(try_eval("10 / 0"), None);
        assert_eq!(try_eval("42"), None);
        assert_eq!(try_eval("10 kg to f"), None);
    }

    #[test]
    fn converts_units_accurately() {
        assert_eq!(try_eval("10 kg to lb"), Some("22.0462 lb".into()));
        assert_eq!(try_eval("= 22.0462262185 lb to kg"), Some("10 kg".into()));
        assert_eq!(try_eval("10km in mi"), Some("6.2137 mi".into()));
        assert_eq!(try_eval("1 mi -> km"), Some("1.6093 km".into()));
        assert_eq!(try_eval("10 m to ft"), Some("32.8084 ft".into()));
        assert_eq!(try_eval("3.28084 ft to m"), Some("1 m".into()));
        assert_eq!(try_eval("100 c to f"), Some("212 F".into()));
        assert_eq!(try_eval("32 f to c"), Some("0 C".into()));
        assert_eq!(try_eval("1 gb to mb"), Some("1024 MB".into()));
        assert_eq!(try_eval("2 tb to gb"), Some("2048 GB".into()));
        assert_eq!(try_eval("1024 kb to mb"), Some("1 MB".into()));
        assert_eq!(try_eval("= (2 + 3) kg to lb"), Some("11.0231 lb".into()));
    }

    #[test]
    fn converts_number_bases() {
        assert_eq!(try_eval("0xff to dec"), Some("255".into()));
        assert_eq!(try_eval("255 to hex"), Some("0xff".into()));
        assert_eq!(try_eval("42 to bin"), Some("0b101010".into()));
        assert_eq!(try_eval("0b101010 to dec"), Some("42".into()));
        assert_eq!(try_eval("0xff to bin"), Some("0b11111111".into()));
        assert_eq!(try_eval("0o755 to dec"), Some("493".into()));
        assert_eq!(try_eval("493 to oct"), Some("0o755".into()));
        assert_eq!(try_eval("=0xff"), Some("255".into()));
        assert_eq!(try_eval("= 0b1111"), Some("15".into()));
    }
}
