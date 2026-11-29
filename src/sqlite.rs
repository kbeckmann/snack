//! A small binding to SQLite (vendor/sqlite, compiled by build.rs) covering
//! what the history database uses. The API and behavior follow rusqlite,
//! which Snack used before: connections open read-write with URI support,
//! extended result codes and a 5 s busy timeout; values are typed strictly
//! (an INTEGER column does not read as text); `execute` rejects statements
//! that return rows; dropped transactions roll back.

use std::ffi::{ c_char, c_int, c_void, CStr, CString };
use std::fmt;
use std::marker::PhantomData;
use std::path::Path;
use std::ptr;

#[allow(non_camel_case_types)]
enum sqlite3 {}
#[allow(non_camel_case_types)]
enum sqlite3_stmt {}

const SQLITE_OK: c_int = 0;
const SQLITE_ROW: c_int = 100;
const SQLITE_DONE: c_int = 101;
const SQLITE_INTEGER: c_int = 1;
const SQLITE_FLOAT: c_int = 2;
const SQLITE_TEXT: c_int = 3;
const SQLITE_BLOB: c_int = 4;
/// SQLITE_TRANSIENT: SQLite copies bound text and blobs.
const TRANSIENT: isize = -1;

unsafe extern "C" {
    fn sqlite3_open_v2(filename: *const c_char, db: *mut *mut sqlite3, flags: c_int, vfs: *const c_char) -> c_int;
    fn sqlite3_close_v2(db: *mut sqlite3) -> c_int;
    fn sqlite3_extended_result_codes(db: *mut sqlite3, on: c_int) -> c_int;
    fn sqlite3_busy_timeout(db: *mut sqlite3, ms: c_int) -> c_int;
    fn sqlite3_errmsg(db: *mut sqlite3) -> *const c_char;
    fn sqlite3_errstr(code: c_int) -> *const c_char;
    fn sqlite3_prepare_v2(db: *mut sqlite3, sql: *const c_char, bytes: c_int, stmt: *mut *mut sqlite3_stmt, tail: *mut *const c_char) -> c_int;
    fn sqlite3_finalize(stmt: *mut sqlite3_stmt) -> c_int;
    fn sqlite3_reset(stmt: *mut sqlite3_stmt) -> c_int;
    fn sqlite3_clear_bindings(stmt: *mut sqlite3_stmt) -> c_int;
    fn sqlite3_step(stmt: *mut sqlite3_stmt) -> c_int;
    fn sqlite3_bind_parameter_count(stmt: *mut sqlite3_stmt) -> c_int;
    fn sqlite3_bind_null(stmt: *mut sqlite3_stmt, index: c_int) -> c_int;
    fn sqlite3_bind_int64(stmt: *mut sqlite3_stmt, index: c_int, value: i64) -> c_int;
    fn sqlite3_bind_double(stmt: *mut sqlite3_stmt, index: c_int, value: f64) -> c_int;
    fn sqlite3_bind_text(stmt: *mut sqlite3_stmt, index: c_int, text: *const c_char, bytes: c_int, destructor: isize) -> c_int;
    fn sqlite3_bind_blob(stmt: *mut sqlite3_stmt, index: c_int, data: *const c_void, bytes: c_int, destructor: isize) -> c_int;
    fn sqlite3_column_count(stmt: *mut sqlite3_stmt) -> c_int;
    fn sqlite3_column_type(stmt: *mut sqlite3_stmt, column: c_int) -> c_int;
    fn sqlite3_column_int64(stmt: *mut sqlite3_stmt, column: c_int) -> i64;
    fn sqlite3_column_double(stmt: *mut sqlite3_stmt, column: c_int) -> f64;
    fn sqlite3_column_text(stmt: *mut sqlite3_stmt, column: c_int) -> *const u8;
    fn sqlite3_column_blob(stmt: *mut sqlite3_stmt, column: c_int) -> *const c_void;
    fn sqlite3_column_bytes(stmt: *mut sqlite3_stmt, column: c_int) -> c_int;
    fn sqlite3_last_insert_rowid(db: *mut sqlite3) -> i64;
    fn sqlite3_changes64(db: *mut sqlite3) -> i64;
    fn sqlite3_get_autocommit(db: *mut sqlite3) -> c_int;
    #[cfg(test)]
    fn sqlite3_busy_handler(db: *mut sqlite3, callback: Option<unsafe extern "C" fn(*mut c_void, c_int) -> c_int>, arg: *mut c_void) -> c_int;
}

