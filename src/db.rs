//! Single-threaded connection to the SQLite shipped with Windows.
//! Only constant SQL goes through prepare. All values are bound parameters.
use anyhow::{Result, ensure};
use std::{
    ffi::{CString, c_char, c_void},
    marker::PhantomData,
    path::Path,
    ptr::{null, null_mut},
};
type Raw = *mut c_void;
#[link(name = "winsqlite3")]
unsafe extern "C" {
    fn sqlite3_open_v2(path: *const c_char, db: *mut Raw, flags: i32, vfs: *const c_char) -> i32;
    fn sqlite3_close(db: Raw) -> i32;
    fn sqlite3_busy_timeout(db: Raw, ms: i32) -> i32;
    fn sqlite3_prepare_v2(
        db: Raw,
        sql: *const c_char,
        len: i32,
        out: *mut Raw,
        tail: *mut *const c_char,
    ) -> i32;
    fn sqlite3_step(stmt: Raw) -> i32;
    fn sqlite3_changes(db: Raw) -> i32;
    fn sqlite3_column_type(stmt: Raw, n: i32) -> i32;
    fn sqlite3_finalize(stmt: Raw) -> i32;
    fn sqlite3_bind_int64(stmt: Raw, n: i32, value: i64) -> i32;
    fn sqlite3_bind_blob(
        stmt: Raw,
        n: i32,
        data: *const c_void,
        len: i32,
        destructor: *const c_void,
    ) -> i32;
    fn sqlite3_column_int64(stmt: Raw, n: i32) -> i64;
    fn sqlite3_column_blob(stmt: Raw, n: i32) -> *const u8;
    fn sqlite3_column_bytes(stmt: Raw, n: i32) -> i32;
}
pub struct Db(Raw);
pub struct Statement<'a>(Raw, PhantomData<&'a Db>);
impl Drop for Db {
    fn drop(&mut self) {
        unsafe {
            sqlite3_close(self.0);
        }
    }
}
impl Drop for Statement<'_> {
    fn drop(&mut self) {
        unsafe {
            sqlite3_finalize(self.0);
        }
    }
}
impl Db {
    pub fn open(path: &Path, read_only: bool) -> Result<Self> {
        let name = CString::new(
            path.to_str()
                .ok_or_else(|| anyhow::anyhow!("invalid path"))?,
        )?;
        unsafe {
            let mut ptr = null_mut();
            let rc = sqlite3_open_v2(
                name.as_ptr(),
                &mut ptr,
                if read_only { 1 } else { 6 },
                null(),
            );
            let db = Self(ptr);
            ensure!(rc == 0, "open {rc}");
            ensure!(sqlite3_busy_timeout(ptr, 2000) == 0);
            db.exec("PRAGMA cache_size=-1024")?;
            Ok(db)
        }
    }
    pub fn sql(&self, sql: &'static str) -> Result<Statement<'_>> {
        let sql = CString::new(sql)?;
        let mut ptr = null_mut();
        unsafe {
            let rc = sqlite3_prepare_v2(self.0, sql.as_ptr(), -1, &mut ptr, null_mut());
            ensure!(rc == 0 && !ptr.is_null(), "prepare {rc}");
        }
        Ok(Statement(ptr, PhantomData))
    }
    pub fn exec(&self, sql: &'static str) -> Result<()> {
        self.sql(sql)?.finish()
    }
    pub fn changes(&self) -> i32 {
        unsafe { sqlite3_changes(self.0) }
    }
    pub fn transaction<T>(&self, f: impl FnOnce() -> Result<T>) -> Result<T> {
        self.exec("BEGIN IMMEDIATE")?;
        let result = f().and_then(|value| {
            self.exec("COMMIT")?;
            Ok(value)
        });
        if result.is_err() {
            let _ = self.exec("ROLLBACK");
        }
        result
    }
}
impl Statement<'_> {
    pub fn num(self, i: i32, n: i64) -> Result<Self> {
        ensure!(unsafe { sqlite3_bind_int64(self.0, i, n) } == 0);
        Ok(self)
    }
    pub fn blob(self, i: i32, b: &[u8]) -> Result<Self> {
        // SQLITE_TRANSIENT tells SQLite to take a copy before this call returns.
        let transient = usize::MAX as *const c_void;
        ensure!(
            unsafe {
                sqlite3_bind_blob(self.0, i, b.as_ptr().cast(), b.len().try_into()?, transient)
            } == 0
        );
        Ok(self)
    }
    pub fn next(&mut self) -> Result<bool> {
        match unsafe { sqlite3_step(self.0) } {
            100 => Ok(true),
            101 => Ok(false),
            rc => anyhow::bail!("sqlite {rc}"),
        }
    }
    pub fn finish(mut self) -> Result<()> {
        while self.next()? {}
        Ok(())
    }
    pub fn int(&self, col: i32) -> i64 {
        unsafe { sqlite3_column_int64(self.0, col) }
    }
    pub fn optional_bytes(&self, col: i32) -> Result<Option<&[u8]>> {
        if unsafe { sqlite3_column_type(self.0, col) } == 5 {
            Ok(None)
        } else {
            self.bytes(col).map(Some)
        }
    }
    pub fn bytes(&self, col: i32) -> Result<&[u8]> {
        unsafe {
            let p = sqlite3_column_blob(self.0, col);
            let len = sqlite3_column_bytes(self.0, col);
            ensure!(len > 0 && !p.is_null());
            Ok(std::slice::from_raw_parts(p, len as usize))
        }
    }
}
