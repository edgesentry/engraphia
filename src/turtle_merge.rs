use crate::prov::TurtleGraph;
use std::collections::BTreeMap;

const PREFIXES: [(&str, &str); 8] = [
    ("prov", "http://www.w3.org/ns/prov#"),
    ("priora", "https://edgesentry.io/priora/ontology/lineage#"),
    ("dcterms", "http://purl.org/dc/terms/"),
    ("rdfs", "http://www.w3.org/2000/01/rdf-schema#"),
    ("sc", "https://schema.org/"),
    ("xsd", "http://www.w3.org/2001/XMLSchema#"),
    (
        "otg",
        "https://edgesentry.io/ontographia/ontology/provenance#",
    ),
    (
        "engraphia",
        "https://edgesentry.io/engraphia/ontology/provenance#",
    ),
];

enum ParsedObject {
    Iri(String),
    PrefixedName(String),
    Literal(String, Option<String>),
}

struct Parser<'a> {
    input: &'a str,
    position: usize,
    prefixes: BTreeMap<String, String>,
}

impl<'a> Parser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            input,
            position: 0,
            prefixes: BTreeMap::new(),
        }
    }

    fn error(&self, message: &str) -> String {
        format!("Turtle subset error at byte {}: {message}", self.position)
    }

    fn peek(&self) -> Option<u8> {
        self.input.as_bytes().get(self.position).copied()
    }

    fn consume(&mut self, expected: &str) -> bool {
        if self.input[self.position..].starts_with(expected) {
            self.position += expected.len();
            true
        } else {
            false
        }
    }

    fn expect(&mut self, expected: &str) -> Result<(), String> {
        if self.consume(expected) {
            Ok(())
        } else {
            Err(self.error(&format!("expected {expected:?}")))
        }
    }

    fn skip_whitespace(&mut self) {
        while let Some(ch) = self.input[self.position..].chars().next() {
            if !ch.is_whitespace() {
                break;
            }
            self.position += ch.len_utf8();
        }
    }

    fn parse_iri(&mut self) -> Result<String, String> {
        self.expect("<")?;
        let start = self.position;
        while let Some(ch) = self.input[self.position..].chars().next() {
            match ch {
                '>' => {
                    let iri = self.input[start..self.position].to_string();
                    self.position += 1;
                    if iri.is_empty() {
                        return Err(self.error("empty IRIs are not supported"));
                    }
                    return Ok(iri);
                }
                '<' | '\\' | '\n' | '\r' => {
                    return Err(self.error("unsupported character in IRI"));
                }
                ch if ch.is_control() => {
                    return Err(self.error("control character in IRI"));
                }
                _ => self.position += ch.len_utf8(),
            }
        }
        Err(self.error("unterminated IRI"))
    }

    fn parse_prefix_declaration(&mut self) -> Result<(), String> {
        self.expect("@prefix")?;
        if !self.input[self.position..]
            .chars()
            .next()
            .is_some_and(char::is_whitespace)
        {
            return Err(self.error("expected whitespace after @prefix"));
        }
        self.skip_whitespace();
        let start = self.position;
        while self
            .peek()
            .is_some_and(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        {
            self.position += 1;
        }
        if self.position == start {
            return Err(self.error("missing prefix name"));
        }
        let prefix = self.input[start..self.position].to_string();
        self.expect(":")?;
        self.skip_whitespace();
        let iri = self.parse_iri()?;
        self.skip_whitespace();
        self.expect(".")?;
        let expected = PREFIXES
            .iter()
            .find_map(|(name, expected_iri)| (*name == prefix).then_some(*expected_iri));
        if expected != Some(iri.as_str()) {
            return Err(self.error("unknown or inconsistent prefix declaration"));
        }
        if self.prefixes.insert(prefix, iri).is_some() {
            return Err(self.error("duplicate prefix declaration"));
        }
        Ok(())
    }

    fn parse_prefixed_name(&mut self) -> Result<String, String> {
        let start = self.position;
        while self
            .peek()
            .is_some_and(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        {
            self.position += 1;
        }
        let prefix_end = self.position;
        self.expect(":")?;
        while self
            .peek()
            .is_some_and(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        {
            self.position += 1;
        }
        if self.position == prefix_end + 1 {
            return Err(self.error("missing local name"));
        }
        let name = self.input[start..self.position].to_string();
        let prefix = &self.input[start..prefix_end];
        if !self.prefixes.contains_key(prefix) {
            return Err(self.error("use of an undeclared prefix"));
        }
        Ok(name)
    }

    fn parse_hex_escape(&mut self) -> Result<char, String> {
        let end = self.position + 4;
        let digits = self
            .input
            .get(self.position..end)
            .ok_or_else(|| self.error("short Unicode escape"))?;
        if !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(self.error("invalid Unicode escape"));
        }
        self.position = end;
        let value =
            u32::from_str_radix(digits, 16).map_err(|_| self.error("invalid Unicode escape"))?;
        char::from_u32(value).ok_or_else(|| self.error("invalid Unicode scalar value"))
    }

    fn parse_quoted_string(&mut self) -> Result<String, String> {
        self.expect("\"")?;
        let mut value = String::new();
        loop {
            let Some(ch) = self.input[self.position..].chars().next() else {
                return Err(self.error("unterminated string literal"));
            };
            match ch {
                '"' => {
                    self.position += 1;
                    return Ok(value);
                }
                '\\' => {
                    self.position += 1;
                    let Some(escape) = self.peek() else {
                        return Err(self.error("unterminated escape"));
                    };
                    self.position += 1;
                    match escape {
                        b'\\' => value.push('\\'),
                        b'"' => value.push('"'),
                        b'n' => value.push('\n'),
                        b'r' => value.push('\r'),
                        b't' => value.push('\t'),
                        b'u' => value.push(self.parse_hex_escape()?),
                        _ => return Err(self.error("unsupported string escape")),
                    }
                }
                ch if ch.is_control() => {
                    return Err(self.error("unescaped control character in string literal"));
                }
                _ => {
                    value.push(ch);
                    self.position += ch.len_utf8();
                }
            }
        }
    }

    fn parse_object(&mut self) -> Result<ParsedObject, String> {
        match self.peek() {
            Some(b'<') => self.parse_iri().map(ParsedObject::Iri),
            Some(b'"') => {
                let value = self.parse_quoted_string()?;
                let datatype = if self.consume("^^") {
                    Some(self.parse_prefixed_name()?)
                } else {
                    None
                };
                Ok(ParsedObject::Literal(value, datatype))
            }
            Some(_) => self.parse_prefixed_name().map(ParsedObject::PrefixedName),
            None => Err(self.error("missing object")),
        }
    }

    fn parse_predicate(&mut self) -> Result<String, String> {
        if self.peek() == Some(b'a')
            && self
                .input
                .as_bytes()
                .get(self.position + 1)
                .is_some_and(|byte| byte.is_ascii_whitespace())
        {
            self.position += 1;
            return Ok("a".to_string());
        }
        if self.peek() == Some(b'<') {
            return self.parse_iri().map(|iri| format!("<{iri}>"));
        }
        self.parse_prefixed_name()
    }

    fn add_object(
        &self,
        graph: &mut TurtleGraph,
        subject: &str,
        predicate: &str,
        object: ParsedObject,
    ) {
        match object {
            ParsedObject::Iri(iri) => graph.add_iri(subject, predicate, &iri),
            ParsedObject::PrefixedName(name) => graph.add_object(subject, predicate, name),
            ParsedObject::Literal(value, Some(datatype)) => {
                graph.add_typed_literal(subject, predicate, &value, &datatype);
            }
            ParsedObject::Literal(value, None) => graph.add_literal(subject, predicate, &value),
        }
    }

    fn parse_document(mut self, graph: &mut TurtleGraph) -> Result<(), String> {
        loop {
            self.skip_whitespace();
            if self.position == self.input.len() {
                return Ok(());
            }
            if self.consume("@prefix") {
                self.position -= "@prefix".len();
                self.parse_prefix_declaration()?;
                continue;
            }
            let subject = self.parse_iri()?;
            loop {
                self.skip_whitespace();
                let predicate = self.parse_predicate()?;
                loop {
                    self.skip_whitespace();
                    let object = self.parse_object()?;
                    self.add_object(graph, &subject, &predicate, object);
                    self.skip_whitespace();
                    if !self.consume(",") {
                        break;
                    }
                }
                self.skip_whitespace();
                if !self.consume(";") {
                    break;
                }
            }
            self.skip_whitespace();
            self.expect(".")?;
        }
    }
}

pub(crate) fn merge_turtle(graph: &mut TurtleGraph, input: &str) -> Result<(), String> {
    Parser::new(input).parse_document(graph)
}
