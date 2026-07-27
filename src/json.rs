use std::collections::BTreeMap;
use std::fmt;

#[derive(Clone, Debug, PartialEq)]
pub enum JsonValue {
    Null,
    Bool(bool),
    Number(String),
    String(String),
    Array(Vec<JsonValue>),
    Object(BTreeMap<String, JsonValue>),
}

impl JsonValue {
    pub fn as_object(&self) -> Option<&BTreeMap<String, JsonValue>> {
        match self {
            Self::Object(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[JsonValue]> {
        match self {
            Self::Array(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(value) => Some(value),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JsonError {
    offset: usize,
    message: String,
}

impl JsonError {
    fn new(offset: usize, message: impl Into<String>) -> Self {
        Self {
            offset,
            message: message.into(),
        }
    }
}

impl fmt::Display for JsonError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "invalid JSON at byte {}: {}",
            self.offset, self.message
        )
    }
}

impl std::error::Error for JsonError {}

pub fn parse(input: &str) -> Result<JsonValue, JsonError> {
    let mut parser = Parser {
        input: input.as_bytes(),
        offset: 0,
    };
    parser.skip_whitespace();
    let value = parser.parse_value()?;
    parser.skip_whitespace();
    if parser.offset != parser.input.len() {
        return Err(JsonError::new(
            parser.offset,
            "unexpected data after the top-level value",
        ));
    }
    Ok(value)
}

pub fn quote(value: &str) -> String {
    let mut output = String::with_capacity(value.len() + 2);
    output.push('"');
    for character in value.chars() {
        match character {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\u{08}' => output.push_str("\\b"),
            '\u{0c}' => output.push_str("\\f"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            value if value <= '\u{1f}' => {
                use std::fmt::Write;
                let _ = write!(output, "\\u{:04x}", u32::from(value));
            }
            value => output.push(value),
        }
    }
    output.push('"');
    output
}

struct Parser<'a> {
    input: &'a [u8],
    offset: usize,
}

impl Parser<'_> {
    fn parse_value(&mut self) -> Result<JsonValue, JsonError> {
        match self.peek() {
            Some(b'n') => {
                self.expect_bytes(b"null")?;
                Ok(JsonValue::Null)
            }
            Some(b't') => {
                self.expect_bytes(b"true")?;
                Ok(JsonValue::Bool(true))
            }
            Some(b'f') => {
                self.expect_bytes(b"false")?;
                Ok(JsonValue::Bool(false))
            }
            Some(b'"') => self.parse_string().map(JsonValue::String),
            Some(b'[') => self.parse_array(),
            Some(b'{') => self.parse_object(),
            Some(b'-' | b'0'..=b'9') => self.parse_number().map(JsonValue::Number),
            Some(_) => Err(JsonError::new(self.offset, "unexpected token")),
            None => Err(JsonError::new(self.offset, "unexpected end of input")),
        }
    }

    fn parse_array(&mut self) -> Result<JsonValue, JsonError> {
        self.offset += 1;
        self.skip_whitespace();
        let mut values = Vec::new();
        if self.consume(b']') {
            return Ok(JsonValue::Array(values));
        }
        loop {
            self.skip_whitespace();
            values.push(self.parse_value()?);
            self.skip_whitespace();
            if self.consume(b']') {
                break;
            }
            self.expect(b',')?;
            self.skip_whitespace();
        }
        Ok(JsonValue::Array(values))
    }

    fn parse_object(&mut self) -> Result<JsonValue, JsonError> {
        self.offset += 1;
        self.skip_whitespace();
        let mut values = BTreeMap::new();
        if self.consume(b'}') {
            return Ok(JsonValue::Object(values));
        }
        loop {
            if self.peek() != Some(b'"') {
                return Err(JsonError::new(self.offset, "object key must be a string"));
            }
            let key = self.parse_string()?;
            self.skip_whitespace();
            self.expect(b':')?;
            self.skip_whitespace();
            let value = self.parse_value()?;
            if values.insert(key, value).is_some() {
                return Err(JsonError::new(self.offset, "duplicate object key"));
            }
            self.skip_whitespace();
            if self.consume(b'}') {
                break;
            }
            self.expect(b',')?;
            self.skip_whitespace();
        }
        Ok(JsonValue::Object(values))
    }

    fn parse_string(&mut self) -> Result<String, JsonError> {
        self.expect(b'"')?;
        let mut output = String::new();
        let mut literal_start = self.offset;
        while let Some(byte) = self.peek() {
            match byte {
                b'"' => {
                    self.append_utf8(&mut output, literal_start, self.offset)?;
                    self.offset += 1;
                    return Ok(output);
                }
                b'\\' => {
                    self.append_utf8(&mut output, literal_start, self.offset)?;
                    self.offset += 1;
                    let escaped = self
                        .next()
                        .ok_or_else(|| JsonError::new(self.offset, "dangling string escape"))?;
                    match escaped {
                        b'"' => output.push('"'),
                        b'\\' => output.push('\\'),
                        b'/' => output.push('/'),
                        b'b' => output.push('\u{08}'),
                        b'f' => output.push('\u{0c}'),
                        b'n' => output.push('\n'),
                        b'r' => output.push('\r'),
                        b't' => output.push('\t'),
                        b'u' => {
                            let first = self.parse_hex_quad()?;
                            let scalar = if (0xd800..=0xdbff).contains(&first) {
                                self.expect(b'\\')?;
                                self.expect(b'u')?;
                                let second = self.parse_hex_quad()?;
                                if !(0xdc00..=0xdfff).contains(&second) {
                                    return Err(JsonError::new(
                                        self.offset,
                                        "invalid Unicode surrogate pair",
                                    ));
                                }
                                0x10000
                                    + ((u32::from(first) - 0xd800) << 10)
                                    + (u32::from(second) - 0xdc00)
                            } else if (0xdc00..=0xdfff).contains(&first) {
                                return Err(JsonError::new(
                                    self.offset,
                                    "unexpected low Unicode surrogate",
                                ));
                            } else {
                                u32::from(first)
                            };
                            let character = char::from_u32(scalar).ok_or_else(|| {
                                JsonError::new(self.offset, "invalid Unicode scalar")
                            })?;
                            output.push(character);
                        }
                        _ => return Err(JsonError::new(self.offset, "unknown string escape")),
                    }
                    literal_start = self.offset;
                }
                0x00..=0x1f => {
                    return Err(JsonError::new(
                        self.offset,
                        "unescaped control character in string",
                    ));
                }
                _ => self.offset += 1,
            }
        }
        Err(JsonError::new(self.offset, "unterminated string"))
    }

    fn append_utf8(&self, output: &mut String, start: usize, end: usize) -> Result<(), JsonError> {
        let value = std::str::from_utf8(&self.input[start..end])
            .map_err(|_| JsonError::new(start, "string is not valid UTF-8"))?;
        output.push_str(value);
        Ok(())
    }

    fn parse_hex_quad(&mut self) -> Result<u16, JsonError> {
        let start = self.offset;
        let end = start.saturating_add(4);
        if end > self.input.len() {
            return Err(JsonError::new(start, "incomplete Unicode escape"));
        }
        let text = std::str::from_utf8(&self.input[start..end])
            .map_err(|_| JsonError::new(start, "invalid Unicode escape"))?;
        let value = u16::from_str_radix(text, 16)
            .map_err(|_| JsonError::new(start, "invalid Unicode escape"))?;
        self.offset = end;
        Ok(value)
    }

    fn parse_number(&mut self) -> Result<String, JsonError> {
        let start = self.offset;
        self.consume(b'-');
        match self.peek() {
            Some(b'0') => {
                self.offset += 1;
                if matches!(self.peek(), Some(b'0'..=b'9')) {
                    return Err(JsonError::new(self.offset, "leading zero in number"));
                }
            }
            Some(b'1'..=b'9') => {
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.offset += 1;
                }
            }
            _ => return Err(JsonError::new(self.offset, "invalid number")),
        }
        if self.consume(b'.') {
            let fraction_start = self.offset;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.offset += 1;
            }
            if self.offset == fraction_start {
                return Err(JsonError::new(self.offset, "missing fractional digits"));
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.offset += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.offset += 1;
            }
            let exponent_start = self.offset;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.offset += 1;
            }
            if self.offset == exponent_start {
                return Err(JsonError::new(self.offset, "missing exponent digits"));
            }
        }
        let value = std::str::from_utf8(&self.input[start..self.offset])
            .map_err(|_| JsonError::new(start, "invalid number"))?;
        Ok(value.to_owned())
    }

