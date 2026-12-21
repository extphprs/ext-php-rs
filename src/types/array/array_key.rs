use crate::{
    boxed::ZBox,
    convert::FromZval,
    error::Error,
    flags::DataType,
    types::{ZendLong, ZendStr, Zval},
};
use std::{
    cmp::Ordering,
    convert::TryFrom,
    fmt::Display,
    hash::{Hash, Hasher},
};

/// Represents the key of a PHP array, which can be either a long or a string.
///
/// Two string keys are equal when their bytes are equal, whatever the variant.
/// So `ArrayKey::String("a".into())`, `ArrayKey::Str("a")` and an
/// `ArrayKey::ZendString` that holds `"a"` are equal and have the same hash.
/// A `Long` key is never equal to a string key, also when the string is
/// numeric. A `Long` key sorts before all string keys. String keys sort by
/// their bytes.
#[derive(Debug, Clone)]
pub enum ArrayKey<'a> {
    /// A numerical key, in the range of a PHP `int`.
    /// In Zend API it's represented by `zend_ulong`, so the value needs to be
    /// cast to `zend_ulong` before passing into Zend functions.
    Long(ZendLong),
    /// A string key.
    String(String),
    /// A string key by reference.
    Str(&'a str),
    /// A PHP `zend_string` key.
    /// Allows bypassing repeated `zend_string_init` allocations and re-hashing
    /// when working with pre-existing or interned PHP strings
    ZendString(&'a ZendStr),
}

/// Parses a string array key as an integer the same way PHP does
/// (`ZEND_HANDLE_NUMERIC_STR`).
///
/// Only canonical decimal integers are numeric: an optional `-` followed by
/// digits without leading zeros, within range. Strings such as `"+1"`, `"-0"`
/// or `"01"` stay string keys.
fn parse_numeric_key(key: &str) -> Option<ZendLong> {
    let digits = key.strip_prefix('-').unwrap_or(key);
    let canonical = match digits.as_bytes() {
        [b'0'] => key == "0",
        [b'1'..=b'9', rest @ ..] => rest.iter().all(u8::is_ascii_digit),
        _ => false,
    };
    if canonical { key.parse().ok() } else { None }
}

impl From<String> for ArrayKey<'_> {
    fn from(value: String) -> Self {
        match parse_numeric_key(&value) {
            Some(index) => Self::Long(index),
            None => Self::String(value),
        }
    }
}

impl TryFrom<ArrayKey<'_>> for String {
    type Error = Error;

    fn try_from(value: ArrayKey<'_>) -> Result<Self, Self::Error> {
        match value {
            ArrayKey::String(s) => Ok(s),
            ArrayKey::Str(s) => Ok(s.to_string()),
            ArrayKey::Long(l) => Ok(l.to_string()),
            ArrayKey::ZendString(s) => s.as_str().map(ToString::to_string),
        }
    }
}

impl TryFrom<ArrayKey<'_>> for i64 {
    type Error = Error;

    #[allow(clippy::useless_conversion, reason = "ZendLong is i32 on 32-bit PHP")]
    fn try_from(value: ArrayKey<'_>) -> Result<Self, Self::Error> {
        let key = match &value {
            ArrayKey::Long(i) => return Ok(i64::from(*i)),
            ArrayKey::String(s) => s.as_str(),
            ArrayKey::Str(s) => s,
            ArrayKey::ZendString(s) => s.as_str().map_err(|_| Error::InvalidUtf8)?,
        };

        parse_numeric_key(key)
            .map(i64::from)
            .ok_or(Error::ZvalConversion(DataType::String))
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord, Hash)]
enum KeyView<'k> {
    Long(ZendLong),
    Bytes(&'k [u8]),
}

impl ArrayKey<'_> {
    #[inline]
    fn view(&self) -> KeyView<'_> {
        match self {
            ArrayKey::Long(key) => KeyView::Long(*key),
            ArrayKey::String(key) => KeyView::Bytes(key.as_bytes()),
            ArrayKey::Str(key) => KeyView::Bytes(key.as_bytes()),
            ArrayKey::ZendString(key) => KeyView::Bytes(key.as_bytes()),
        }
    }

    /// Check if the key is an integer.
    ///
    /// # Returns
    ///
    /// Returns true if the key is an integer, false otherwise.
    #[must_use]
    pub fn is_long(&self) -> bool {
        match self {
            ArrayKey::Long(_) => true,
            ArrayKey::String(_) | ArrayKey::Str(_) | ArrayKey::ZendString(_) => false,
        }
    }
}

impl PartialEq for ArrayKey<'_> {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.view() == other.view()
    }
}

impl Eq for ArrayKey<'_> {}

impl PartialOrd for ArrayKey<'_> {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for ArrayKey<'_> {
    #[inline]
    fn cmp(&self, other: &Self) -> Ordering {
        self.view().cmp(&other.view())
    }
}