/// Errors, named after rusqlite's.
#[derive(Debug)]
pub enum Error {
    /// SQLite reported an error: its extended result code and message.
    SqliteFailure(i32, String),
    QueryReturnedNoRows,
    InvalidQuery,
    ExecuteReturnedResults,
    MultipleStatement,
    InvalidParameterCount(usize, usize),
    InvalidColumnIndex(usize),
    InvalidColumnType(usize, &'static str),
    IntegralValueOutOfRange(usize, i64),
    Utf8Error(usize),
    ToSqlConversionFailure(String),
    InvalidPath,
    NulError,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::SqliteFailure(code, message) => write!(f, "{message} (SQLite error {code})"),
            Error::QueryReturnedNoRows => f.write_str("Query returned no rows"),
            Error::InvalidQuery => f.write_str("Query is not read-only"),
            Error::ExecuteReturnedResults => f.write_str("Execute returned results - did you mean to call query?"),
            Error::MultipleStatement => f.write_str("Multiple statements provided"),
            Error::InvalidParameterCount(given, expected) => write!(f, "Wrong number of parameters passed to query. Got {given}, needed {expected}"),
            Error::InvalidColumnIndex(index) => write!(f, "Invalid column index: {index}"),
            Error::InvalidColumnType(index, wanted) => write!(f, "Invalid column type at index {index}, wanted {wanted}"),
            Error::IntegralValueOutOfRange(index, value) => write!(f, "Integer {value} out of range at index {index}"),
            Error::Utf8Error(index) => write!(f, "Invalid UTF-8 text at index {index}"),
            Error::ToSqlConversionFailure(reason) => write!(f, "Cannot store value: {reason}"),
            Error::InvalidPath => f.write_str("Invalid database path"),
            Error::NulError => f.write_str("Path contains a NUL byte"),
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Open flags (SQLITE_OPEN_*).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenFlags(c_int);

impl OpenFlags {
    #[cfg(test)]
    pub const SQLITE_OPEN_READ_ONLY: Self = Self(0x0000_0001);
    pub const SQLITE_OPEN_READ_WRITE: Self = Self(0x0000_0002);
    pub const SQLITE_OPEN_CREATE: Self = Self(0x0000_0004);
    pub const SQLITE_OPEN_URI: Self = Self(0x0000_0040);
    pub const SQLITE_OPEN_NO_MUTEX: Self = Self(0x0000_8000);
    pub const SQLITE_OPEN_NOFOLLOW: Self = Self(0x0100_0000);
}

impl Default for OpenFlags {
    /// Read-write, create, URI file names, no per-connection mutex.
    fn default() -> Self {
        Self::SQLITE_OPEN_READ_WRITE | Self::SQLITE_OPEN_CREATE | Self::SQLITE_OPEN_URI | Self::SQLITE_OPEN_NO_MUTEX
    }
}

impl std::ops::BitOr for OpenFlags {
    type Output = Self;
    fn bitor(self, other: Self) -> Self { Self(self.0 | other.0) }
}

fn failure(db: *mut sqlite3, code: c_int) -> Error {
    let message = unsafe {
        let text = if db.is_null() { sqlite3_errstr(code) } else { sqlite3_errmsg(db) };
        if text.is_null() { String::new() } else { CStr::from_ptr(text).to_string_lossy().into_owned() }
    };
    Error::SqliteFailure(code, message)
}

/// A database connection. It may move between threads but is not shared.
pub struct Connection { db: *mut sqlite3 }

// SQLite is built thread-safe; a connection is used by one thread at a time.
unsafe impl Send for Connection {}

impl Connection {
    #[cfg(test)]
    pub fn open(path: impl AsRef<Path>) -> Result<Self> { Self::open_with_flags(path, OpenFlags::default()) }

    #[cfg(test)]
    pub fn open_in_memory() -> Result<Self> { Self::open_with_flags(":memory:", OpenFlags::default()) }

    pub fn open_with_flags(path: impl AsRef<Path>, flags: OpenFlags) -> Result<Self> {
        let path = path.as_ref().to_str().ok_or(Error::InvalidPath)?;
        let path = CString::new(path).map_err(|_| Error::NulError)?;
        let mut db = ptr::null_mut();
        let code = unsafe { sqlite3_open_v2(path.as_ptr(), &mut db, flags.0, ptr::null()) };
        if code != SQLITE_OK {
            let error = failure(db, code);
            if !db.is_null() { unsafe { sqlite3_close_v2(db) }; }
            return Err(error);
        }
        unsafe {
            sqlite3_extended_result_codes(db, 1);
            sqlite3_busy_timeout(db, 5000);
        }
        Ok(Self { db })
    }

    fn check(&self, code: c_int) -> Result<()> {
        if code == SQLITE_OK { Ok(()) } else { Err(failure(self.db, code)) }
    }

    /// Prepares the first statement of `sql`; returns it (None for blank
    /// SQL) and the rest of the text.
    fn prepare_one<'s>(&self, sql: &'s str) -> Result<(Option<Statement<'_>>, &'s str)> {
        let length = c_int::try_from(sql.len()).map_err(|_| Error::ToSqlConversionFailure("SQL too long".into()))?;
        let mut stmt = ptr::null_mut();
        let mut tail: *const c_char = ptr::null();
        let code = unsafe { sqlite3_prepare_v2(self.db, sql.as_ptr().cast(), length, &mut stmt, &mut tail) };
        self.check(code)?;
        let used = if tail.is_null() { sql.len() } else { tail as usize - sql.as_ptr() as usize };
        let statement = (!stmt.is_null()).then(|| Statement { conn: self, stmt });
        Ok((statement, &sql[used..]))
    }

    /// Prepares exactly one statement.
    pub fn prepare(&self, sql: &str) -> Result<Statement<'_>> {
        let (statement, tail) = self.prepare_one(sql)?;
        if !tail.trim().is_empty() && self.prepare_one(tail)?.0.is_some() { return Err(Error::MultipleStatement); }
        statement.ok_or(Error::InvalidQuery)
    }