    fn skip_whitespace(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\n' | b'\r' | b'\t')) {
            self.offset += 1;
        }
    }

    fn expect_bytes(&mut self, expected: &[u8]) -> Result<(), JsonError> {
        let end = self.offset.saturating_add(expected.len());
        if self.input.get(self.offset..end) == Some(expected) {
            self.offset = end;
            Ok(())
        } else {
            Err(JsonError::new(self.offset, "unexpected token"))
        }
    }

    fn expect(&mut self, expected: u8) -> Result<(), JsonError> {
        if self.consume(expected) {
            Ok(())
        } else {
            Err(JsonError::new(
                self.offset,
                format!("expected '{}'", char::from(expected)),
            ))
        }
    }

    fn consume(&mut self, expected: u8) -> bool {
        if self.peek() == Some(expected) {
            self.offset += 1;
            true
        } else {
            false
        }
    }

    fn peek(&self) -> Option<u8> {
        self.input.get(self.offset).copied()
    }

    fn next(&mut self) -> Option<u8> {
        let value = self.peek()?;
        self.offset += 1;
        Some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nested_json_and_unicode() {
        let value = parse(r#"{"ok":true,"items":["hello","\ud83d\ude80"],"n":1}"#).unwrap();
        let object = value.as_object().unwrap();
        assert_eq!(object["ok"], JsonValue::Bool(true));
        assert_eq!(object["items"].as_array().unwrap()[1].as_str(), Some("🚀"));
    }

    #[test]
    fn rejects_duplicates_and_trailing_content() {
        assert!(parse(r#"{"a":1,"a":2}"#).is_err());
        assert!(parse(r#"{"a":1} prose"#).is_err());
    }

    #[test]
    fn quote_round_trips_controls_and_unicode() {
        let original = "a\n\"b\" 🚀";
        assert_eq!(parse(&quote(original)).unwrap().as_str(), Some(original));
    }
}
