use crate::json::J;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::Path;
use std::ptr;

type Raw = *mut c_void;
unsafe extern "C" {
    fn sqlite3_open_v2(
        name: *const c_char,
        db: *mut Raw,
        flags: c_int,
        vfs: *const c_char,
    ) -> c_int;
    fn sqlite3_close(db: Raw) -> c_int;
    fn sqlite3_busy_timeout(db: Raw, timeout: c_int) -> c_int;
    fn sqlite3_exec(db: Raw, sql: *const c_char, callback: Raw, data: Raw, error: Raw) -> c_int;
    fn sqlite3_errmsg(db: Raw) -> *const c_char;
    fn sqlite3_changes(db: Raw) -> c_int;
    fn sqlite3_prepare_v2(
        db: Raw,
        sql: *const c_char,
        bytes: c_int,
        stmt: *mut Raw,
        tail: Raw,
    ) -> c_int;
    fn sqlite3_finalize(stmt: Raw) -> c_int;
    fn sqlite3_step(stmt: Raw) -> c_int;
    fn sqlite3_bind_text(
        stmt: Raw,
        index: c_int,
        text: *const c_char,
        len: c_int,
        destructor: Raw,
    ) -> c_int;
    fn sqlite3_bind_null(stmt: Raw, index: c_int) -> c_int;
    fn sqlite3_bind_int64(stmt: Raw, index: c_int, value: i64) -> c_int;
    fn sqlite3_bind_double(stmt: Raw, index: c_int, value: f64) -> c_int;
    fn sqlite3_bind_parameter_count(stmt: Raw) -> c_int;
    fn sqlite3_column_count(stmt: Raw) -> c_int;
    fn sqlite3_column_name(stmt: Raw, index: c_int) -> *const c_char;
    fn sqlite3_column_type(stmt: Raw, index: c_int) -> c_int;
    fn sqlite3_column_int64(stmt: Raw, index: c_int) -> i64;
    fn sqlite3_column_double(stmt: Raw, index: c_int) -> f64;
    fn sqlite3_column_text(stmt: Raw, index: c_int) -> *const u8;
    fn sqlite3_column_bytes(stmt: Raw, index: c_int) -> c_int;
}

pub struct Db(Raw);
struct Statement(Raw);

impl Db {
    pub fn open(path: &Path) -> Result<Self, String> {
        let path = CString::new(path.as_os_str().as_encoded_bytes()).map_err(|e| e.to_string())?;
        let mut raw = ptr::null_mut();
        let code = unsafe { sqlite3_open_v2(path.as_ptr(), &mut raw, 2 | 4, ptr::null()) };
        let db = Self(raw);
        if code != 0 {
            return Err(db.error());
        }
        unsafe {
            sqlite3_busy_timeout(db.0, 8000);
        }
        db.batch("PRAGMA foreign_keys=ON")?;
        Ok(db)
    }

    fn error(&self) -> String {
        if self.0.is_null() {
            return "Не удалось открыть SQLite.".into();
        }
        unsafe {
            CStr::from_ptr(sqlite3_errmsg(self.0))
                .to_string_lossy()
                .into_owned()
        }
    }

    pub fn batch(&self, sql: &str) -> Result<(), String> {
        let sql = CString::new(sql).map_err(|e| e.to_string())?;
        let code = unsafe {
            sqlite3_exec(
                self.0,
                sql.as_ptr(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
        if code != 0 {
            return Err(self.error());
        }
        Ok(())
    }

    pub fn query(&self, sql: &str, values: &[J]) -> Result<Vec<J>, String> {
        let sql = CString::new(sql).map_err(|e| e.to_string())?;
        let mut raw = ptr::null_mut();
        let code =
            unsafe { sqlite3_prepare_v2(self.0, sql.as_ptr(), -1, &mut raw, ptr::null_mut()) };
        if code != 0 {
            return Err(self.error());
        }
        let stmt = Statement(raw);
        if unsafe { sqlite3_bind_parameter_count(stmt.0) } as usize != values.len() {
            return Err("Количество параметров SQL не совпадает.".into());
        }
        // SQLITE_STATIC is safe because values outlive this statement and keep strings immutable.
        for (index, value) in values.iter().enumerate() {
            let index = index as c_int + 1;
            let code = unsafe {
                match value.kind() {
                    0 => sqlite3_bind_null(stmt.0, index),
                    1 | 3 => sqlite3_bind_int64(stmt.0, index, value.int()),
                    2 => sqlite3_bind_double(stmt.0, index, value.num()),
                    6 => sqlite3_bind_text(
                        stmt.0,
                        index,
                        value.text().as_ptr().cast(),
                        value.text().len() as c_int,
                        ptr::null_mut(),
                    ),
                    _ => return Err("Сложные значения SQL нужно сериализовать.".into()),
                }
            };
            if code != 0 {
                return Err(self.error());
            }
        }
        let mut rows = Vec::new();
        loop {
            match unsafe { sqlite3_step(stmt.0) } {
                100 => rows.push(stmt.row()),
                101 => return Ok(rows),
                _ => return Err(self.error()),
            }
        }
    }

    pub fn one(&self, sql: &str, values: &[J]) -> Result<Option<J>, String> {
        Ok(self.query(sql, values)?.into_iter().next())
    }

    pub fn execute(&self, sql: &str, values: &[J]) -> Result<i32, String> {
        self.query(sql, values)?;
        Ok(unsafe { sqlite3_changes(self.0) })
    }

    pub fn initialize(&self) -> Result<(), String> {
        self.batch(include_str!("schema.sql"))?;
        if !self
            .query("PRAGMA table_info(projects)", &[])?
            .iter()
            .any(|column| column.str("name") == "settings")
        {
            self.batch("ALTER TABLE projects ADD COLUMN settings TEXT NOT NULL DEFAULT '{}'")?;
        }
        Ok(())
    }
}

impl Statement {
    fn row(&self) -> J {
        let mut row = J::object();
        unsafe {
            for index in 0..sqlite3_column_count(self.0) {
                let key = CStr::from_ptr(sqlite3_column_name(self.0, index)).to_string_lossy();
                let value = match sqlite3_column_type(self.0, index) {
                    1 => J::from(sqlite3_column_int64(self.0, index)),
                    2 => J::from(sqlite3_column_double(self.0, index)),
                    3 => {
                        let data = sqlite3_column_text(self.0, index);
                        let len = sqlite3_column_bytes(self.0, index);
                        if data.is_null() {
                            J::null()
                        } else {
                            J::from(
                                String::from_utf8_lossy(std::slice::from_raw_parts(
                                    data,
                                    len as usize,
                                ))
                                .as_ref(),
                            )
                        }
                    }
                    _ => J::null(),
                };
                row.set(&key, value);
            }
        }
        row
    }
}
impl Drop for Statement {
    fn drop(&mut self) {
        unsafe {
            sqlite3_finalize(self.0);
        }
    }
}
impl Drop for Db {
    fn drop(&mut self) {
        unsafe {
            sqlite3_close(self.0);
        }
    }
}

pub fn decode(mut row: J, fields: &[&str]) -> Result<J, String> {
    for field in fields {
        let value = row.get(field);
        if value.is_str() {
            row.set(field, J::parse(value.text().as_bytes())?);
        }
    }
    Ok(row)
}