    /// Runs each statement in `sql` once; rows they return are ignored.
    pub fn execute_batch(&self, sql: &str) -> Result<()> {
        let mut rest = sql;
        while !rest.trim().is_empty() {
            let (statement, tail) = self.prepare_one(rest)?;
            if let Some(mut statement) = statement { statement.step()?; }
            rest = tail;
        }
        Ok(())
    }

    /// Runs one statement and returns the number of changed rows.
    pub fn execute(&self, sql: &str, params: impl Params) -> Result<usize> {
        self.prepare(sql)?.execute(params)
    }

    pub fn query_row<T>(&self, sql: &str, params: impl Params, f: impl FnOnce(&Row<'_>) -> Result<T>) -> Result<T> {
        self.prepare(sql)?.query_row(params, f)
    }

    pub fn last_insert_rowid(&self) -> i64 { unsafe { sqlite3_last_insert_rowid(self.db) } }

    pub fn is_autocommit(&self) -> bool { unsafe { sqlite3_get_autocommit(self.db) != 0 } }

    /// Calls `callback` with the retry count while the database is locked;
    /// returning false gives up with SQLITE_BUSY. None restores the default.
    #[cfg(test)]
    pub fn busy_handler(&mut self, callback: Option<fn(i32) -> bool>) -> Result<()> {
        unsafe extern "C" fn call(arg: *mut c_void, count: c_int) -> c_int {
            let callback: fn(i32) -> bool = unsafe { std::mem::transmute(arg) };
            callback(count) as c_int
        }
        let code = unsafe {
            match callback {
                Some(callback) => sqlite3_busy_handler(self.db, Some(call), callback as *mut c_void),
                None => sqlite3_busy_handler(self.db, None, ptr::null_mut()),
            }
        };
        self.check(code)
    }

    /// `PRAGMA [schema.]name = value`.
    pub fn pragma_update(&self, schema: Option<&str>, name: &str, value: impl ToSql) -> Result<()> {
        let literal = match value.to_sql()? {
            Value::Null => "NULL".to_string(),
            Value::Integer(n) => n.to_string(),
            Value::Real(x) => x.to_string(),
            Value::Text(text) => format!("'{}'", text.replace('\'', "''")),
            Value::Blob(_) => return Err(Error::ToSqlConversionFailure("blob pragma value".into())),
        };
        let schema = schema.map(|schema| format!("\"{}\".", schema.replace('"', "\"\""))).unwrap_or_default();
        self.execute_batch(&format!("PRAGMA {schema}{name} = {literal}"))
    }

    /// A deferred transaction that does not need `&mut self`.
    pub fn unchecked_transaction(&self) -> Result<Transaction<'_>> {
        Transaction::new_unchecked(self, TransactionBehavior::Deferred)
    }
}

