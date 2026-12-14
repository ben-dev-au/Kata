// SPDX-License-Identifier: AGPL-3.0-or-later
//! Transit JSON, the format Mochi's newer files are written in, decoded to
//! the same values as its older EDN: a map is an array starting `"^ "`,
//! `"~:name"` a keyword, `"~m123"` a time, and a short code such as `"^4"`
//! stands for a string seen earlier (the write cache, which the reader
//! rebuilds in the same order the writer filled it).

use serde_json::Value as Json;

use crate::ImportError;
use crate::edn::Value;

/// The cache's codes are one or two characters from 44 digits.
const DIGITS: usize = 44;
const CACHE_SIZE: usize = DIGITS * DIGITS;

/// Decodes a parsed Transit JSON document. The strings its cache codes
/// stand for may add up to `budget` bytes, so a short code repeated can't
/// stand for more text than the file could reasonably hold.
pub(crate) fn decode(json: &Json, budget: u64) -> Result<Value, ImportError> {
    Decoder { cache: Vec::new(), next: 0, left: budget }.value(json, false)
}

fn damaged(what: &str) -> ImportError {
    ImportError::Damaged(format!("its Transit data has {what}"))
}

struct Decoder {
    cache: Vec<String>,
    /// Where the next cached string goes; the writer starts over when full.
    next: usize,
    /// Bytes the cache codes may still stand for.
    left: u64,
}

impl Decoder {
    /// A string as written, looked up when it is a cache code, and cached
    /// when the writer would have cached it.
    fn read(&mut self, s: &str, key: bool) -> Result<String, ImportError> {
        if let Some(code) = s.strip_prefix('^').filter(|c| *c != " " && !c.is_empty()) {
            if code.len() > 2 {
                return Err(damaged("a bad cache code"));
            }
            let mut n = 0;
            for c in code.chars() {
                let digit = (c as usize)
                    .checked_sub(48)
                    .filter(|d| *d < DIGITS)
                    .ok_or_else(|| damaged("a bad cache code"))?;
                n = n * DIGITS + digit;
            }
            let found = self.cache.get(n).ok_or_else(|| damaged("a cache code for nothing"))?;
            self.left = self
                .left
                .checked_sub(found.len() as u64)
                .ok_or(ImportError::TooLarge { what: "the text its short codes stand for" })?;
            return Ok(found.clone());
        }
        // The writer counts UTF-16 units, as JavaScript's strings do.
        if s.encode_utf16().nth(3).is_some()
            && (key || s.starts_with("~:") || s.starts_with("~#") || s.starts_with("~$"))
        {
            if self.next == CACHE_SIZE {
                self.next = 0;
            }
            if self.next == self.cache.len() {
                self.cache.push(s.to_string());
            } else {
                self.cache[self.next] = s.to_string();
            }
            self.next += 1;
        }
        Ok(s.to_string())
    }

    fn value(&mut self, json: &Json, key: bool) -> Result<Value, ImportError> {
        Ok(match json {
            Json::Null => Value::Nil,
            Json::Bool(b) => Value::Bool(*b),
            Json::Number(n) => n.as_i64().map_or_else(|| Value::Float(n.as_f64().unwrap_or(0.0)), Value::Int),
            Json::String(s) => {
                let s = self.read(s, key)?;
                scalar(&s)?
            }
            Json::Array(items) => self.array(items)?,
            Json::Object(map) => {
                // Verbose Transit writes maps as objects.
                let mut pairs = Vec::with_capacity(map.len());
                for (k, v) in map {
                    let k = self.read(k, true)?;
                    pairs.push((scalar(&k)?, self.value(v, false)?));
                }
                Value::Map(pairs)
            }
        })
    }

    fn array(&mut self, items: &[Json]) -> Result<Value, ImportError> {
        if items.first().and_then(Json::as_str) == Some("^ ") {
            let rest = &items[1..];
            if !rest.len().is_multiple_of(2) {
                return Err(damaged("a map with a key and no value"));
            }
            let mut pairs = Vec::with_capacity(rest.len() / 2);
            for pair in rest.chunks(2) {
                let k = self.value(&pair[0], true)?;
                pairs.push((k, self.value(&pair[1], false)?));
            }
            return Ok(Value::Map(pairs));
        }
        let mut out = Vec::with_capacity(items.len());
        for (i, item) in items.iter().enumerate() {
            // A two-item array whose first is a tag is a tagged value.
            if let (0, 2, Some(first)) = (i, items.len(), item.as_str()) {
                let first = self.read(first, false)?;
                if let Some(tag) = first.strip_prefix("~#") {
                    return self.tagged(tag, &items[1]);
                }
                out.push(scalar(&first)?);
                continue;
            }
            out.push(self.value(item, false)?);
        }
        Ok(Value::List(out))
    }

    fn tagged(&mut self, tag: &str, rep: &Json) -> Result<Value, ImportError> {
        match tag {
            "set" | "list" => Ok(Value::List(self.value(rep, false)?.items().to_vec())),
            "cmap" => {
                let flat = self.value(rep, false)?;
                let items = flat.items();
                if items.len() % 2 != 0 {
                    return Err(damaged("a map with a key and no value"));
                }
                Ok(Value::Map(items.chunks(2).map(|p| (p[0].clone(), p[1].clone())).collect()))
            }
            "'" => self.value(rep, false),
            _ => Ok(self.value(rep, false)?),
        }
    }
}

/// A string's meaning, once any cache code is resolved.
fn scalar(s: &str) -> Result<Value, ImportError> {
    let Some(rest) = s.strip_prefix('~') else { return Ok(Value::Str(s.to_string())) };
    let mut chars = rest.chars();
    let tag = chars.next();
    let body = chars.as_str();
    Ok(match tag {
        Some('~' | '^' | '`') => Value::Str(rest.to_string()),
        Some(':') => Value::Keyword(body.to_string()),
        Some('_') => Value::Nil,
        Some('?') => Value::Bool(body == "t"),
        Some('m') => Value::Inst(body.parse().map_err(|_| damaged("a bad time"))?),
        Some('t') => Value::Inst(crate::edn::rfc3339_ms(body).ok_or_else(|| damaged("a bad time"))?),
        Some('i' | 'n') => body.parse().map_or_else(|_| Value::Str(body.to_string()), Value::Int),
        Some('d' | 'f') => body.parse().map_or_else(|_| Value::Str(body.to_string()), Value::Float),
        // Symbols, ids, links and anything newer: kept as text.
        _ => Value::Str(body.to_string()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_codes_stand_for_earlier_strings() {
        let json: Json = serde_json::from_str(
            r#"["^ ","~:name","a","~:cards",[["^ ","^0","b"]],"~:tags",["~#set",["x"]]]"#,
        )
        .unwrap();
        let v = decode(&json, u64::MAX).unwrap();
        assert_eq!(v.get("name"), Some(&Value::Str("a".into())));
        assert_eq!(v.get("cards").unwrap().items()[0].get("name"), Some(&Value::Str("b".into())));
        assert_eq!(v.get("tags").unwrap().items(), [Value::Str("x".into())]);
        assert!(decode(&serde_json::from_str(r#"["^ ","^9","a"]"#).unwrap(), u64::MAX).is_err());
    }

    #[test]
    fn a_long_text_key_is_cached_too() {
        let json: Json = serde_json::from_str(r#"["^ ","title","a","sub",["^ ","^0","b"]]"#).unwrap();
        assert_eq!(
            decode(&json, u64::MAX).unwrap().get("sub").unwrap().get("title"),
            Some(&Value::Str("b".into()))
        );
    }
}
