//! Reads SQLite's databases with the library that comes with Windows.

use super::{function, library};
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::OnceLock;

/// SQLITE_OK, SQLITE_ROW and SQLITE_DONE; every other result is an error.
const OK: c_int = 0;
const ROW: c_int = 100;
const DONE: c_int = 101;
/// SQLITE_OPEN_READONLY.
const READ_ONLY: c_int = 1;
/// How long to wait for a database that is being written, in milliseconds.
const PATIENCE: c_int = 2000;

/// What is used of the library, as sqlite3.h has it.
struct Sqlite {
    open: unsafe extern "system" fn(*const c_char, *mut *mut c_void, c_int, *const c_char) -> c_int,
    close: unsafe extern "system" fn(*mut c_void) -> c_int,
    wait: unsafe extern "system" fn(*mut c_void, c_int) -> c_int,
    prepare: unsafe extern "system" fn(*mut c_void, *const c_char, c_int, *mut *mut c_void, *mut *const c_char) -> c_int,
    step: unsafe extern "system" fn(*mut c_void) -> c_int,
    columns: unsafe extern "system" fn(*mut c_void) -> c_int,
    text: unsafe extern "system" fn(*mut c_void, c_int) -> *const c_char,
    finish: unsafe extern "system" fn(*mut c_void) -> c_int,
}

fn sqlite() -> Option<&'static Sqlite> {
    static SQLITE: OnceLock<Option<Sqlite>> = OnceLock::new();
    let found = SQLITE.get_or_init(|| {
        let lib = library("winsqlite3.dll")?;
        // SAFETY: the types are the functions' own.
        unsafe {
            Some(Sqlite {
                open: function(lib, c"sqlite3_open_v2")?,
                close: function(lib, c"sqlite3_close_v2")?,
                wait: function(lib, c"sqlite3_busy_timeout")?,
                prepare: function(lib, c"sqlite3_prepare_v2")?,
                step: function(lib, c"sqlite3_step")?,
                columns: function(lib, c"sqlite3_column_count")?,
                text: function(lib, c"sqlite3_column_text")?,
                finish: function(lib, c"sqlite3_finalize")?,
            })
        }
    });
    found.as_ref()
}

/// The rows a query gives, each value as text, None where there is none.
pub fn rows(db: &Path, query: &str) -> Option<Vec<Vec<Option<String>>>> {
    ask(db, query, READ_ONLY)
}

fn ask(db: &Path, query: &str, how: c_int) -> Option<Vec<Vec<Option<String>>>> {
    let s = sqlite()?;
    let (path, query) = (CString::new(db.to_str()?).ok()?, CString::new(query).ok()?);
    let mut rows = Vec::new();
    // SAFETY: valid texts; what is opened is closed, also when that failed, and a value is copied before the next step.
    unsafe {
        let mut open = null_mut();
        let mut done = (s.open)(path.as_ptr(), &mut open, how, null()) == OK;
        if done {
            (s.wait)(open, PATIENCE);
            let mut statement = null_mut();
            done = (s.prepare)(open, query.as_ptr(), -1, &mut statement, null_mut()) == OK;
            while done {
                match (s.step)(statement) {
                    ROW => rows.push(
                        (0..(s.columns)(statement))
                            .map(|i| Some((s.text)(statement, i)).filter(|t| !t.is_null()).map(|t| CStr::from_ptr(t).to_string_lossy().into_owned()))
                            .collect(),
                    ),
                    DONE => break,
                    _ => done = false,
                }
            }
            (s.finish)(statement);
        }
        (s.close)(open);
        done.then_some(rows)
    }
}

/// Changes a database, made if there is none: for tests to have one.
#[cfg(test)]
pub fn change(db: &Path, statements: &[&str]) -> bool {
    /// SQLITE_OPEN_READWRITE and SQLITE_OPEN_CREATE.
    const WRITE: c_int = 2 | 4;
    statements.iter().all(|s| ask(db, s, WRITE).is_some())
}
