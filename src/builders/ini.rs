use crate::ffi::{
    php_ini_builder, php_ini_builder_define, php_ini_builder_prepend, php_ini_builder_quoted,
    php_ini_builder_unquoted,
};
use crate::sapi::ext_php_rs_php_ini_builder_deinit;
use crate::util::CStringScope;
use std::ffi::CStr;
use std::fmt::Display;
use std::ops::Deref;

/// The reason [`IniBuilder`] refused a name or a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum IniBuilderError {
    /// The text contains a NUL byte.
    #[error("INI text cannot contain a NUL byte")]
    Nul,
    /// The text contains `\r` or `\n`, which would start a new INI directive.
    #[error("INI text cannot contain a line break")]
    LineBreak,
    /// A quoted value contains `"`, which ends the quotes, or `${`, which
    /// expands an environment variable.
    #[error("a quoted INI value cannot contain `\"` or `${{`")]
    Quote,
}

fn check(text: &str) -> Result<(), IniBuilderError> {
    if text.contains('\0') {
        Err(IniBuilderError::Nul)
    } else if text.contains(['\r', '\n']) {
        Err(IniBuilderError::LineBreak)
    } else {
        Ok(())
    }
}

/// A builder for creating INI configurations.
///
/// The names and values of [`Self::unquoted`], [`Self::quoted`] and
/// [`Self::define`] cannot contain a line break, so each call adds exactly one
/// directive. [`Self::prepend`] adds its text as it is.
pub struct IniBuilder {
    // Safety invariant: `inner.value` is null and `inner.length` is 0, or
    // `inner.value` points to a `malloc` allocation of at least
    // `inner.length + 1` bytes that this builder owns, whose first
    // `inner.length` bytes are initialized and whose byte at `inner.length`
    // is 0.
    inner: php_ini_builder,
}

impl Default for IniBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl IniBuilder {
    /// Creates a new INI builder.
    ///
    /// # Examples
    ///
    /// ```
    /// # use ext_php_rs::builders::IniBuilder;
    /// let mut builder = IniBuilder::new();
    /// ```
    #[must_use]
    pub fn new() -> IniBuilder {
        IniBuilder {
            inner: php_ini_builder {
                value: std::ptr::null_mut(),
                length: 0,
            },
        }
    }

    fn terminate(&mut self) {
        // SAFETY: every `php_ini_builder_*` call goes through
        // `php_ini_builder_realloc`, which reserves `length + delta + 1` bytes
        // and then adds at most `delta` to `length`
        // (https://github.com/php/php-src/blob/d7edfa9140f0b370262e0b5e115e02ffb5a079de/main/php_ini_builder.h#L60-L64),
        // so `value` is non-null and byte `length` is inside the allocation.
        // `&mut self` excludes every `&CStr` that `finish` returned. Writing
        // the 0 restores the type invariant.
        unsafe { self.inner.value.add(self.inner.length).write(0) };
    }

    /// Adds `value` at the start of the INI text, as it is.
    ///
    /// No line break is added, and `value` is not checked: it can hold
    /// several directives. Never pass it text that a user controls.
    ///
    /// # Errors
    ///
    /// [`IniBuilderError::Nul`] if `value` contains a NUL byte.
    ///
    /// # Examples
    ///
    /// ```
    /// # use ext_php_rs::builders::IniBuilder;
    /// let mut builder = IniBuilder::new();
    /// builder.prepend("foo=bar\n").unwrap();
    /// ```
    pub fn prepend<V: AsRef<str>>(&mut self, value: V) -> Result<(), IniBuilderError> {
        let value = value.as_ref();
        if value.contains('\0') {
            return Err(IniBuilderError::Nul);
        }
        // SAFETY: `inner` satisfies the type invariant, which is what
        // `php_ini_builder_prepend` expects of its builder. It reads `value.len()`
        // bytes from `value` and does not keep the pointer.
        unsafe { php_ini_builder_prepend(&raw mut self.inner, value.as_ptr().cast(), value.len()) };
        self.terminate();
        Ok(())
    }