impl Drop for Connection {
    fn drop(&mut self) { unsafe { sqlite3_close_v2(self.db) }; }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransactionBehavior { Deferred, Immediate }

/// A transaction; it rolls back when dropped without `commit`.
pub struct Transaction<'c> { conn: &'c Connection, done: bool }

impl<'c> Transaction<'c> {
    pub fn new_unchecked(conn: &'c Connection, behavior: TransactionBehavior) -> Result<Self> {
        conn.execute_batch(match behavior {
            TransactionBehavior::Deferred => "BEGIN DEFERRED",
            TransactionBehavior::Immediate => "BEGIN IMMEDIATE",
        })?;
        Ok(Self { conn, done: false })
    }

    pub fn commit(mut self) -> Result<()> {
        self.done = true;
        self.conn.execute_batch("COMMIT")
    }
}

impl std::ops::Deref for Transaction<'_> {
    type Target = Connection;
    fn deref(&self) -> &Connection { self.conn }
}

impl Drop for Transaction<'_> {
    fn drop(&mut self) {
        if !self.done && !self.conn.is_autocommit() { let _ = self.conn.execute_batch("ROLLBACK"); }
    }
}

/// A prepared statement.
pub struct Statement<'c> { conn: &'c Connection, stmt: *mut sqlite3_stmt }

impl<'c> Statement<'c> {
    fn step(&mut self) -> Result<bool> {
        match unsafe { sqlite3_step(self.stmt) } {
            SQLITE_ROW => Ok(true),
            SQLITE_DONE => Ok(false),
            code => Err(failure(self.conn.db, code)),
        }
    }

    fn reset(&mut self) {
        unsafe {
            sqlite3_reset(self.stmt);
            sqlite3_clear_bindings(self.stmt);
        }
    }

    fn bind(&mut self, params: impl Params) -> Result<()> {
        self.reset();
        let values = params.values()?;
        let expected = unsafe { sqlite3_bind_parameter_count(self.stmt) } as usize;
        if values.len() != expected { return Err(Error::InvalidParameterCount(values.len(), expected)); }
        for (i, value) in values.iter().enumerate() {
            let index = (i + 1) as c_int;
            let code = unsafe {
                match value {
                    Value::Null => sqlite3_bind_null(self.stmt, index),
                    Value::Integer(n) => sqlite3_bind_int64(self.stmt, index, *n),
                    Value::Real(x) => sqlite3_bind_double(self.stmt, index, *x),
                    Value::Text(text) => {
                        let length = c_int::try_from(text.len()).map_err(|_| Error::ToSqlConversionFailure("text too long".into()))?;
                        sqlite3_bind_text(self.stmt, index, text.as_ptr().cast(), length, TRANSIENT)
                    }
                    Value::Blob(bytes) => {
                        let length = c_int::try_from(bytes.len()).map_err(|_| Error::ToSqlConversionFailure("blob too long".into()))?;
                        sqlite3_bind_blob(self.stmt, index, bytes.as_ptr().cast(), length, TRANSIENT)
                    }
                }
            };
            self.conn.check(code)?;
        }
        Ok(())
    }

    /// Runs the statement and returns the number of changed rows.
    pub fn execute(&mut self, params: impl Params) -> Result<usize> {
        self.bind(params)?;
        let returned_row = self.step()?;
        self.reset();
        if returned_row { return Err(Error::ExecuteReturnedResults); }
        Ok(unsafe { sqlite3_changes64(self.conn.db) } as usize)
    }

