#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Element {
    pub tag: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Element>,
}

impl Element {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
}

pub fn parse_xml(input: &str) -> Result<Element, String> {
    let mut p = Parser {
        src: input.as_bytes(),
        pos: 0,
    };
    p.skip_ws_and_misc()?;
    let root = p.parse_element()?.ok_or_else(|| "SVG file has no root element".to_string())?;
    Ok(root)
}

struct Parser<'a> {
    src: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<u8> {
        self.src.get(self.pos).copied()
    }

    fn starts_with(&self, pat: &[u8]) -> bool {
        self.src[self.pos..].starts_with(pat)
    }

    fn skip_ws(&mut self) {
        while let Some(b) = self.peek() {
            if b.is_ascii_whitespace() {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn skip_until(&mut self, end: &[u8]) -> Result<(), String> {
        while self.pos < self.src.len() {
            if self.starts_with(end) {
                self.pos += end.len();
                return Ok(());
            }
            self.pos += 1;
        }
        Err("unterminated XML comment or declaration".to_string())
    }

    fn skip_ws_and_misc(&mut self) -> Result<(), String> {
        // Skip UTF-8 BOM if present
        if self.starts_with(&[0xEF, 0xBB, 0xBF]) {
            self.pos += 3;
        }
        loop {
            self.skip_ws();
            if self.starts_with(b"<!--") {
                self.pos += 4;
                self.skip_until(b"-->")?;
            } else if self.starts_with(b"<?") {
                self.pos += 2;
                self.skip_until(b"?>")?;
            } else if self.starts_with(b"<!DOCTYPE") || self.starts_with(b"<!doctype") {
                self.pos += 9;
                self.skip_until(b">")?;
            } else {
                break;
            }
        }
        Ok(())
    }

    fn read_name(&mut self) -> String {
        let start = self.pos;
        while let Some(b) = self.peek() {
            if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b':' | b'.') {
                self.pos += 1;
            } else {
                break;
            }
        }
        let raw = std::str::from_utf8(&self.src[start..self.pos]).unwrap_or("");
        // Strip namespace prefix like svg:path -> path
        raw.rsplit(':').next().unwrap_or(raw).to_ascii_lowercase()
    }

    fn read_attr_value(&mut self) -> Result<String, String> {
        let quote = self.peek().ok_or_else(|| "expected attribute quote".to_string())?;
        if quote != b'"' && quote != b'\'' {
            return Err("expected quoted attribute value".to_string());
        }
        self.pos += 1;
        let start = self.pos;
        while let Some(b) = self.peek() {
            if b == quote {
                let raw = std::str::from_utf8(&self.src[start..self.pos])
                    .map_err(|_| "invalid UTF-8 in attribute".to_string())?;
                self.pos += 1;
                return Ok(unescape(raw));
            }
            self.pos += 1;
        }
        Err("unterminated attribute string".to_string())
    }

    fn parse_element(&mut self) -> Result<Option<Element>, String> {
        loop {
            while self.pos < self.src.len() && self.peek() != Some(b'<') {
                self.pos += 1;
            }
            if self.pos >= self.src.len() {
                return Ok(None);
            }
            if self.starts_with(b"<!--") {
                self.pos += 4;
                self.skip_until(b"-->")?;
                continue;
            }
            if self.starts_with(b"<![CDATA[") {
                self.pos += 9;
                self.skip_until(b"]]>")?;
                continue;
            }
            if self.starts_with(b"</") {
                return Ok(None);
            }
            self.pos += 1; // '<'
            let tag = self.read_name();
            if tag.is_empty() {
                return Err("empty XML tag name".to_string());
            }
            let mut attrs = Vec::new();
            let mut self_closing = false;
            loop {
                self.skip_ws();
                if self.starts_with(b"/>") {
                    self.pos += 2;
                    self_closing = true;
                    break;
                }
                if self.starts_with(b">") {
                    self.pos += 1;
                    break;
                }
                if self.pos >= self.src.len() {
                    return Err(format!("unclosed start tag <{tag}>"));
                }
                let attr_name = self.read_name();
                if attr_name.is_empty() {
                    self.pos += 1;
                    continue;
                }
                self.skip_ws();
                if self.peek() == Some(b'=') {
                    self.pos += 1;
                    self.skip_ws();
                    let val = self.read_attr_value()?;
                    attrs.push((attr_name, val));
                } else {
                    attrs.push((attr_name, String::new()));
                }
            }
            let mut children = Vec::new();
            if !self_closing {
                while let Some(child) = self.parse_element()? {
                    children.push(child);
                }
                if self.starts_with(b"</") {
                    self.pos += 2;
                    let _close_tag = self.read_name();
                    self.skip_until(b">")?;
                }
            }
            return Ok(Some(Element {
                tag,
                attrs,
                children,
            }));
        }
    }
}

fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}
