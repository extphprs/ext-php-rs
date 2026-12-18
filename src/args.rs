//! Builder and objects relating to function and method arguments.

use std::{ffi::CString, ptr};

use crate::{
    convert::{FromZvalMut, IntoZvalDyn},
    describe::{Parameter, abi},
    error::{Error, Result},
    ffi::{zend_internal_arg_info, zend_wrong_parameters_count_error},
    flags::DataType,
    types::Zval,
    zend::ZendType,
};

/// Argument info tables of a class's or enum's methods, one per method.
///
/// The Zend engine borrows these for the life of the process, so they must be
/// parked in something that lives that long.
pub type ArgInfoTables = Box<[Box<[ArgInfo]>]>;

/// Represents an argument to a function.
#[must_use]
#[derive(Debug)]
#[allow(clippy::struct_excessive_bools)]
pub struct Arg<'a> {
    name: String,
    r#type: DataType,
    as_ref: bool,
    allow_null: bool,
    pub(crate) variadic: bool,
    pub(crate) sensitive: bool,
    /// Declared without a type, see [`Arg::untyped`].
    untyped: bool,
    /// The other members of a union type, see [`Arg::or`].
    #[expect(
        clippy::box_collection,
        reason = "`Arg` travels in `Result::Err` (`consume`): a thin pointer keeps it under `result_large_err`"
    )]
    union: Option<Box<Vec<DataType>>>,
    default_value: Option<String>,
    zval: Option<&'a mut Zval>,
    variadic_zvals: Vec<Option<&'a mut Zval>>,
}

impl<'a> Arg<'a> {
    /// Creates a new argument.
    ///
    /// # Parameters
    ///
    /// * `name` - The name of the parameter.
    /// * `_type` - The type of the parameter.
    pub fn new<T: Into<String>>(name: T, r#type: DataType) -> Self {
        Arg {
            name: name.into(),
            r#type,
            untyped: false,
            union: None,
            as_ref: false,
            allow_null: false,
            variadic: false,
            sensitive: false,
            default_value: None,
            zval: None,
            variadic_zvals: vec![],
        }
    }