    /// Maps each result row with `f`.
    pub fn query_map<T, F: FnMut(&Row<'_>) -> Result<T>>(&mut self, params: impl Params, f: F) -> Result<MappedRows<'_, 'c, F>> {
        self.bind(params)?;
        Ok(MappedRows { statement: self, f, done: false })
    }

    /// Maps the first row with `f`; QueryReturnedNoRows if there is none.
    pub fn query_row<T>(&mut self, params: impl Params, f: impl FnOnce(&Row<'_>) -> Result<T>) -> Result<T> {
        self.bind(params)?;
        let result = if self.step()? { f(&Row { stmt: self.stmt, _row: PhantomData }) } else { Err(Error::QueryReturnedNoRows) };
        self.reset();
        result
    }
}

impl Drop for Statement<'_> {
    fn drop(&mut self) { unsafe { sqlite3_finalize(self.stmt) }; }
}

/// The rows of `query_map`, mapped.
pub struct MappedRows<'s, 'c, F> { statement: &'s mut Statement<'c>, f: F, done: bool }

impl<T, F: FnMut(&Row<'_>) -> Result<T>> Iterator for MappedRows<'_, '_, F> {
    type Item = Result<T>;
    fn next(&mut self) -> Option<Result<T>> {
        if self.done { return None; }
        match self.statement.step() {
            Ok(true) => Some((self.f)(&Row { stmt: self.statement.stmt, _row: PhantomData })),
            Ok(false) => { self.done = true; self.statement.reset(); None }
            Err(error) => { self.done = true; self.statement.reset(); Some(Err(error)) }
        }
    }
}

/// The current result row.
pub struct Row<'s> { stmt: *mut sqlite3_stmt, _row: PhantomData<&'s ()> }

impl Row<'_> {
    pub fn get<I: RowIndex, T: FromSql>(&self, index: I) -> Result<T> {
        let index = index.index();
        let count = unsafe { sqlite3_column_count(self.stmt) } as usize;
        if index >= count { return Err(Error::InvalidColumnIndex(index)); }
        let column = index as c_int;
        let value = unsafe {
            match sqlite3_column_type(self.stmt, column) {
                SQLITE_INTEGER => ValueRef::Integer(sqlite3_column_int64(self.stmt, column)),
                SQLITE_FLOAT => ValueRef::Real(sqlite3_column_double(self.stmt, column)),
                SQLITE_TEXT => {
                    let text = sqlite3_column_text(self.stmt, column);
                    let length = sqlite3_column_bytes(self.stmt, column) as usize;
                    ValueRef::Text(if text.is_null() { &[] } else { std::slice::from_raw_parts(text, length) })
                }
                SQLITE_BLOB => {
                    let data = sqlite3_column_blob(self.stmt, column);
                    let length = sqlite3_column_bytes(self.stmt, column) as usize;
                    ValueRef::Blob(if data.is_null() { &[] } else { std::slice::from_raw_parts(data.cast(), length) })
                }
                _ => ValueRef::Null,
            }
        };
        T::from_sql(value, index)
    }
}

/// A column position (columns are read by index).
pub trait RowIndex { fn index(self) -> usize; }

impl RowIndex for usize {
    fn index(self) -> usize { self }
}

