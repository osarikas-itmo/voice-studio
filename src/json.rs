use std::ffi::{CStr, CString, c_char, c_double, c_int, c_void};
use std::ptr;

type Raw = *mut c_void;
unsafe extern "C" {
    fn json_tokener_new_ex(depth: c_int) -> Raw;
    fn json_tokener_free(tokener: Raw);
    fn json_tokener_set_flags(tokener: Raw, flags: c_int);
    fn json_tokener_parse_ex(tokener: Raw, data: *const c_char, len: c_int) -> Raw;
    fn json_tokener_get_error(tokener: Raw) -> c_int;
    fn json_object_get(obj: Raw) -> Raw;
    fn json_object_put(obj: Raw) -> c_int;
    fn studio_json_keys(obj: Raw) -> Raw;
    fn json_object_get_type(obj: Raw) -> c_int;
    fn json_object_new_object() -> Raw;
    fn json_object_new_array() -> Raw;
    fn json_object_new_int64(value: i64) -> Raw;
    fn json_object_new_double(value: c_double) -> Raw;
    fn json_object_new_boolean(value: c_int) -> Raw;
    fn json_object_new_string_len(value: *const c_char, len: c_int) -> Raw;
    fn json_object_object_get_ex(obj: Raw, key: *const c_char, value: *mut Raw) -> c_int;
    fn json_object_object_add(obj: Raw, key: *const c_char, value: Raw) -> c_int;
    fn json_object_array_add(obj: Raw, value: Raw) -> c_int;
    fn json_object_array_length(obj: Raw) -> usize;
    fn json_object_array_get_idx(obj: Raw, index: usize) -> Raw;
    fn json_object_get_string(obj: Raw) -> *const c_char;
    fn json_object_get_string_len(obj: Raw) -> c_int;
    fn json_object_get_int64(obj: Raw) -> i64;
    fn json_object_get_double(obj: Raw) -> c_double;
    fn json_object_get_boolean(obj: Raw) -> c_int;
    fn json_object_to_json_string_ext(obj: Raw, flags: c_int) -> *const c_char;
}

#[derive(Debug)]
pub struct J(Raw);

impl J {
    pub fn parse(data: &[u8]) -> Result<Self, String> {
        std::str::from_utf8(data).map_err(|_| "Ожидается UTF-8.")?;
        let mut input = data.to_vec();
        input.push(0);
        unsafe {
            let parser = json_tokener_new_ex(40);
            json_tokener_set_flags(parser, 1 | 16);
            let result = Self(json_tokener_parse_ex(
                parser,
                input.as_ptr().cast(),
                input.len() as c_int,
            ));
            let success = json_tokener_get_error(parser) == 0;
            json_tokener_free(parser);
            if success {
                Ok(result)
            } else {
                Err("Некорректный JSON.".into())
            }
        }
    }

    pub fn null() -> Self {
        Self(ptr::null_mut())
    }
    pub fn object() -> Self {
        Self(unsafe { json_object_new_object() })
    }
    pub fn array() -> Self {
        Self(unsafe { json_object_new_array() })
    }
    pub fn kind(&self) -> c_int {
        unsafe { json_object_get_type(self.0) }
    }
    pub fn is_null(&self) -> bool {
        self.0.is_null()
    }
    pub fn is_object(&self) -> bool {
        self.kind() == 4
    }
    pub fn is_array(&self) -> bool {
        self.kind() == 5
    }
    pub fn is_number(&self) -> bool {
        matches!(self.kind(), 2 | 3)
    }
    pub fn is_bool(&self) -> bool {
        self.kind() == 1
    }
    pub fn is_str(&self) -> bool {
        self.kind() == 6
    }
    pub fn get(&self, key: &str) -> Self {
        let Some(key) = CString::new(key).ok() else {
            return Self::null();
        };
        let mut raw = ptr::null_mut();
        if self.is_object() {
            unsafe {
                json_object_object_get_ex(self.0, key.as_ptr(), &mut raw);
            }
        }
        Self(unsafe { json_object_get(raw) })
    }