    /// Creates an argument whose type, nullability and pass-by-reference
    /// flag come from the Rust type it is extracted into.
    ///
    /// # Parameters
    ///
    /// * `name` - The name of the parameter.
    pub fn of<T: FromZvalMut<'a>>(name: impl Into<String>) -> Self {
        Self::typed(name, T::TYPE, T::NULLABLE, T::BY_REF)
    }

    pub(crate) fn typed(
        name: impl Into<String>,
        r#type: DataType,
        allow_null: bool,
        as_ref: bool,
    ) -> Self {
        Arg {
            name: name.into(),
            r#type,
            as_ref,
            allow_null,
            variadic: false,
            sensitive: false,
            untyped: false,
            union: None,
            default_value: None,
            zval: None,
            variadic_zvals: vec![],
        }
    }

    /// Creates an argument declared without a type, as PHP declares
    /// `function f($value)`: reflection reports no type, and a method that
    /// overrides it may declare its parameter with any type or none.
    ///
    /// The Rust side still converts the value as its own type, usually
    /// `&Zval`.
    pub fn untyped<T: Into<String>>(name: T) -> Self {
        Self {
            untyped: true,
            ..Self::new(name, DataType::Mixed)
        }
    }

    /// Adds `r#type` to the argument's type, making it a union:
    /// `Arg::new("value", DataType::Long).or(DataType::Double)` declares
    /// `int|float $value`.
    ///
    /// The argument's type and every member are `bool`, `int`, `float`,
    /// `string`, `array` or `object`, and a member can also be `null`. Any
    /// other type (a class, `iterable`, `resource`, `mixed`, ...), or a union
    /// on an [`Arg::untyped`] argument, fails
    /// [`FunctionBuilder::build`](crate::builders::FunctionBuilder::build) with
    /// [`Error::InvalidUnionType`].
    ///
    /// The type is what reflection and PHP's inheritance checks see: release
    /// builds of PHP do not check an internal function's arguments against
    /// it, so the handler receives what the caller passed and must check it.
    pub fn or(mut self, r#type: DataType) -> Self {
        self.union.get_or_insert_with(Box::default).push(r#type);
        self
    }

    /// Sets the argument as a reference.
    #[allow(clippy::wrong_self_convention)]
    pub fn as_ref(mut self) -> Self {
        self.as_ref = true;
        self
    }

    /// Sets the argument as variadic.
    pub fn is_variadic(mut self) -> Self {
        self.variadic = true;
        self
    }

    /// Marks the argument `#[\SensitiveParameter]`: exception traces show a
    /// `SensitiveParameterValue` in its place instead of the value. It has no
    /// effect before PHP 8.2, which introduced the attribute.
    pub fn sensitive(mut self) -> Self {
        self.sensitive = true;
        self
    }

    /// Sets the argument as nullable.
    pub fn allow_null(mut self) -> Self {
        self.allow_null = true;
        self
    }

    /// Sets the default value for the argument.
    pub fn default<T: Into<String>>(mut self, default: T) -> Self {
        self.default_value = Some(default.into());
        self
    }

    /// Attempts to consume the argument, converting the inner type into `T`.
    /// Upon success, the result is returned in a [`Result`].
    ///
    /// As this function consumes, it cannot return a reference to the
    /// underlying zval.
    ///
    /// # Errors
    ///
    /// If the conversion fails (or the argument contains no value), the
    /// argument is returned in an [`Err`] variant.
    pub fn consume<T>(mut self) -> Result<T, Self>
    where
        for<'b> T: FromZvalMut<'b>,
    {
        self.zval
            .as_mut()
            .and_then(|zv| T::from_zval_mut(zv.dereference_mut()))
            .ok_or(self)
    }

    /// Attempts to retrieve the value of the argument.
    /// This will be None until the [`ArgParser`] is used to parse
    /// the arguments.
    pub fn val<T>(&'a mut self) -> Option<T>
    where
        T: FromZvalMut<'a>,
    {
        self.zval
            .as_mut()
            .and_then(|zv| T::from_zval_mut(zv.dereference_mut()))
    }

    /// Gets all the variadic values for this Rust argument. The result does not
    /// contain a value that cannot be converted into `T`.
    /// [`try_variadic_vals`](Self::try_variadic_vals) rejects it.
    pub fn variadic_vals<T>(&'a mut self) -> Vec<T>
    where
        T: FromZvalMut<'a>,
    {
        self.variadic_zvals
            .iter_mut()
            .filter_map(|zv| zv.as_mut())
            .filter_map(|zv| T::from_zval_mut(zv.dereference_mut()))
            .collect()
    }

    /// Gets all the variadic values for this Rust argument.
    ///
    /// # Errors
    ///
    /// Returns the error of the first value that cannot be converted into `T`,
    /// see [`FromZvalMut::try_from_zval_mut`].
    pub fn try_variadic_vals<T>(&'a mut self) -> Result<Vec<T>>
    where
        T: FromZvalMut<'a>,
    {
        self.variadic_zvals
            .iter_mut()
            .filter_map(|zv| zv.as_mut())
            .map(|zv| T::try_from_zval_mut(zv.dereference_mut()))
            .collect()
    }

    /// Attempts to return a reference to the arguments internal Zval.
    ///
    /// # Returns
    ///
    /// * `Some(&Zval)` - The internal zval.
    /// * `None` - The argument was empty.
    // TODO: Figure out if we can change this
    #[allow(clippy::mut_mut)]
    pub fn zval(&mut self) -> Option<&mut &'a mut Zval> {
        self.zval.as_mut()
    }

    /// Attempts to call the argument as a callable with a list of arguments to
    /// pass to the function. Note that a thrown exception inside the
    /// callable is not detectable, therefore you should check if the return
    /// value is valid rather than unwrapping. Returns a result containing the
    /// return value of the function, or an error.
    ///
    /// You should not call this function directly, rather through the
    /// [`call_user_func`](crate::call_user_func) macro.
    ///
    /// # Parameters
    ///
    /// * `params` - A list of parameters to call the function with.
    ///
    /// # Errors
    ///
    /// * `Error::Callable` - The argument is not callable.
    // TODO: Measure this
    #[allow(clippy::inline_always)]
    #[inline(always)]
    pub fn try_call(&self, params: Vec<&dyn IntoZvalDyn>) -> Result<Zval> {
        self.zval.as_ref().ok_or(Error::Callable)?.try_call(params)
    }

    /// Returns the internal PHP argument info.
    ///
    /// An optional nullable argument without an explicit default reports
    /// `null` as its default, the same way PHP declares `?T $x = null`.
    pub(crate) fn as_arg_info(&self, optional: bool) -> Result<ArgInfo> {
        let default_value = match &self.default_value {
            Some(val) => Some(val.as_str()),
            None if optional && self.allow_null && !self.variadic => Some("null"),
            None => None,
        };
        let union = self.union.as_deref().map_or(&[][..], Vec::as_slice);
        let declaration = format!("parameter ${}", self.name);
        let type_ = if self.untyped {
            if !union.is_empty() {
                return Err(Error::InvalidUnionType(format!(
                    "{declaration}: an untyped parameter has no type to join"
                )));
            }
            ZendType::empty(self.as_ref, self.variadic)
        } else {
            let mut type_ =
                ZendType::empty_from_type(self.r#type, self.as_ref, self.variadic, self.allow_null)
                    .ok_or(Error::ZvalConversion(self.r#type))?;
            ZendType::add_union(&mut type_, &declaration, self.r#type, union)?;
            type_
        };
        Ok(ArgInfo {
            name: CString::new(self.name.as_str())?.into_raw(),
            type_,
            default_value: match default_value {
                Some(val) => CString::new(val)?.into_raw(),
                None => ptr::null(),
            },
        })
    }
}

impl From<Arg<'_>> for Parameter {
    fn from(val: Arg<'_>) -> Self {
        Parameter {
            name: val.name.into(),
            ty: if val.untyped { None } else { Some(val.r#type) }.into(),
            nullable: val.allow_null,
            variadic: val.variadic,
            default: val.default_value.map(abi::RString::from).into(),
        }
    }
}

/// Internal argument information used by Zend.
pub type ArgInfo = zend_internal_arg_info;

/// Frees the name, default value and class name of an argument info entry.
///
/// # Safety
///
/// `info` comes from [`Arg::as_arg_info`], nothing else frees its strings,
/// and the engine no longer reads them.
pub(crate) unsafe fn free_arg_info(info: &ArgInfo) {
    // SAFETY: `as_arg_info` set `name` and a non-null `default_value` from
    // `CString::into_raw` and built `type_` with `ZendType::empty_from_type`,
    // and the caller owns them.
    unsafe {
        drop(CString::from_raw(info.name.cast_mut()));
        if !info.default_value.is_null() {
            drop(CString::from_raw(info.default_value.cast_mut()));
        }
        info.type_.free_class_name();
    }
}

/// Number of required parameters for a signature, given for every parameter
/// whether it may be omitted (nullable or defaulted).
///
/// Follows the PHP rule: only the trailing run of omittable parameters is
/// optional, an omittable parameter followed by a required one stays required.
#[must_use]
pub const fn required_count(omittable: &[bool]) -> usize {
    let mut required = omittable.len();
    while required > 0 && omittable[required - 1] {
        required -= 1;
    }
    required
}

/// Parses the arguments of a function.
#[must_use]
pub struct ArgParser<'a, 'b> {
    args: Vec<&'b mut Arg<'a>>,
    min_num_args: Option<usize>,
    arg_zvals: Vec<Option<&'a mut Zval>>,
}

impl<'a, 'b> ArgParser<'a, 'b> {
    /// Builds a new function argument parser.
    pub fn new(arg_zvals: Vec<Option<&'a mut Zval>>) -> Self {
        ArgParser {
            args: vec![],
            min_num_args: None,
            arg_zvals,
        }
    }

    /// Adds a new argument to the parser.
    ///
    /// # Parameters
    ///
    /// * `arg` - The argument to add to the parser.
    pub fn arg(mut self, arg: &'b mut Arg<'a>) -> Self {
        self.args.push(arg);
        self
    }

    /// Sets the next arguments to be added as not required.
    pub fn not_required(mut self) -> Self {
        self.min_num_args = Some(self.args.len());
        self
    }

    /// Sets how many leading arguments are required, see [`required_count`].
    pub fn required_args(mut self, count: usize) -> Self {
        self.min_num_args = Some(count);
        self
    }

    /// Uses the argument parser to parse the arguments contained in the given
    /// `ExecuteData` object. Returns successfully if the arguments were
    /// parsed.
    ///
    /// This function can only be safely called from within an exported PHP
    /// function.
    ///
    /// # Parameters
    ///
    /// * `execute_data` - The execution data from the function.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] type if there were too many or too little arguments
    /// passed to the function. The user has already been notified so you
    /// should break execution after seeing an error type.
    ///
    /// Also returns an error if the number of min/max arguments exceeds
    /// `u32::MAX`
    pub fn parse(mut self) -> Result<()> {
        let max_num_args = self.args.len();
        let mut min_num_args = self.min_num_args.unwrap_or(max_num_args);
        let num_args = self.arg_zvals.len();
        let has_variadic = self.args.last().is_some_and(|arg| arg.variadic);
        if has_variadic {
            min_num_args = min_num_args.saturating_sub(1);
        }

        if num_args < min_num_args || (!has_variadic && num_args > max_num_args) {
            // SAFETY: Exported C function is safe, return value is unused and parameters
            // are copied.
            unsafe {
                zend_wrong_parameters_count_error(
                    min_num_args.try_into()?,
                    max_num_args.try_into()?,
                );
            };
            return Err(Error::IncorrectArguments(num_args, min_num_args));
        }

        for (i, arg_zval) in self.arg_zvals.into_iter().enumerate() {
            let arg = match self.args.get_mut(i) {
                Some(arg) => Some(arg),
                // Only select the last item if it's variadic
                None => self.args.last_mut().filter(|arg| arg.variadic),
            };
            if let Some(arg) = arg {
                if arg.variadic {
                    arg.variadic_zvals.push(arg_zval);
                } else {
                    arg.zval = arg_zval;
                }
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    #[cfg(feature = "embed")]
    use crate::embed::Embed;

    use super::*;

    #[test]
    fn required_count_keeps_omittable_args_before_a_required_one() {
        assert_eq!(required_count(&[]), 0);
        assert_eq!(required_count(&[false, false]), 2);
        assert_eq!(required_count(&[false, true]), 1);
        assert_eq!(required_count(&[true, false, true, true]), 2);
        assert_eq!(required_count(&[true, true]), 0);
    }

    #[test]
    fn of_reads_metadata_from_the_type() {
        let arg = Arg::of::<Option<i64>>("maybe");
        assert_eq!(arg.r#type, DataType::Long);
        assert!(arg.allow_null);
        assert!(!arg.as_ref);
        let arg = Arg::of::<&mut Zval>("target");
        assert_eq!(arg.r#type, DataType::Mixed);
        assert!(!arg.allow_null);
        assert!(arg.as_ref);
    }

    fn default_of(arg: &Arg<'_>, optional: bool) -> Option<String> {
        let info = arg.as_arg_info(optional).unwrap();
        let default = (!info.default_value.is_null()).then(|| {
            // SAFETY: `as_arg_info` set a non-null `default_value` to a
            // NUL-terminated string that `free_arg_info` frees below.
            unsafe { std::ffi::CStr::from_ptr(info.default_value) }
                .to_str()
                .unwrap()
                .to_string()
        });
        // SAFETY: `info` comes from `as_arg_info` and is not used again.
        unsafe { free_arg_info(&info) };
        default
    }

    #[test]
    fn optional_nullable_arg_reports_a_null_default() {
        assert_eq!(
            default_of(&Arg::of::<Option<i64>>("a"), true).as_deref(),
            Some("null")
        );
        assert_eq!(default_of(&Arg::of::<Option<i64>>("a"), false), None);
        assert_eq!(default_of(&Arg::of::<i64>("a"), true), None);
        assert_eq!(
            default_of(&Arg::of::<Option<i64>>("a").is_variadic(), true),
            None
        );
        assert_eq!(
            default_of(&Arg::of::<Option<i64>>("a").default("5"), true).as_deref(),
            Some("5")
        );
    }

    #[test]
    fn test_new() {
        let arg = Arg::new("test", DataType::Long);
        assert_eq!(arg.name, "test");
        assert_eq!(arg.r#type, DataType::Long);
        assert!(!arg.as_ref);
        assert!(!arg.allow_null);
        assert!(!arg.variadic);
        assert!(arg.default_value.is_none());
        assert!(arg.zval.is_none());
        assert!(arg.variadic_zvals.is_empty());
    }

    #[test]
    fn test_as_ref() {
        let arg = Arg::new("test", DataType::Long).as_ref();
        assert!(arg.as_ref);
    }

    #[test]
    fn test_is_variadic() {
        let arg = Arg::new("test", DataType::Long).is_variadic();
        assert!(arg.variadic);
    }

    #[test]
    fn test_allow_null() {
        let arg = Arg::new("test", DataType::Long).allow_null();
        assert!(arg.allow_null);
    }

    #[test]
    fn test_default() {
        let arg = Arg::new("test", DataType::Long).default("default");
        assert_eq!(arg.default_value, Some("default".to_string()));

        // TODO: Validate type
    }

    #[test]
    fn test_consume_no_value() {
        let arg = Arg::new("test", DataType::Long);
        let result: Result<i32, _> = arg.consume();
        assert!(result.is_err());
        assert_eq!(result.unwrap_err().name, "test");
    }

    #[test]
    #[cfg(feature = "embed")]
    fn test_consume() {
        let mut arg = Arg::new("test", DataType::Long);
        let mut zval = Zval::from(42);
        arg.zval = Some(&mut zval);

        let result: Result<i32, _> = arg.consume();
        assert_eq!(result.unwrap(), 42);
    }

    #[test]
    fn test_val_no_value() {
        let mut arg = Arg::new("test", DataType::Long);
        let result: Option<i32> = arg.val();
        assert!(result.is_none());
    }

    #[test]
    #[cfg(feature = "embed")]
    fn test_val() {
        let mut arg = Arg::new("test", DataType::Long);
        let mut zval = Zval::from(42);
        arg.zval = Some(&mut zval);

        let result: Option<i32> = arg.val();
        assert_eq!(result.unwrap(), 42);
    }

    #[test]
    #[cfg(feature = "embed")]
    fn test_variadic_vals() {
        let mut arg = Arg::new("test", DataType::Long).is_variadic();
        let mut zval1 = Zval::from(42);
        let mut zval2 = Zval::from(43);
        arg.variadic_zvals.push(Some(&mut zval1));
        arg.variadic_zvals.push(Some(&mut zval2));

        let result: Vec<i32> = arg.variadic_vals();
        assert_eq!(result, vec![42, 43]);
    }

    #[test]
    #[cfg(feature = "embed")]
    fn try_variadic_vals_fails_when_a_value_does_not_convert() {
        let mut arg = Arg::new("test", DataType::Long).is_variadic();
        let mut long = Zval::from(42);
        let mut double = Zval::from(1.5);
        arg.variadic_zvals.push(Some(&mut long));
        arg.variadic_zvals.push(Some(&mut double));

        assert!(matches!(
            arg.try_variadic_vals::<i64>(),
            Err(Error::ZvalConversion(DataType::Double))
        ));
    }

    #[test]
    fn test_zval_no_value() {
        let mut arg = Arg::new("test", DataType::Long);
        let result = arg.zval();
        assert!(result.is_none());
    }

    #[test]
    #[cfg(feature = "embed")]
    fn test_zval() {
        let mut arg = Arg::new("test", DataType::Long);
        let mut zval = Zval::from(42);
        arg.zval = Some(&mut zval);

        let result = arg.zval();
        assert!(result.is_some());
        assert_eq!(result.unwrap().dereference_mut().long(), Some(42));
    }

    #[cfg(feature = "embed")]
    #[test]
    fn test_try_call_no_value() {
        let arg = Arg::new("test", DataType::Long);
        let result = arg.try_call(vec![]);
        assert!(result.is_err());
    }

    #[test]
    #[cfg(feature = "embed")]
    fn test_try_call_not_callable() {
        Embed::run(|| {
            let mut arg = Arg::new("test", DataType::Long);
            let mut zval = Zval::from(42);
            arg.zval = Some(&mut zval);

            let result = arg.try_call(vec![]);
            assert!(result.is_err());
        });
    }

    // TODO: Test the callable case

    #[test]
    fn untyped_arg_has_no_type_bits() {
        let info = Arg::untyped("value").as_arg_info(false).unwrap();
        assert_eq!(info.type_.type_mask, 0);
        assert!(info.type_.ptr.is_null());
        // SAFETY: `info` comes from `as_arg_info` and is not used again.
        unsafe { free_arg_info(&info) };
    }

    #[test]
    fn union_arg_ors_the_type_bits() {
        use crate::ffi::{_ZEND_TYPE_NULLABLE_BIT, IS_DOUBLE, IS_LONG};

        let info = Arg::new("value", DataType::Long)
            .or(DataType::Double)
            .as_arg_info(false)
            .unwrap();
        assert_eq!(info.type_.type_mask, (1 << IS_LONG) | (1 << IS_DOUBLE));
        // SAFETY: `info` comes from `as_arg_info` and is not used again.
        unsafe { free_arg_info(&info) };

        let info = Arg::new("value", DataType::Long)
            .or(DataType::Null)
            .as_arg_info(false)
            .unwrap();
        assert_eq!(
            info.type_.type_mask,
            (1 << IS_LONG) | _ZEND_TYPE_NULLABLE_BIT
        );
        // SAFETY: `info` comes from `as_arg_info` and is not used again.
        unsafe { free_arg_info(&info) };
    }

    #[test]
    fn union_with_a_class_type_is_refused() {
        let arg = Arg::new("value", DataType::Long).or(DataType::Object("Foo".into()));
        assert!(matches!(
            arg.as_arg_info(false),
            Err(Error::InvalidUnionType(_))
        ));
    }

    #[test]
    fn union_members_cover_every_data_type() {
        use crate::ffi::{
            _ZEND_TYPE_NULLABLE_BIT, IS_ARRAY, IS_DOUBLE, IS_LONG, IS_OBJECT, IS_STRING,
            MAY_BE_BOOL,
        };

        // Only the scalar types and `null` can join a union: `resource` and
        // `undef` gave masks that crash `ReflectionType::__toString`,
        // `reference` and `ptr` stray bits, `void` and `mixed` types PHP forbids
        // in a union, and `iterable` a bit only arginfo of its own can carry.
        let int = 1 << IS_LONG;
        let cases = [
            (DataType::Undef, None),
            (DataType::Null, Some(int | _ZEND_TYPE_NULLABLE_BIT)),
            (DataType::False, None),
            (DataType::True, None),
            (DataType::Long, Some(int)),
            (DataType::Double, Some(int | (1 << IS_DOUBLE))),
            (DataType::String, Some(int | (1 << IS_STRING))),
            (DataType::Array, Some(int | (1 << IS_ARRAY))),
            (DataType::Iterable, None),
            (DataType::Object("".into()), Some(int | (1 << IS_OBJECT))),
            (DataType::Object("Foo".into()), None),
            (DataType::Resource, None),
            (DataType::Reference, None),
            (DataType::Callable, None),
            (DataType::ConstantExpression, None),
            (DataType::Indirect, None),
            (DataType::Void, None),
            (DataType::Mixed, None),
            (DataType::Bool, Some(int | MAY_BE_BOOL)),
            (DataType::Ptr, None),
        ];
        for (member, mask) in cases {
            let info = Arg::new("value", DataType::Long)
                .or(member)
                .as_arg_info(false);
            match (info, mask) {
                (Ok(info), Some(mask)) => {
                    assert_eq!(info.type_.type_mask, mask, "{member:?}");
                    // SAFETY: `info` comes from `as_arg_info` and is not used again.
                    unsafe { free_arg_info(&info) };
                }
                (Err(Error::InvalidUnionType(_)), None) => {}
                (info, mask) => panic!(
                    "{member:?}: {:?} for {mask:?}",
                    info.map(|i| i.type_.type_mask)
                ),
            }
        }
        // The first type is checked too.
        let arg = Arg::new("value", DataType::Resource).or(DataType::Long);
        assert!(matches!(
            arg.as_arg_info(false),
            Err(Error::InvalidUnionType(_))
        ));
    }

    #[test]
    fn untyped_arg_with_a_union_is_refused() {
        let arg = Arg::untyped("value").or(DataType::Long);
        assert!(matches!(
            arg.as_arg_info(false),
            Err(Error::InvalidUnionType(message)) if message.contains("$value")
        ));
    }

    #[test]
    #[cfg(feature = "embed")]
    fn test_as_arg_info() {
        let arg = Arg::new("test", DataType::Long);
        let arg_info = arg.as_arg_info(false);
        assert!(arg_info.is_ok());

        let arg_info = arg_info.unwrap();
        assert!(arg_info.default_value.is_null());

        let r#type = arg_info.type_;
        assert_eq!(r#type.type_mask, 16);

        // SAFETY: `arg_info` comes from `as_arg_info` and is not used again.
        unsafe { free_arg_info(&arg_info) };
    }

    #[test]
    #[cfg(feature = "embed")]
    fn test_as_arg_info_with_default() {
        let arg = Arg::new("test", DataType::Long).default("default");
        let arg_info = arg.as_arg_info(false);
        assert!(arg_info.is_ok());

        let arg_info = arg_info.unwrap();
        assert!(!arg_info.default_value.is_null());

        let r#type = arg_info.type_;
        assert_eq!(r#type.type_mask, 16);

        // SAFETY: `arg_info` comes from `as_arg_info` and is not used again.
        unsafe { free_arg_info(&arg_info) };
    }

    #[test]
    fn test_param_from_arg() {
        let arg = Arg::new("test", DataType::Long)
            .default("default")
            .allow_null();
        let param: Parameter = arg.into();
        assert_eq!(param.name, "test".into());
        assert_eq!(param.ty, abi::Option::Some(DataType::Long));
        assert!(param.nullable);
        assert_eq!(param.default, abi::Option::Some("default".into()));
    }

    #[test]
    fn test_arg_parser_new() {
        let arg_zvals = vec![None, None];
        let parser = ArgParser::new(arg_zvals);
        assert_eq!(parser.arg_zvals.len(), 2);
        assert!(parser.args.is_empty());
        assert!(parser.min_num_args.is_none());
    }

    #[test]
    fn test_arg_parser_arg() {
        let arg_zvals = vec![None, None];
        let mut parser = ArgParser::new(arg_zvals);
        let mut arg = Arg::new("test", DataType::Long);
        parser = parser.arg(&mut arg);
        assert_eq!(parser.args.len(), 1);
        assert_eq!(parser.args[0].name, "test");
        assert_eq!(parser.args[0].r#type, DataType::Long);
    }

    // TODO: test parse
}