/// A column value borrowed from the current row.
#[derive(Clone, Copy)]
pub enum ValueRef<'a> { Null, Integer(i64), Real(f64), Text(&'a [u8]), Blob(&'a [u8]) }

/// A value to bind.
pub enum Value<'a> { Null, Integer(i64), Real(f64), Text(std::borrow::Cow<'a, str>), Blob(std::borrow::Cow<'a, [u8]>) }

/// Reading a column into a Rust value.
pub trait FromSql: Sized {
    fn from_sql(value: ValueRef<'_>, index: usize) -> Result<Self>;
}

impl FromSql for i64 {
    fn from_sql(value: ValueRef<'_>, index: usize) -> Result<Self> {
        match value { ValueRef::Integer(n) => Ok(n), _ => Err(Error::InvalidColumnType(index, "integer")) }
    }
}

macro_rules! from_sql_integer {
    ($($t:ty),*) => {$(
        impl FromSql for $t {
            fn from_sql(value: ValueRef<'_>, index: usize) -> Result<Self> {
                let n = i64::from_sql(value, index)?;
                <$t>::try_from(n).map_err(|_| Error::IntegralValueOutOfRange(index, n))
            }
        }
    )*};
}
from_sql_integer!(i8, i16, i32, u8, u16, u32, u64, usize, isize);

impl FromSql for bool {
    fn from_sql(value: ValueRef<'_>, index: usize) -> Result<Self> { Ok(i64::from_sql(value, index)? != 0) }
}

impl FromSql for f64 {
    fn from_sql(value: ValueRef<'_>, index: usize) -> Result<Self> {
        match value {
            ValueRef::Integer(n) => Ok(n as f64),
            ValueRef::Real(x) => Ok(x),
            _ => Err(Error::InvalidColumnType(index, "real")),
        }
    }
}

impl FromSql for String {
    fn from_sql(value: ValueRef<'_>, index: usize) -> Result<Self> {
        match value {
            ValueRef::Text(bytes) => String::from_utf8(bytes.to_vec()).map_err(|_| Error::Utf8Error(index)),
            _ => Err(Error::InvalidColumnType(index, "text")),
        }
    }
}

impl FromSql for Vec<u8> {
    fn from_sql(value: ValueRef<'_>, index: usize) -> Result<Self> {
        match value { ValueRef::Blob(bytes) => Ok(bytes.to_vec()), _ => Err(Error::InvalidColumnType(index, "blob")) }
    }
}

impl<T: FromSql> FromSql for Option<T> {
    fn from_sql(value: ValueRef<'_>, index: usize) -> Result<Self> {
        match value { ValueRef::Null => Ok(None), value => T::from_sql(value, index).map(Some) }
    }
}

/// Binding a Rust value as a parameter.
pub trait ToSql {
    fn to_sql(&self) -> Result<Value<'_>>;
}

impl<T: ToSql + ?Sized> ToSql for &T {
    fn to_sql(&self) -> Result<Value<'_>> { (**self).to_sql() }
}

macro_rules! to_sql_integer {
    ($($t:ty),*) => {$(
        impl ToSql for $t {
            fn to_sql(&self) -> Result<Value<'_>> {
                i64::try_from(*self).map(Value::Integer).map_err(|_| Error::ToSqlConversionFailure(format!("{} does not fit in i64", self)))
            }
        }
    )*};
}
to_sql_integer!(i8, i16, i32, i64, isize, u8, u16, u32, u64, usize);

impl ToSql for bool {
    fn to_sql(&self) -> Result<Value<'_>> { Ok(Value::Integer(*self as i64)) }
}

impl ToSql for f64 {
    fn to_sql(&self) -> Result<Value<'_>> { Ok(Value::Real(*self)) }
}

impl ToSql for str {
    // Text is bound with its length, so embedded NUL characters are kept.
    fn to_sql(&self) -> Result<Value<'_>> { Ok(Value::Text(self.into())) }
}

impl ToSql for String {
    fn to_sql(&self) -> Result<Value<'_>> { self.as_str().to_sql() }
}

impl ToSql for [u8] {
    fn to_sql(&self) -> Result<Value<'_>> { Ok(Value::Blob(self.into())) }
}

impl ToSql for Vec<u8> {
    fn to_sql(&self) -> Result<Value<'_>> { self.as_slice().to_sql() }
}

impl<T: ToSql> ToSql for Option<T> {
    fn to_sql(&self) -> Result<Value<'_>> {
        match self { Some(value) => value.to_sql(), None => Ok(Value::Null) }
    }
}

/// Statement parameters: `[]`, arrays of one type, `params![...]` and
/// slices of `&dyn ToSql`.
pub trait Params {
    fn values(&self) -> Result<Vec<Value<'_>>>;
}

impl Params for [&(dyn ToSql + Send + Sync); 0] {
    fn values(&self) -> Result<Vec<Value<'_>>> { Ok(Vec::new()) }
}

impl Params for &[&dyn ToSql] {
    fn values(&self) -> Result<Vec<Value<'_>>> { self.iter().map(|value| value.to_sql()).collect() }
}

macro_rules! params_for_arrays {
    ($($n:literal)*) => {$(
        impl<T: ToSql> Params for [T; $n] {
            fn values(&self) -> Result<Vec<Value<'_>>> { self.iter().map(ToSql::to_sql).collect() }
        }
    )*};
}
params_for_arrays!(1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16);

/// `params![a, b, c]`: mixed-type parameters.
macro_rules! params {
    () => { &[] as &[&dyn $crate::sqlite::ToSql] };
    ($($value:expr),+ $(,)?) => { &[$(&$value as &dyn $crate::sqlite::ToSql),+] as &[&dyn $crate::sqlite::ToSql] };
}
pub(crate) use params;

/// `.optional()`: no rows becomes `None`.
pub trait OptionalExtension<T> {
    fn optional(self) -> Result<Option<T>>;
}

impl<T> OptionalExtension<T> for Result<T> {
    fn optional(self) -> Result<Option<T>> {
        match self {
            Ok(value) => Ok(Some(value)),
            Err(Error::QueryReturnedNoRows) => Ok(None),
            Err(error) => Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_round_trip_with_strict_types() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE t (i INTEGER, s TEXT, b BLOB, r REAL, n INTEGER); PRAGMA journal_mode = WAL;").unwrap();
        let changed = db.execute("INSERT INTO t VALUES (?, ?, ?, ?, ?)",
            params![42i64, "të\0xt", vec![1u8, 2, 3], 1.5f64, None::<i64>]).unwrap();
        assert_eq!(changed, 1);
        assert_eq!(db.last_insert_rowid(), 1);
        let (i, s, b, r, n): (i64, String, Vec<u8>, f64, Option<i64>) = db.query_row("SELECT i, s, b, r, n FROM t", [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?))).unwrap();
        assert_eq!((i, s.as_str(), b, r, n), (42, "të\0xt", vec![1, 2, 3], 1.5, None));
        // Types are not coerced, and integers must fit.
        assert!(matches!(db.query_row("SELECT i FROM t", [], |row| row.get::<_, String>(0)), Err(Error::InvalidColumnType(0, _))));
        assert!(matches!(db.query_row("SELECT 300", [], |row| row.get::<_, u8>(0)), Err(Error::IntegralValueOutOfRange(0, 300))));
        assert!(db.query_row("SELECT i FROM t WHERE i = ?", [7], |row| row.get::<_, i64>(0)).optional().unwrap().is_none());
    }

    #[test]
    fn statements_check_their_shape() {
        let db = Connection::open_in_memory().unwrap();
        assert!(matches!(db.execute("SELECT 1", []), Err(Error::ExecuteReturnedResults)));
        assert!(matches!(db.prepare("SELECT 1; SELECT 2"), Err(Error::MultipleStatement)));
        assert!(matches!(db.execute("SELECT ?", []), Err(Error::InvalidParameterCount(0, 1))));
        assert!(matches!(db.execute("NOT SQL", []), Err(Error::SqliteFailure(1, _))));
        let mut stmt = db.prepare("SELECT value FROM (SELECT 1 AS value UNION ALL SELECT 2 UNION ALL SELECT 3) WHERE value > ?").unwrap();
        let values: Vec<i64> = stmt.query_map([1], |row| row.get(0)).unwrap().collect::<Result<_>>().unwrap();
        assert_eq!(values, [2, 3]);
    }

    #[test]
    fn transactions_commit_or_roll_back_and_foreign_keys_are_on() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE p (id INTEGER PRIMARY KEY); CREATE TABLE c (p INTEGER REFERENCES p(id));").unwrap();
        assert!(db.execute("INSERT INTO c VALUES (1)", []).is_err(), "foreign keys are enforced by default");
        {
            let tx = Transaction::new_unchecked(&db, TransactionBehavior::Immediate).unwrap();
            tx.execute("INSERT INTO p VALUES (1)", []).unwrap();
        }
        assert_eq!(db.query_row("SELECT count(*) FROM p", [], |row| row.get::<_, i64>(0)).unwrap(), 0);
        let tx = db.unchecked_transaction().unwrap();
        tx.execute("INSERT INTO p VALUES (2)", []).unwrap();
        tx.commit().unwrap();
        assert!(db.is_autocommit());
        assert_eq!(db.query_row("SELECT count(*) FROM p", [], |row| row.get::<_, i64>(0)).unwrap(), 1);
        db.pragma_update(None, "synchronous", "NORMAL").unwrap();
    }
}