impl Hash for ArrayKey<'_> {
    #[inline]
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.view().hash(state);
    }
}

impl Display for ArrayKey<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ArrayKey::Long(key) => write!(f, "{key}"),
            ArrayKey::String(key) => write!(f, "{key}"),
            ArrayKey::Str(key) => write!(f, "{key}"),
            ArrayKey::ZendString(key) => match key.as_str() {
                Ok(key) => write!(f, "{key}"),
                Err(_) => write!(f, "{}", String::from_utf8_lossy(key.as_bytes())),
            },
        }
    }
}

impl<'a> From<&'a str> for ArrayKey<'a> {
    fn from(value: &'a str) -> ArrayKey<'a> {
        match parse_numeric_key(value) {
            Some(index) => ArrayKey::Long(index),
            None => ArrayKey::Str(value),
        }
    }
}

impl<'a> From<i32> for ArrayKey<'a> {
    fn from(index: i32) -> ArrayKey<'a> {
        ArrayKey::Long(ZendLong::from(index))
    }
}

impl<'a> From<i64> for ArrayKey<'a> {
    #[allow(
        clippy::unnecessary_fallible_conversions,
        irrefutable_let_patterns,
        reason = "ZendLong is i32 on 32-bit PHP"
    )]
    fn from(index: i64) -> ArrayKey<'a> {
        if let Ok(index) = ZendLong::try_from(index) {
            ArrayKey::Long(index)
        } else {
            ArrayKey::String(index.to_string())
        }
    }
}

impl<'a> From<u64> for ArrayKey<'a> {
    fn from(index: u64) -> ArrayKey<'a> {
        if let Ok(index) = ZendLong::try_from(index) {
            ArrayKey::Long(index)
        } else {
            ArrayKey::String(index.to_string())
        }
    }
}

impl<'a> From<usize> for ArrayKey<'a> {
    fn from(index: usize) -> ArrayKey<'a> {
        if let Ok(index) = ZendLong::try_from(index) {
            ArrayKey::Long(index)
        } else {
            ArrayKey::String(index.to_string())
        }
    }
}

impl<'a> From<&'a ZBox<ZendStr>> for ArrayKey<'a> {
    fn from(value: &'a ZBox<ZendStr>) -> Self {
        ArrayKey::from(value.as_ref())
    }
}

impl<'a> From<&'a ZendStr> for ArrayKey<'a> {
    fn from(value: &'a ZendStr) -> Self {
        if let Ok(text) = value.as_str()
            && let Some(index) = parse_numeric_key(text)
        {
            return ArrayKey::Long(index);
        }
        ArrayKey::ZendString(value)
    }
}

impl<'a> FromZval<'a> for ArrayKey<'_> {
    const TYPE: DataType = DataType::String;

    fn from_zval(zval: &'a Zval) -> Option<Self> {
        if let Some(key) = zval.long() {
            return Some(ArrayKey::Long(key));
        }
        if let Some(key) = zval.string() {
            return Some(ArrayKey::String(key));
        }
        None
    }
}