    pub fn has(&self, key: &str) -> bool {
        let Some(key) = CString::new(key).ok() else {
            return false;
        };
        let mut raw = ptr::null_mut();
        self.is_object()
            && unsafe { json_object_object_get_ex(self.0, key.as_ptr(), &mut raw) != 0 }
    }

    pub fn keys(&self) -> Vec<String> {
        if !self.is_object() {
            return vec![];
        }
        let keys = Self(unsafe { studio_json_keys(self.0) });
        keys.items()
            .into_iter()
            .map(|key| key.text().to_owned())
            .collect()
    }

    pub fn items(&self) -> Vec<Self> {
        if !self.is_array() {
            return vec![];
        }
        unsafe {
            (0..json_object_array_length(self.0))
                .map(|index| Self(json_object_get(json_object_array_get_idx(self.0, index))))
                .collect()
        }
    }

    pub fn set(&mut self, key: &str, value: impl Into<Self>) {
        assert!(self.is_object());
        let key = CString::new(key).expect("JSON key");
        let value = value.into();
        unsafe {
            json_object_object_add(self.0, key.as_ptr(), json_object_get(value.0));
        }
    }

    pub fn push(&mut self, value: Self) {
        assert!(self.is_array());
        unsafe {
            json_object_array_add(self.0, json_object_get(value.0));
        }
    }

    pub fn text(&self) -> &str {
        if !self.is_str() {
            return "";
        }
        unsafe {
            let data = std::slice::from_raw_parts(
                json_object_get_string(self.0).cast::<u8>(),
                json_object_get_string_len(self.0) as usize,
            );
            std::str::from_utf8(data).unwrap_or_default()
        }
    }

    pub fn str(&self, key: &str) -> String {
        self.get(key).text().to_owned()
    }
    pub fn int(&self) -> i64 {
        unsafe { json_object_get_int64(self.0) }
    }
    pub fn num(&self) -> f64 {
        unsafe { json_object_get_double(self.0) }
    }
    pub fn flag(&self) -> bool {
        unsafe { json_object_get_boolean(self.0) != 0 }
    }

    pub fn encoded(&self) -> String {
        if self.is_null() {
            return "null".into();
        }
        unsafe {
            CStr::from_ptr(json_object_to_json_string_ext(self.0, 0))
                .to_string_lossy()
                .into_owned()
        }
    }
}

impl Clone for J {
    fn clone(&self) -> Self {
        Self(unsafe { json_object_get(self.0) })
    }
}
impl Drop for J {
    fn drop(&mut self) {
        unsafe {
            json_object_put(self.0);
        }
    }
}
impl From<&str> for J {
    fn from(value: &str) -> Self {
        Self(unsafe { json_object_new_string_len(value.as_ptr().cast(), value.len() as c_int) })
    }
}
impl From<String> for J {
    fn from(value: String) -> Self {
        Self::from(value.as_str())
    }
}
impl From<i64> for J {
    fn from(value: i64) -> Self {
        Self(unsafe { json_object_new_int64(value) })
    }
}
impl From<i32> for J {
    fn from(value: i32) -> Self {
        Self::from(value as i64)
    }
}
impl From<usize> for J {
    fn from(value: usize) -> Self {
        Self::from(value as i64)
    }
}
impl From<f64> for J {
    fn from(value: f64) -> Self {
        if value.is_finite() {
            Self(unsafe { json_object_new_double(value) })
        } else {
            Self::null()
        }
    }
}
impl From<bool> for J {
    fn from(value: bool) -> Self {
        Self(unsafe { json_object_new_boolean(value.into()) })
    }
}
impl From<Vec<J>> for J {
    fn from(values: Vec<J>) -> Self {
        let mut output = Self::array();
        for value in values {
            output.push(value);
        }
        output
    }
}

macro_rules! obj {
    ($($key:literal: $value:expr),* $(,)?) => {{
        let mut value = $crate::json::J::object();
        $(value.set($key, $value);)*
        value
    }};
}
pub(crate) use obj;