    /// Adds the line `name=value`.
    ///
    /// # Errors
    ///
    /// [`IniBuilderError::Nul`] or [`IniBuilderError::LineBreak`] if `name` or
    /// `value` contains a NUL byte or a line break.
    ///
    /// # Examples
    ///
    /// ```
    /// # use ext_php_rs::builders::IniBuilder;
    /// let mut builder = IniBuilder::new();
    /// builder.unquoted("foo", "bar").unwrap();
    /// ```
    pub fn unquoted<N, V>(&mut self, name: N, value: V) -> Result<(), IniBuilderError>
    where
        N: AsRef<str>,
        V: AsRef<str>,
    {
        let name = name.as_ref();
        let value = value.as_ref();
        check(name)?;
        check(value)?;
        // SAFETY: see `prepend`. It reads `name.len()` bytes from `name` and
        // `value.len()` bytes from `value`.
        unsafe {
            php_ini_builder_unquoted(
                &raw mut self.inner,
                name.as_ptr().cast(),
                name.len(),
                value.as_ptr().cast(),
                value.len(),
            );
        }
        self.terminate();
        Ok(())
    }

    /// Adds the line `name="value"`.
    ///
    /// # Errors
    ///
    /// [`IniBuilderError::Nul`] or [`IniBuilderError::LineBreak`] if `name` or
    /// `value` contains a NUL byte or a line break, and
    /// [`IniBuilderError::Quote`] if `value` contains `"` or `${`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use ext_php_rs::builders::IniBuilder;
    /// let mut builder = IniBuilder::new();
    /// builder.quoted("foo", "bar").unwrap();
    /// ```
    pub fn quoted<N, V>(&mut self, name: N, value: V) -> Result<(), IniBuilderError>
    where
        N: AsRef<str>,
        V: AsRef<str>,
    {
        let name = name.as_ref();
        let value = value.as_ref();
        check(name)?;
        check(value)?;
        if value.contains('"') || value.contains("${") {
            return Err(IniBuilderError::Quote);
        }
        // SAFETY: see `unquoted`.
        unsafe {
            php_ini_builder_quoted(
                &raw mut self.inner,
                name.as_ptr().cast(),
                name.len(),
                value.as_ptr().cast(),
                value.len(),
            );
        }
        self.terminate();
        Ok(())
    }

    /// Adds `value` as one line, like the `-d` option of the PHP CLI.
    ///
    /// `foo` becomes `foo=1`. When the value after `=` starts with a character
    /// that is not alphanumeric or a quote, PHP quotes it.
    ///
    /// # Errors
    ///
    /// [`IniBuilderError::Nul`] or [`IniBuilderError::LineBreak`] if `value`
    /// contains a NUL byte or a line break.
    ///
    /// # Examples
    ///
    /// ```
    /// # use ext_php_rs::builders::IniBuilder;
    /// let mut builder = IniBuilder::new();
    /// builder.define("foo=bar").unwrap();
    /// ```
    pub fn define<V: AsRef<str>>(&mut self, value: V) -> Result<(), IniBuilderError> {
        let value = value.as_ref();
        check(value)?;
        let raw = CStringScope::new(value).map_err(|_| IniBuilderError::Nul)?;
        // SAFETY: see `prepend`. `raw` is a NUL-terminated copy of `value`
        // that lives until the end of this function.
        unsafe { php_ini_builder_define(&raw mut self.inner, *raw) };
        self.terminate();
        Ok(())
    }

    /// Returns the INI text.
    ///
    /// # Examples
    ///
    /// ```
    /// # use ext_php_rs::builders::IniBuilder;
    /// let mut builder = IniBuilder::new();
    /// builder.define("foo=bar").unwrap();
    /// assert_eq!(builder.finish(), c"foo=bar\n");
    /// ```
    #[must_use]
    pub fn finish(&self) -> &CStr {
        if self.inner.value.is_null() {
            return c"";
        }
        // SAFETY: by the type invariant, `value` points to an initialized
        // allocation whose byte `length` is 0. Only `&mut self` methods write
        // to it, and `&self` excludes them for the lifetime of the result.
        unsafe { CStr::from_ptr(self.inner.value) }
    }
}

impl Display for IniBuilder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let content: &str = self.as_ref();
        write!(f, "{content}")
    }
}

impl Deref for IniBuilder {
    type Target = str;

    fn deref(&self) -> &Self::Target {
        self.as_ref()
    }
}

impl From<IniBuilder> for String {
    fn from(builder: IniBuilder) -> Self {
        let temp: &str = builder.as_ref();
        temp.to_string()
    }
}