#[cfg(test)]
#[cfg(feature = "embed")]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::cmp::Ordering;
    use std::collections::{BTreeMap, HashMap};

    use crate::embed::Embed;
    use crate::error::Error;
    use crate::types::{ArrayKey, ZendLong, ZendStr};

    #[test]
    fn test_string_try_from_array_key() {
        let key = ArrayKey::String("test".to_string());
        let result: crate::error::Result<String, _> = key.try_into();
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), "test".to_string());

        let key = ArrayKey::Str("test");
        let result: crate::error::Result<String, _> = key.try_into();
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), "test".to_string());

        let key = ArrayKey::Long(42);
        let result: crate::error::Result<String, _> = key.try_into();
        assert_eq!(result.unwrap(), "42".to_string());

        let key = ArrayKey::String("42".to_string());
        let result: crate::error::Result<String, _> = key.try_into();
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), "42".to_string());

        let key = ArrayKey::Str("123");
        let result: crate::error::Result<i64, _> = key.try_into();
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), 123);
    }

    #[test]
    fn test_i64_try_from_array_key() {
        let key = ArrayKey::Long(42);
        let result: crate::error::Result<i64, _> = key.try_into();
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), 42);

        let key = ArrayKey::String("42".to_string());
        let result: crate::error::Result<i64, _> = key.try_into();
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), 42);

        let key = ArrayKey::Str("123");
        let result: crate::error::Result<i64, _> = key.try_into();
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), 123);

        let key = ArrayKey::String("not a number".to_string());
        let result: crate::error::Result<i64, _> = key.try_into();
        assert!(result.is_err());
        assert!(matches!(result.unwrap_err(), Error::ZvalConversion(_)));

        for key in ["+1", "01", "-0", "-01"] {
            let result: crate::error::Result<i64, _> = ArrayKey::Str(key).try_into();
            assert!(
                matches!(result, Err(Error::ZvalConversion(_))),
                "{key:?} should not convert to i64"
            );
        }
    }

    #[test]
    fn test_from_str_with_leading_zeros() {
        let key: ArrayKey = "00".into();
        assert_eq!(key, ArrayKey::Str("00"));
        let key: ArrayKey = "071".into();
        assert_eq!(key, ArrayKey::Str("071"));
        let key: ArrayKey = "0".into();
        assert_eq!(key, ArrayKey::Long(0));
    }

    #[test]
    fn test_from_str_matches_php_numeric_keys() {
        let max = ZendLong::MAX.to_string();
        let min = ZendLong::MIN.to_string();
        for (key, expected) in [
            ("1", 1),
            ("-1", -1),
            ("0", 0),
            (max.as_str(), ZendLong::MAX),
            (min.as_str(), ZendLong::MIN),
        ] {
            assert_eq!(ArrayKey::from(key), ArrayKey::Long(expected), "{key:?}");
            assert_eq!(
                ArrayKey::from(key.to_string()),
                ArrayKey::Long(expected),
                "{key:?}"
            );
        }

        let above = (i128::from(ZendLong::MAX) + 1).to_string();
        let below = (i128::from(ZendLong::MIN) - 1).to_string();
        for key in [
            "+1",
            "+0",
            "-0",
            "-01",
            "-",
            "",
            " 1",
            "1 ",
            above.as_str(),
            below.as_str(),
        ] {
            assert_eq!(ArrayKey::from(key), ArrayKey::Str(key), "{key:?}");
            assert_eq!(
                ArrayKey::from(key.to_string()),
                ArrayKey::String(key.to_string()),
                "{key:?}"
            );
        }
    }

    #[test]
    fn test_from_string_with_leading_zeros() {
        let key = ArrayKey::String("042".to_string());
        let result: crate::error::Result<String, _> = key.try_into();
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), "042");
        let key = ArrayKey::String("00".to_string());
        let result: crate::error::Result<String, _> = key.try_into();
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), "00");
        let key = ArrayKey::String("0".to_string());
        let result: crate::error::Result<i64, _> = key.try_into();
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), 0);
    }

    #[test]
    fn string_variants_are_equal_by_bytes() {
        let results = Embed::run(|| {
            let key = ZendStr::new("key", false);
            let zend = ArrayKey::ZendString(&key);
            Some([
                ArrayKey::String("key".to_string()) == zend,
                ArrayKey::Str("key") == zend,
                zend == ArrayKey::String("key".to_string()),
                ArrayKey::String("key".to_string()) == ArrayKey::Str("key"),
            ])
        });
        assert_eq!(results, Some([true; 4]));
        assert_ne!(ArrayKey::Str("1"), ArrayKey::Long(1));
        assert_ne!(ArrayKey::Str("a"), ArrayKey::String("b".to_string()));
    }

    #[test]
    fn hash_map_keyed_by_zend_string_finds_any_string_variant() {
        let found = Embed::run(|| {
            let key = ZendStr::new("key", false);
            let map = HashMap::from([(ArrayKey::ZendString(&key), 1), (ArrayKey::Long(7), 2)]);
            Some((
                map.get(&ArrayKey::String("key".to_string())).copied(),
                map.get(&ArrayKey::Str("key")).copied(),
                map.get(&ArrayKey::Str("7")).copied(),
            ))
        });
        assert_eq!(found, Some((Some(1), Some(1), None)));
    }

    #[test]
    fn btree_map_sorts_long_keys_first_then_string_keys_by_bytes() {
        let (ordered, found) = Embed::run(|| {
            let a = ZendStr::new("a", false);
            let map = BTreeMap::from([
                (ArrayKey::Str("b"), 1),
                (ArrayKey::ZendString(&a), 2),
                (ArrayKey::Long(5), 3),
                (ArrayKey::String("c".to_string()), 4),
                (ArrayKey::Long(-1), 5),
            ]);
            let ordered = map.keys().map(ToString::to_string).collect::<Vec<_>>();
            (ordered, map.get(&ArrayKey::Str("a")).copied())
        });
        assert_eq!(ordered, ["-1", "5", "a", "b", "c"]);
        assert_eq!(found, Some(2));
    }

    #[test]
    fn non_utf8_string_keys_compare_by_bytes() {
        let results = Embed::run(|| {
            let invalid = ZendStr::new(b"a\xff", false);
            let same = ZendStr::new(b"a\xff", false);
            let key = ArrayKey::ZendString(&invalid);
            Some((
                key == ArrayKey::ZendString(&same),
                key.cmp(&ArrayKey::Str("b")),
                key.cmp(&ArrayKey::String("a".to_string())),
                key == ArrayKey::String("a\u{ff}".to_string()),
            ))
        });
        assert_eq!(
            results,
            Some((true, Ordering::Less, Ordering::Greater, false))
        );
    }
}