impl AsRef<CStr> for IniBuilder {
    fn as_ref(&self) -> &CStr {
        self.finish()
    }
}

impl AsRef<str> for IniBuilder {
    fn as_ref(&self) -> &str {
        self.finish().to_str().unwrap_or("")
    }
}

impl Drop for IniBuilder {
    fn drop(&mut self) {
        if !self.inner.value.is_null() {
            // SAFETY: by the type invariant, `value` is a `malloc` allocation
            // that this builder owns, and nothing uses it after the drop.
            unsafe { ext_php_rs_php_ini_builder_deinit(&raw mut self.inner) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ini_builder_prepend() {
        let mut builder = IniBuilder::new();
        builder.prepend("foo=bar").expect("should prepend value");

        let ini = builder.finish();
        assert!(!ini.is_empty());
        assert_eq!(ini, c"foo=bar");
    }

    #[test]
    fn test_ini_builder_unquoted() {
        let mut builder = IniBuilder::new();
        builder
            .unquoted("baz", "qux")
            .expect("should add unquoted value");

        let ini = builder.finish();
        assert!(!ini.is_empty());
        assert_eq!(ini, c"baz=qux\n");
    }

    #[test]
    fn test_ini_builder_quoted() {
        let mut builder = IniBuilder::new();
        builder
            .quoted("quux", "corge")
            .expect("should add quoted value");

        let ini = builder.finish();
        assert!(!ini.is_empty());
        assert_eq!(ini, c"quux=\"corge\"\n");
    }

    #[test]
    fn test_ini_builder_define() {
        let mut builder = IniBuilder::new();
        builder
            .define("grault=garply")
            .expect("should define value");

        let ini = builder.finish();
        assert!(!ini.is_empty());
        assert_eq!(ini, c"grault=garply\n");
    }

    #[test]
    fn test_ini_builder_null_byte_error() {
        let mut builder = IniBuilder::new();
        assert_eq!(builder.prepend("key=val\0ue"), Err(IniBuilderError::Nul));
        assert_eq!(builder.unquoted("k\0", "v"), Err(IniBuilderError::Nul));
        assert_eq!(builder.define("k=v\0"), Err(IniBuilderError::Nul));
    }

    #[test]
    fn line_breaks_cannot_add_a_directive() {
        let mut builder = IniBuilder::new();
        assert_eq!(
            builder.unquoted("a", "1\nextension=evil.so"),
            Err(IniBuilderError::LineBreak)
        );
        assert_eq!(
            builder.unquoted("a\rb", "1"),
            Err(IniBuilderError::LineBreak)
        );
        assert_eq!(
            builder.quoted("a\nextension", "evil.so"),
            Err(IniBuilderError::LineBreak)
        );
        assert_eq!(
            builder.quoted("a", "1\r\nextension=evil.so"),
            Err(IniBuilderError::LineBreak)
        );
        assert_eq!(
            builder.define("a=1\nextension=evil.so"),
            Err(IniBuilderError::LineBreak)
        );
        assert_eq!(builder.finish(), c"");
    }

    #[test]
    fn quoted_value_cannot_close_quotes_or_expand() {
        let mut builder = IniBuilder::new();
        assert_eq!(
            builder.quoted("a", "x\" b=\"y"),
            Err(IniBuilderError::Quote)
        );
        assert_eq!(builder.quoted("a", "${HOME}"), Err(IniBuilderError::Quote));
        assert!(builder.quoted("a", "$HOME {x}").is_ok());
        assert_eq!(builder.finish(), c"a=\"$HOME {x}\"\n");
    }

    #[test]
    fn finish_keeps_earlier_results_valid() {
        let mut builder = IniBuilder::new();
        builder.unquoted("a", "1").expect("should add a");
        let first = builder.finish();
        let second = builder.finish();
        assert_eq!(first, c"a=1\n");
        assert_eq!(second, c"a=1\n");
        builder.prepend("b=2\n").expect("should prepend b");
        assert_eq!(builder.finish(), c"b=2\na=1\n");
    }

    #[test]
    fn test_ini_builder_empty_values() {
        let mut builder = IniBuilder::new();
        assert!(builder.unquoted("", "").is_ok());
    }
}
