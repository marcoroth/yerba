//! FFI bindings for the Yerba C API.
//!
//! # Safety
//!
//! All functions in this module require that pointer arguments are either valid or null
//! (where documented as nullable). The caller is responsible for freeing returned pointers
//! using the corresponding `_free` functions.

#![allow(clippy::missing_safety_doc)]

use std::cell::RefCell;
use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr;

use crate::syntax::{detect_yaml_type, resolve_plain_scalar, PlainScalar, YerbaValueType};
use crate::NodeType;
use crate::{Document, InsertPosition, QuoteStyle};

#[repr(C)]
pub struct YerbaResult {
  pub success: bool,
  pub error: *mut c_char,
}

impl YerbaResult {
  fn ok() -> Self {
    YerbaResult {
      success: true,
      error: ptr::null_mut(),
    }
  }

  fn err(message: &str) -> Self {
    YerbaResult {
      success: false,
      error: CString::new(message).unwrap_or_default().into_raw(),
    }
  }
}

#[repr(C)]
pub struct YerbaTypedValue {
  pub text: *mut c_char,
  pub value_type: YerbaValueType,
}

impl YerbaTypedValue {
  fn new(text: &str, value_type: YerbaValueType) -> Self {
    YerbaTypedValue {
      text: CString::new(typed_text(text, value_type)).unwrap_or_default().into_raw(),
      value_type,
    }
  }
}

fn typed_text(text: &str, value_type: YerbaValueType) -> String {
  if value_type == YerbaValueType::String {
    return text.to_string();
  }

  match resolve_plain_scalar(text) {
    PlainScalar::Boolean(boolean) => boolean.to_string(),
    PlainScalar::Integer(integer) => integer.to_string(),
    PlainScalar::Float(float) if float.is_nan() => ".nan".to_string(),
    PlainScalar::Float(float) if float.is_infinite() => (if float > 0.0 { ".inf" } else { "-.inf" }).to_string(),
    PlainScalar::Float(float) => format!("{:?}", float),
    PlainScalar::Null | PlainScalar::String => text.to_string(),
  }
}

#[repr(C)]
pub struct YerbaTypedList {
  pub json: *mut c_char,
  pub length: usize,
}

#[repr(C)]
pub struct YerbaParseResult {
  pub document: *mut Document,
  pub error: *mut c_char,
}

#[repr(C)]
pub struct YerbaLocation {
  pub start_offset: usize,
  pub end_offset: usize,
  pub start_line: usize,
  pub start_column: usize,
  pub end_line: usize,
  pub end_column: usize,
  pub start_character_column: usize,
  pub end_character_column: usize,
}

#[repr(C)]
pub struct YerbaNodeRecord {
  pub parent: isize,
  pub node_type: NodeType,
  pub selector: *mut c_char,
  pub key_name: *mut c_char,
  pub value: YerbaTypedValue,
  pub has_value: bool,
  pub location: YerbaLocation,
  pub key_location: YerbaLocation,
}

#[repr(C)]
pub struct YerbaNodeList {
  pub records: *mut YerbaNodeRecord,
  pub length: usize,
}

#[repr(C)]
pub struct YerbaGetResult {
  pub is_list: bool,
  pub node_type: NodeType,
  pub single: YerbaTypedValue,
  pub list: YerbaTypedList,
  pub location: YerbaLocation,
  pub key_name: *mut c_char,
  pub key_location: YerbaLocation,
  pub error: *mut c_char,
}

impl YerbaGetResult {
  fn empty() -> Self {
    YerbaGetResult {
      is_list: false,
      node_type: NodeType::NotFound,
      single: YerbaTypedValue {
        text: ptr::null_mut(),
        value_type: YerbaValueType::Null,
      },
      list: YerbaTypedList {
        json: ptr::null_mut(),
        length: 0,
      },
      location: EMPTY_LOCATION,
      key_name: ptr::null_mut(),
      key_location: EMPTY_LOCATION,
      error: ptr::null_mut(),
    }
  }

  fn with_error(error: &str) -> Self {
    let mut result = Self::empty();

    result.error = CString::new(error).unwrap_or_default().into_raw();

    result
  }

  fn with_location(mut self, location: YerbaLocation, key_name: *mut c_char, key_location: YerbaLocation) -> Self {
    self.location = location;
    self.key_name = key_name;
    self.key_location = key_location;

    self
  }

  fn scalar(mut self, text: &str, value_type: YerbaValueType) -> Self {
    self.node_type = NodeType::Scalar;
    self.single = YerbaTypedValue::new(text, value_type);

    self
  }

  fn list(mut self, json: &str, length: usize) -> Self {
    self.is_list = true;
    self.node_type = NodeType::Sequence;

    self.list = YerbaTypedList {
      json: CString::new(json).unwrap_or_default().into_raw(),
      length,
    };

    self
  }

  fn with_node_type(mut self, node_type: NodeType) -> Self {
    self.node_type = node_type;

    self
  }
}

thread_local! {
  static LAST_PANIC: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// What a function returns when it panicked. It holds nothing to free, and the caller finds out about
/// the panic from [`yerba_take_panic`].
trait Panicked {
  fn panicked() -> Self;
}

impl Panicked for bool {
  fn panicked() -> Self {
    false
  }
}

impl Panicked for u64 {
  fn panicked() -> Self {
    0
  }
}

impl Panicked for *mut c_char {
  fn panicked() -> Self {
    ptr::null_mut()
  }
}

impl Panicked for YerbaResult {
  fn panicked() -> Self {
    YerbaResult {
      success: false,
      error: ptr::null_mut(),
    }
  }
}

impl Panicked for YerbaParseResult {
  fn panicked() -> Self {
    YerbaParseResult {
      document: ptr::null_mut(),
      error: ptr::null_mut(),
    }
  }
}

impl Panicked for YerbaTypedList {
  fn panicked() -> Self {
    YerbaTypedList {
      json: ptr::null_mut(),
      length: 0,
    }
  }
}

impl Panicked for YerbaNodeList {
  fn panicked() -> Self {
    YerbaNodeList {
      records: ptr::null_mut(),
      length: 0,
    }
  }
}

impl Panicked for YerbaGetResult {
  fn panicked() -> Self {
    YerbaGetResult::empty()
  }
}

/// Runs the body of an exported function, so that a panic is recorded for [`yerba_take_panic`]
/// instead of aborting the process at the `extern "C"` boundary.
fn guarded<T: Panicked>(call: impl FnOnce() -> T) -> T {
  match catch_unwind(AssertUnwindSafe(call)) {
    Ok(value) => value,
    Err(payload) => {
      let message = payload
        .downcast_ref::<&str>()
        .map(|message| (*message).to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "yerba panicked".to_string());

      LAST_PANIC.with(|last| *last.borrow_mut() = Some(message));

      T::panicked()
    }
  }
}

/// Returns the message of the panic the previous call on this thread ran into and clears it, or null
/// if it didn't panic. Free it with `yerba_string_free`.
#[no_mangle]
pub extern "C" fn yerba_take_panic() -> *mut c_char {
  match LAST_PANIC.with(|last| last.borrow_mut().take()) {
    Some(message) => CString::new(message.replace('\0', "")).unwrap_or_default().into_raw(),
    None => ptr::null_mut(),
  }
}

#[no_mangle]
pub extern "C" fn yerba_panic_for_test() -> bool {
  let previous = std::panic::take_hook();

  std::panic::set_hook(Box::new(|_| {}));

  let result = guarded(|| panic!("a deliberate panic"));

  std::panic::set_hook(previous);

  result
}

#[no_mangle]
pub unsafe extern "C" fn yerba_document_parse_file(path: *const c_char) -> YerbaParseResult {
  guarded(|| {
    if path.is_null() {
      return YerbaParseResult {
        document: ptr::null_mut(),
        error: CString::new("path is null").unwrap_or_default().into_raw(),
      };
    }

    let file_path = match CStr::from_ptr(path).to_str() {
      Ok(string) => string,
      Err(e) => {
        return YerbaParseResult {
          document: ptr::null_mut(),
          error: CString::new(format!("Invalid UTF-8 in path: {}", e)).unwrap_or_default().into_raw(),
        }
      }
    };

    match Document::parse_file(file_path) {
      Ok(document) => YerbaParseResult {
        document: Box::into_raw(Box::new(document)),
        error: ptr::null_mut(),
      },

      Err(e) => YerbaParseResult {
        document: ptr::null_mut(),
        error: CString::new(e.to_string()).unwrap_or_default().into_raw(),
      },
    }
  })
}

#[no_mangle]
pub unsafe extern "C" fn yerba_document_parse(content: *const c_char) -> YerbaParseResult {
  guarded(|| {
    if content.is_null() {
      return YerbaParseResult {
        document: ptr::null_mut(),
        error: CString::new("content is null").unwrap_or_default().into_raw(),
      };
    }

    let content_string = match CStr::from_ptr(content).to_str() {
      Ok(string) => string,
      Err(e) => {
        return YerbaParseResult {
          document: ptr::null_mut(),
          error: CString::new(format!("Invalid UTF-8: {}", e)).unwrap_or_default().into_raw(),
        }
      }
    };

    match Document::parse(content_string) {
      Ok(document) => YerbaParseResult {
        document: Box::into_raw(Box::new(document)),
        error: ptr::null_mut(),
      },

      Err(e) => YerbaParseResult {
        document: ptr::null_mut(),
        error: CString::new(e.to_string()).unwrap_or_default().into_raw(),
      },
    }
  })
}

const EMPTY_LOCATION: YerbaLocation = YerbaLocation {
  start_offset: 0,
  end_offset: 0,
  start_line: 0,
  start_column: 0,
  end_line: 0,
  end_column: 0,
  start_character_column: 0,
  end_character_column: 0,
};

#[no_mangle]
pub unsafe extern "C" fn yerba_document_generation(document: *const Document) -> u64 {
  guarded(|| (*document).generation())
}

#[no_mangle]
pub unsafe extern "C" fn yerba_document_free(document: *mut Document) {
  if !document.is_null() {
    drop(Box::from_raw(document));
  }
}

#[no_mangle]
pub unsafe extern "C" fn yerba_document_get(document: *const Document, selector: *const c_char) -> YerbaGetResult {
  guarded(|| {
    let document = &*document;
    let selector_string = CStr::from_ptr(selector).to_str().unwrap_or("");

    if let Err(e) = Document::validate_selector(selector_string) {
      return YerbaGetResult::with_error(&e.to_string());
    }

    let info = document.get_node_info(selector_string);
    let location = location_to_ffi(info.location);
    let key_location = location_to_ffi(info.key_location);

    let key_name = info
      .key_name
      .map(|name| CString::new(name).unwrap_or_default().into_raw())
      .unwrap_or(ptr::null_mut());

    let base = YerbaGetResult::empty().with_location(location, key_name, key_location);

    if info.is_list {
      let typed: Vec<serde_json::Value> = info
        .list_values
        .iter()
        .map(|value| {
          serde_json::json!({
            "text": typed_text(&value.text, detect_yaml_type(value)),
            "type": detect_yaml_type(value) as u8
          })
        })
        .collect();

      let json = serde_json::to_string(&typed).unwrap_or_else(|_| "[]".to_string());

      base.list(&json, info.list_values.len())
    } else {
      match info.value {
        Some(scalar) => base.scalar(&scalar.text, detect_yaml_type(&scalar)),
        None => base.with_node_type(info.node_type),
      }
    }
  })
}

fn location_to_ffi(location: crate::Location) -> YerbaLocation {
  YerbaLocation {
    start_offset: location.start_offset,
    end_offset: location.end_offset,
    start_line: location.start_line,
    start_column: location.start_column,
    end_line: location.end_line,
    end_column: location.end_column,
    start_character_column: location.start_character_column,
    end_character_column: location.end_character_column,
  }
}

fn location_json(location: &crate::Location) -> serde_json::Value {
  serde_json::json!({
    "start_line": location.start_line,
    "start_column": location.start_column,
    "end_line": location.end_line,
    "end_column": location.end_column,
    "start_offset": location.start_offset,
    "end_offset": location.end_offset,
    "start_character_column": location.start_character_column,
    "end_character_column": location.end_character_column,
  })
}

/// Caller must free with yerba_string_free.
#[no_mangle]
pub unsafe extern "C" fn yerba_document_source(document: *const Document, selector: *const c_char) -> *mut c_char {
  guarded(|| {
    let document = &*document;
    let selector_string = CStr::from_ptr(selector).to_str().unwrap_or("");

    match document.source(selector_string) {
      Ok(text) => CString::new(text).unwrap_or_default().into_raw(),
      Err(_) => ptr::null_mut(),
    }
  })
}

/// Caller must free with yerba_string_free.
#[no_mangle]
pub unsafe extern "C" fn yerba_document_get_value(document: *const Document, selector: *const c_char) -> *mut c_char {
  guarded(|| {
    let document = &*document;
    let selector_string = CStr::from_ptr(selector).to_str().unwrap_or("");

    match document.get_value(selector_string) {
      Some(value) => {
        let json_string = crate::json::yaml_to_json_string_allowing_nan(&value);

        CString::new(json_string).unwrap_or_default().into_raw()
      }

      None => ptr::null_mut(),
    }
  })
}

/// Caller must free with yerba_string_free.
#[no_mangle]
pub unsafe extern "C" fn yerba_document_selectors(document: *const Document) -> *mut c_char {
  guarded(|| {
    let document = &*document;

    let selectors = document.selectors();
    let json_string = serde_json::to_string(&selectors).unwrap_or_else(|_| "[]".to_string());

    CString::new(json_string).unwrap_or_default().into_raw()
  })
}

#[no_mangle]
pub unsafe extern "C" fn yerba_document_resolve_selectors(document: *const Document, selector: *const c_char) -> *mut c_char {
  guarded(|| {
    let document = &*document;
    let selector_string = CStr::from_ptr(selector).to_str().unwrap_or("");

    let selectors = document.resolve_selectors(selector_string);
    let json_string = serde_json::to_string(&selectors).unwrap_or_else(|_| "[]".to_string());

    CString::new(json_string).unwrap_or_default().into_raw()
  })
}

#[no_mangle]
pub unsafe extern "C" fn yerba_selector_has_wildcard(selector: *const c_char) -> bool {
  guarded(|| {
    let selector_string = CStr::from_ptr(selector).to_str().unwrap_or("");

    crate::selector::Selector::parse(selector_string).has_wildcard()
  })
}

/// Parses a selector into JSON: `{"relative": bool, "segments": [...]}`.
///
/// Keys are encoded as strings, indexes as integers (negative from the end), `[]` as `{"all": "items"}` and `*` as `{"all": "keys"}`.
#[no_mangle]
pub unsafe extern "C" fn yerba_selector_parse(selector: *const c_char) -> *mut c_char {
  guarded(|| {
    use crate::selector::{Selector, SelectorSegment};

    let selector_string = CStr::from_ptr(selector).to_str().unwrap_or("");
    let selector = Selector::parse(selector_string);

    let segments: Vec<serde_json::Value> = selector
      .segments()
      .iter()
      .map(|segment| match segment {
        SelectorSegment::Key(key) => serde_json::json!(key),
        SelectorSegment::Index(index) => serde_json::json!(index),
        SelectorSegment::IndexFromEnd(offset) => serde_json::json!(-(*offset.min(&(i64::MAX as usize)) as i64)),
        SelectorSegment::AllItems => serde_json::json!({ "all": "items" }),
        SelectorSegment::AllKeys => serde_json::json!({ "all": "keys" }),
      })
      .collect();

    let json = serde_json::json!({ "relative": selector.is_relative(), "segments": segments });

    CString::new(json.to_string()).unwrap_or_default().into_raw()
  })
}

/// Builds a selector string from a JSON array of segments, encoded like `yerba_selector_parse` returns them.
#[no_mangle]
pub unsafe extern "C" fn yerba_selector_build(segments_json: *const c_char, relative: bool) -> *mut c_char {
  guarded(|| {
    use crate::selector::{Selector, SelectorSegment};

    let json_string = CStr::from_ptr(segments_json).to_str().unwrap_or("[]");
    let values: Vec<serde_json::Value> = serde_json::from_str(json_string).unwrap_or_default();

    let segments: Vec<SelectorSegment> = values
      .iter()
      .filter_map(|value| match value {
        serde_json::Value::String(key) => Some(SelectorSegment::Key(key.clone())),
        serde_json::Value::Number(number) => match number.as_i64() {
          Some(index) if index < 0 => Some(SelectorSegment::IndexFromEnd(index.unsigned_abs() as usize)),
          _ => number.as_u64().map(|index| SelectorSegment::Index(index as usize)),
        },
        serde_json::Value::Object(object) => match object.get("all").and_then(|all| all.as_str()) {
          Some("items") => Some(SelectorSegment::AllItems),
          Some("keys") => Some(SelectorSegment::AllKeys),
          _ => None,
        },
        _ => None,
      })
      .collect();

    let selector_string = Selector::Absolute(segments).to_selector_string();
    let selector_string = if relative && !selector_string.is_empty() {
      format!(".{}", selector_string)
    } else {
      selector_string
    };

    CString::new(selector_string).unwrap_or_default().into_raw()
  })
}

#[no_mangle]
pub unsafe extern "C" fn yerba_document_keys(document: *const Document, selector: *const c_char) -> *mut c_char {
  guarded(|| {
    let document = &*document;
    let selector_string = CStr::from_ptr(selector).to_str().unwrap_or("");

    let keys = document.keys_at(selector_string);
    let json_string = serde_json::to_string(&keys).unwrap_or_else(|_| "[]".to_string());

    CString::new(json_string).unwrap_or_default().into_raw()
  })
}

#[no_mangle]
pub unsafe extern "C" fn yerba_document_get_quote_style(document: *const Document, selector: *const c_char) -> *mut c_char {
  guarded(|| {
    let document = &*document;
    let selector_string = CStr::from_ptr(selector).to_str().unwrap_or("");

    match document.get_quote_style(selector_string) {
      Some(style) => {
        let ruby_style = style.replace('-', "_");

        CString::new(ruby_style).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut())
      }

      None => std::ptr::null_mut(),
    }
  })
}

#[no_mangle]
pub unsafe extern "C" fn yerba_document_set_quote_style(document: *mut Document, selector: *const c_char, style: *const c_char) -> YerbaResult {
  guarded(|| {
    let document = &mut *document;
    let selector_string = CStr::from_ptr(selector).to_str().unwrap_or("");
    let style_string = &CStr::from_ptr(style).to_str().unwrap_or("").replace('_', "-");

    let quote_style = match style_string.parse::<QuoteStyle>() {
      Ok(style) => style,
      Err(e) => return YerbaResult::err(&e),
    };

    match document.enforce_quotes_at(&quote_style, Some(selector_string)) {
      Ok(_warnings) => YerbaResult::ok(),
      Err(e) => YerbaResult::err(&e.to_string()),
    }
  })
}

#[no_mangle]
pub unsafe extern "C" fn yerba_document_get_collection_style(document: *const Document, selector: *const c_char) -> *mut c_char {
  guarded(|| {
    let document = &*document;
    let selector_string = CStr::from_ptr(selector).to_str().unwrap_or("");

    match document.get_collection_style(selector_string) {
      Some(style) => CString::new(style).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut()),
      None => std::ptr::null_mut(),
    }
  })
}

#[no_mangle]
pub unsafe extern "C" fn yerba_document_set_collection_style(document: *mut Document, selector: *const c_char, style: *const c_char) -> YerbaResult {
  guarded(|| {
    let document = &mut *document;
    let selector_string = CStr::from_ptr(selector).to_str().unwrap_or("");
    let style_string = CStr::from_ptr(style).to_str().unwrap_or("");

    match document.set_collection_style(selector_string, style_string) {
      Ok(()) => YerbaResult::ok(),
      Err(e) => YerbaResult::err(&e.to_string()),
    }
  })
}

#[no_mangle]
pub unsafe extern "C" fn yerba_document_get_sequence_indent(document: *const Document, selector: *const c_char) -> *mut c_char {
  guarded(|| {
    let document = &*document;
    let selector_string = CStr::from_ptr(selector).to_str().unwrap_or("");

    match document.get_sequence_indent(selector_string) {
      Some(style) => CString::new(style).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut()),
      None => std::ptr::null_mut(),
    }
  })
}

#[no_mangle]
pub unsafe extern "C" fn yerba_document_set_sequence_indent(document: *mut Document, selector: *const c_char, style: *const c_char) -> YerbaResult {
  guarded(|| {
    let document = &mut *document;
    let selector_string = CStr::from_ptr(selector).to_str().unwrap_or("");
    let style_string = CStr::from_ptr(style).to_str().unwrap_or("");

    match document.set_sequence_indent(selector_string, style_string) {
      Ok(()) => YerbaResult::ok(),
      Err(e) => YerbaResult::err(&e.to_string()),
    }
  })
}

#[no_mangle]
pub unsafe extern "C" fn yerba_validate_condition(condition: *const c_char, item_context: bool) -> *mut c_char {
  guarded(|| {
    if condition.is_null() {
      return ptr::null_mut();
    }

    let cond = CStr::from_ptr(condition).to_str().unwrap_or("");

    let result = if item_context {
      crate::validate_item_condition(cond)
    } else {
      crate::validate_condition(cond)
    };

    match result {
      Ok(()) => ptr::null_mut(),
      Err(error) => CString::new(error.to_string()).unwrap_or_default().into_raw(),
    }
  })
}

#[no_mangle]
pub unsafe extern "C" fn yerba_document_evaluate_condition(document: *const Document, parent_selector: *const c_char, condition: *const c_char) -> bool {
  guarded(|| {
    let document = &*document;
    let parent = CStr::from_ptr(parent_selector).to_str().unwrap_or("");
    let cond = CStr::from_ptr(condition).to_str().unwrap_or("");

    document.evaluate_condition(parent, cond).unwrap_or(false)
  })
}

#[no_mangle]
pub unsafe extern "C" fn yerba_document_exists(document: *const Document, selector: *const c_char) -> bool {
  guarded(|| {
    let document = &*document;
    let selector_string = CStr::from_ptr(selector).to_str().unwrap_or("");
    document.exists(selector_string)
  })
}

#[no_mangle]
pub unsafe extern "C" fn yerba_document_valid_selector(document: *const Document, selector: *const c_char) -> bool {
  guarded(|| {
    let document = &*document;
    let selector_string = CStr::from_ptr(selector).to_str().unwrap_or("");
    document.is_valid_selector(selector_string)
  })
}

#[no_mangle]
pub unsafe extern "C" fn yerba_document_find(
  document: *const Document,
  selector: *const c_char,
  condition: *const c_char,
  select: *const c_char,
) -> *mut c_char {
  guarded(|| {
    let document = &*document;
    let selector_string = CStr::from_ptr(selector).to_str().unwrap_or("");

    let condition_string = if condition.is_null() { None } else { CStr::from_ptr(condition).to_str().ok() };

    let select_string = if select.is_null() { None } else { CStr::from_ptr(select).to_str().ok() };

    let results = document.find_items(selector_string, condition_string, select_string).unwrap_or_default();
    let json = serde_json::to_string_pretty(&results).unwrap_or_else(|_| "[]".to_string());

    CString::new(json).unwrap_or_default().into_raw()
  })
}

unsafe fn borrow_value<'a>(value: *const c_char, length: usize) -> &'a str {
  if value.is_null() {
    return "";
  }

  std::str::from_utf8(std::slice::from_raw_parts(value as *const u8, length)).unwrap_or("")
}

#[no_mangle]
pub unsafe extern "C" fn yerba_document_set(
  document: *mut Document,
  selector: *const c_char,
  value: *const c_char,
  value_length: usize,
  value_type: YerbaValueType,
  plain: bool,
  all: bool,
) -> YerbaResult {
  guarded(|| {
    let document = &mut *document;
    let selector_string = CStr::from_ptr(selector).to_str().unwrap_or("");
    let value_string = borrow_value(value, value_length);
    let verbatim = plain || value_type != YerbaValueType::String;

    let result = match (all, verbatim) {
      (true, false) => document.set_all(selector_string, value_string),
      (true, true) => document.set_all_plain(selector_string, value_string),
      (false, false) => document.set(selector_string, value_string),
      (false, true) => document.set_plain(selector_string, value_string),
    };

    match result {
      Ok(()) => YerbaResult::ok(),
      Err(e) => YerbaResult::err(&e.to_string()),
    }
  })
}

#[no_mangle]
pub unsafe extern "C" fn yerba_document_insert(
  document: *mut Document,
  selector: *const c_char,
  value: *const c_char,
  value_length: usize,
  value_type: YerbaValueType,
  plain: bool,
  style: *const c_char,
  before: *const c_char,
  after: *const c_char,
  at: i64,
) -> YerbaResult {
  guarded(|| {
    let document = &mut *document;
    let selector_string = CStr::from_ptr(selector).to_str().unwrap_or("");
    let raw_value = borrow_value(value, value_length);

    let value_string = match value_type {
      YerbaValueType::String if !plain => {
        let style = if style.is_null() { None } else { CStr::from_ptr(style).to_str().ok() };

        crate::syntax::quote_scalar_styled(raw_value, style)
      }

      _ => raw_value.to_string(),
    };

    let position = if at >= 0 {
      InsertPosition::At(at as usize)
    } else if !before.is_null() {
      let target = CStr::from_ptr(before).to_str().unwrap_or("");
      InsertPosition::before(target)
    } else if !after.is_null() {
      let target = CStr::from_ptr(after).to_str().unwrap_or("");
      InsertPosition::after(target)
    } else {
      InsertPosition::Last
    };

    let result = if plain {
      document.insert_fragment_into(selector_string, &value_string, position)
    } else {
      document.insert_into(selector_string, &value_string, position)
    };

    match result {
      Ok(()) => YerbaResult::ok(),
      Err(e) => YerbaResult::err(&e.to_string()),
    }
  })
}

#[no_mangle]
pub unsafe extern "C" fn yerba_document_insert_object(
  document: *mut Document,
  selector: *const c_char,
  json: *const c_char,
  before: *const c_char,
  after: *const c_char,
  at: i64,
) -> YerbaResult {
  guarded(|| {
    let document = &mut *document;
    let selector_string = CStr::from_ptr(selector).to_str().unwrap_or("");
    let json_string = CStr::from_ptr(json).to_str().unwrap_or("");

    let json_value: serde_json::Value = match serde_json::from_str(json_string) {
      Ok(value) => value,
      Err(e) => return YerbaResult::err(&format!("Invalid JSON: {}", e)),
    };

    let position = if at >= 0 {
      InsertPosition::At(at as usize)
    } else if !before.is_null() {
      let target = CStr::from_ptr(before).to_str().unwrap_or("");
      InsertPosition::before(target)
    } else if !after.is_null() {
      let target = CStr::from_ptr(after).to_str().unwrap_or("");
      InsertPosition::after(target)
    } else {
      InsertPosition::Last
    };

    match document.insert_object(selector_string, &json_value, position) {
      Ok(()) => YerbaResult::ok(),
      Err(e) => YerbaResult::err(&e.to_string()),
    }
  })
}

#[no_mangle]
pub unsafe extern "C" fn yerba_document_delete(document: *mut Document, selector: *const c_char) -> YerbaResult {
  guarded(|| {
    let document = &mut *document;
    let selector_string = CStr::from_ptr(selector).to_str().unwrap_or("");

    match document.delete(selector_string) {
      Ok(()) => YerbaResult::ok(),
      Err(e) => YerbaResult::err(&e.to_string()),
    }
  })
}

#[no_mangle]
pub unsafe extern "C" fn yerba_document_insert_objects(document: *mut Document, selector: *const c_char, json: *const c_char) -> YerbaResult {
  guarded(|| {
    let document = &mut *document;
    let selector_string = CStr::from_ptr(selector).to_str().unwrap_or("");
    let json_string = CStr::from_ptr(json).to_str().unwrap_or("");

    let json_values: Vec<serde_json::Value> = match serde_json::from_str(json_string) {
      Ok(values) => values,
      Err(e) => return YerbaResult::err(&format!("Invalid JSON: {}", e)),
    };

    match document.insert_objects(selector_string, &json_values) {
      Ok(()) => YerbaResult::ok(),
      Err(e) => YerbaResult::err(&e.to_string()),
    }
  })
}

#[no_mangle]
pub unsafe extern "C" fn yerba_document_remove(document: *mut Document, selector: *const c_char, value: *const c_char) -> YerbaResult {
  guarded(|| {
    let document = &mut *document;
    let selector_string = CStr::from_ptr(selector).to_str().unwrap_or("");
    let value_string = CStr::from_ptr(value).to_str().unwrap_or("");

    match document.remove(selector_string, value_string) {
      Ok(()) => YerbaResult::ok(),
      Err(e) => YerbaResult::err(&e.to_string()),
    }
  })
}

#[no_mangle]
pub unsafe extern "C" fn yerba_document_remove_at(document: *mut Document, selector: *const c_char, index: usize) -> YerbaResult {
  guarded(|| {
    let document = &mut *document;
    let selector_string = CStr::from_ptr(selector).to_str().unwrap_or("");

    match document.remove_at(selector_string, index) {
      Ok(()) => YerbaResult::ok(),
      Err(e) => YerbaResult::err(&e.to_string()),
    }
  })
}

#[no_mangle]
pub unsafe extern "C" fn yerba_document_move_item(document: *mut Document, selector: *const c_char, from: usize, to: usize) -> YerbaResult {
  guarded(|| {
    let document = &mut *document;
    let selector_string = CStr::from_ptr(selector).to_str().unwrap_or("");

    match document.move_item(selector_string, from, to) {
      Ok(()) => YerbaResult::ok(),
      Err(e) => YerbaResult::err(&e.to_string()),
    }
  })
}

#[no_mangle]
pub unsafe extern "C" fn yerba_document_rename(document: *mut Document, source: *const c_char, dest: *const c_char) -> YerbaResult {
  guarded(|| {
    let document = &mut *document;
    let source_string = CStr::from_ptr(source).to_str().unwrap_or("");
    let dest_string = CStr::from_ptr(dest).to_str().unwrap_or("");

    match document.rename(source_string, dest_string) {
      Ok(()) => YerbaResult::ok(),
      Err(e) => YerbaResult::err(&e.to_string()),
    }
  })
}

#[no_mangle]
pub unsafe extern "C" fn yerba_document_sort(
  document: *mut Document,
  selector: *const c_char,
  by: *const c_char,
  case_sensitive: bool,
  missing: *const c_char,
) -> YerbaResult {
  guarded(|| {
    let document = &mut *document;
    let selector_string = CStr::from_ptr(selector).to_str().unwrap_or("");

    let by_string = if by.is_null() { None } else { CStr::from_ptr(by).to_str().ok() };

    let sort_fields: Vec<crate::SortField> = match by_string {
      Some(fields) => crate::SortField::parse_list(fields),
      None => vec![],
    };

    let missing = if missing.is_null() {
      None
    } else {
      match CStr::from_ptr(missing).to_str().unwrap_or("").parse::<crate::SortMissing>() {
        Ok(missing) => Some(missing),
        Err(error) => return YerbaResult::err(&error),
      }
    };

    match document.sort_items_with(selector_string, &sort_fields, case_sensitive, missing) {
      Ok(()) => YerbaResult::ok(),
      Err(e) => YerbaResult::err(&e.to_string()),
    }
  })
}

#[no_mangle]
pub unsafe extern "C" fn yerba_document_reorder(document: *mut Document, selector: *const c_char, by: *const c_char, order_csv: *const c_char) -> YerbaResult {
  guarded(|| {
    let document = &mut *document;
    let selector_string = CStr::from_ptr(selector).to_str().unwrap_or("");
    let by_string = CStr::from_ptr(by).to_str().unwrap_or("");
    let order_string = CStr::from_ptr(order_csv).to_str().unwrap_or("");

    let desired_order: Vec<&str> = order_string.split(',').map(|s| s.trim()).collect();

    match document.reorder_items(selector_string, by_string, &desired_order) {
      Ok(()) => YerbaResult::ok(),
      Err(e) => YerbaResult::err(&e.to_string()),
    }
  })
}

#[no_mangle]
pub unsafe extern "C" fn yerba_document_sort_keys(document: *mut Document, selector: *const c_char, order: *const c_char) -> YerbaResult {
  guarded(|| {
    let document = &mut *document;
    let selector_string = CStr::from_ptr(selector).to_str().unwrap_or("");
    let order_string = CStr::from_ptr(order).to_str().unwrap_or("");
    let key_order: Vec<&str> = order_string.split(',').collect();

    match document.sort_keys(selector_string, &key_order) {
      Ok(()) => YerbaResult::ok(),
      Err(e) => YerbaResult::err(&e.to_string()),
    }
  })
}

#[no_mangle]
pub unsafe extern "C" fn yerba_document_quote_style(
  document: *mut Document,
  selector: *const c_char,
  key_style: *const c_char,
  value_style: *const c_char,
) -> YerbaResult {
  guarded(|| {
    let document = &mut *document;

    let selector = if selector.is_null() { None } else { CStr::from_ptr(selector).to_str().ok() };

    let key = if key_style.is_null() {
      None
    } else {
      CStr::from_ptr(key_style).to_str().ok().and_then(|s| s.parse::<crate::KeyStyle>().ok())
    };

    let value = if value_style.is_null() {
      None
    } else {
      CStr::from_ptr(value_style).to_str().ok().and_then(|s| s.parse::<QuoteStyle>().ok())
    };

    match document.enforce_quote_style(key.as_ref(), value.as_ref(), selector) {
      Ok(()) => YerbaResult::ok(),
      Err(e) => YerbaResult::err(&e.to_string()),
    }
  })
}

#[no_mangle]
pub unsafe extern "C" fn yerba_document_blank_lines(document: *mut Document, selector: *const c_char, count: usize) -> YerbaResult {
  guarded(|| {
    let document = &mut *document;
    let selector_string = CStr::from_ptr(selector).to_str().unwrap_or("");

    match document.enforce_blank_lines(selector_string, count) {
      Ok(()) => YerbaResult::ok(),
      Err(e) => YerbaResult::err(&e.to_string()),
    }
  })
}

/// Caller must free with yerba_string_free.
#[cfg(feature = "schema")]
#[no_mangle]
pub unsafe extern "C" fn yerba_document_validate_schema(document: *const Document, schema_json: *const c_char, selector: *const c_char) -> *mut c_char {
  guarded(|| {
    let document = &*document;
    let schema_string = CStr::from_ptr(schema_json).to_str().unwrap_or("");
    let selector_string = if selector.is_null() { None } else { CStr::from_ptr(selector).to_str().ok() };

    let schema: serde_json::Value = match serde_json::from_str(schema_string) {
      Ok(schema) => schema,
      Err(e) => {
        let error = serde_json::json!([{"message": format!("invalid schema: {}", e), "selector": "", "line": null}]);
        return CString::new(error.to_string()).unwrap_or_default().into_raw();
      }
    };

    let errors = document.validate_schema(&schema, false, selector_string);

    if errors.is_empty() {
      return ptr::null_mut();
    }

    let json_errors: Vec<serde_json::Value> = errors
      .iter()
      .map(|error| {
        serde_json::json!({
          "message": error.message,
          "path": error.path,
          "line": error.line,
          "item_label": error.item_label,
        })
      })
      .collect();

    CString::new(serde_json::to_string(&json_errors).unwrap_or_else(|_| "[]".to_string()))
      .unwrap_or_default()
      .into_raw()
  })
}

/// Caller must free with yerba_string_free.
#[cfg(feature = "cli")]
#[no_mangle]
pub unsafe extern "C" fn yerba_yerbafile_find(directory: *const c_char) -> *mut c_char {
  guarded(|| {
    let start = if directory.is_null() {
      std::env::current_dir().ok()
    } else {
      CStr::from_ptr(directory).to_str().ok().map(std::path::PathBuf::from)
    };

    let selector = match start {
      Some(dir) => crate::Yerbafile::find_from(dir),
      None => None,
    };

    match selector {
      Some(selector) => CString::new(selector.to_string_lossy().to_string()).unwrap_or_default().into_raw(),
      None => ptr::null_mut(),
    }
  })
}

#[cfg(feature = "cli")]
#[no_mangle]
pub unsafe extern "C" fn yerba_document_apply_yerbafile(document: *mut Document, file_path: *const c_char, yerbafile_path: *const c_char) -> YerbaResult {
  guarded(|| {
    let document = &mut *document;
    let file_path_string = CStr::from_ptr(file_path).to_str().unwrap_or("");

    let yerbafile = if yerbafile_path.is_null() {
      match crate::Yerbafile::find() {
        Some(selector) => match crate::Yerbafile::load(&selector) {
          Ok(yerbafile) => yerbafile,
          Err(e) => return YerbaResult::err(&e.to_string()),
        },

        None => return YerbaResult::err("No Yerbafile found"),
      }
    } else {
      let selector = CStr::from_ptr(yerbafile_path).to_str().unwrap_or("");

      match crate::Yerbafile::load(selector) {
        Ok(yerbafile) => yerbafile,
        Err(e) => return YerbaResult::err(&e.to_string()),
      }
    };

    match yerbafile.apply_to_document(document, file_path_string) {
      Ok(_) => YerbaResult::ok(),
      Err(e) => YerbaResult::err(&e.to_string()),
    }
  })
}

#[no_mangle]
pub unsafe extern "C" fn yerba_document_to_string(document: *const Document) -> *mut c_char {
  guarded(|| {
    let document = &*document;
    let content = document.to_string();

    CString::new(content).unwrap_or_default().into_raw()
  })
}

#[no_mangle]
pub unsafe extern "C" fn yerba_quote_scalar(value: *const c_char, length: usize, style: *const c_char) -> *mut c_char {
  guarded(|| {
    let bytes = std::slice::from_raw_parts(value as *const u8, length);

    let Ok(value) = std::str::from_utf8(bytes) else {
      return std::ptr::null_mut();
    };

    let style = if style.is_null() { None } else { CStr::from_ptr(style).to_str().ok() };

    CString::new(crate::syntax::quote_scalar_styled(value, style))
      .map(|string| string.into_raw())
      .unwrap_or(std::ptr::null_mut())
  })
}

#[no_mangle]
pub unsafe extern "C" fn yerba_string_free(s: *mut c_char) {
  if !s.is_null() {
    drop(CString::from_raw(s));
  }
}

#[no_mangle]
pub unsafe extern "C" fn yerba_result_free(result: YerbaResult) {
  if !result.error.is_null() {
    drop(CString::from_raw(result.error));
  }
}

#[no_mangle]
pub unsafe extern "C" fn yerba_document_nodes(document: *const Document) -> YerbaNodeList {
  guarded(|| {
    let document = &*document;

    let records: Vec<YerbaNodeRecord> = document
      .node_records()
      .into_iter()
      .map(|record| YerbaNodeRecord {
        parent: record.parent.map(|parent| parent as isize).unwrap_or(-1),
        node_type: record.node_type,
        selector: CString::new(record.selector).unwrap_or_default().into_raw(),
        key_name: record
          .key_name
          .map(|name| CString::new(name).unwrap_or_default().into_raw())
          .unwrap_or(ptr::null_mut()),
        value: match record.scalar {
          Some(scalar) => YerbaTypedValue::new(&scalar.text, detect_yaml_type(&scalar)),
          None => YerbaTypedValue {
            text: ptr::null_mut(),
            value_type: YerbaValueType::Null,
          },
        },
        has_value: record.has_value,
        location: location_to_ffi(record.location),
        key_location: location_to_ffi(record.key_location),
      })
      .collect();

    let mut records = records.into_boxed_slice();
    let list = YerbaNodeList {
      records: records.as_mut_ptr(),
      length: records.len(),
    };

    std::mem::forget(records);

    list
  })
}

#[no_mangle]
pub unsafe extern "C" fn yerba_node_list_free(list: YerbaNodeList) {
  if list.records.is_null() {
    return;
  }

  let records = Box::from_raw(std::ptr::slice_from_raw_parts_mut(list.records, list.length));

  for record in records.iter() {
    for pointer in [record.selector, record.key_name, record.value.text] {
      if !pointer.is_null() {
        drop(CString::from_raw(pointer));
      }
    }
  }
}

#[no_mangle]
pub unsafe extern "C" fn yerba_get_result_free(result: YerbaGetResult) {
  if !result.single.text.is_null() {
    drop(CString::from_raw(result.single.text));
  }

  if !result.list.json.is_null() {
    drop(CString::from_raw(result.list.json));
  }

  if !result.key_name.is_null() {
    drop(CString::from_raw(result.key_name));
  }
}

fn located_nodes_to_list(nodes: &[crate::LocatedNode]) -> YerbaTypedList {
  let results: Vec<serde_json::Value> = nodes
    .iter()
    .map(|node| {
      let mut value = serde_json::json!({
        "node_type": node.node_type,
        "selector": node.selector,
        "line": node.line,
        "location": location_json(&node.location),
      });

      if let Some(file_path) = &node.file_path {
        value["file_path"] = serde_json::json!(file_path);
      }

      if let Some(text) = &node.text {
        value["text"] = serde_json::json!(typed_text(text, node.value_type.unwrap_or(YerbaValueType::String)));
      }

      if let Some(vt) = node.value_type {
        value["type"] = serde_json::json!(vt as u8);
      }

      if let Some(key_name) = &node.key_name {
        value["key_name"] = serde_json::json!(key_name);
        value["key_location"] = location_json(&node.key_location);
      }

      value
    })
    .collect();

  let length = results.len();
  let json = serde_json::to_string(&results).unwrap_or_else(|_| "[]".to_string());

  YerbaTypedList {
    json: CString::new(json).unwrap_or_default().into_raw(),
    length,
  }
}

#[cfg(feature = "glob")]
#[no_mangle]
pub unsafe extern "C" fn yerba_glob_get(glob_pattern: *const c_char, selector: *const c_char) -> YerbaTypedList {
  guarded(|| {
    let pattern = CStr::from_ptr(glob_pattern).to_str().unwrap_or("");
    let selector_string = CStr::from_ptr(selector).to_str().unwrap_or("");

    located_nodes_to_list(&crate::glob_get(pattern, selector_string))
  })
}

#[no_mangle]
pub unsafe extern "C" fn yerba_document_get_all(document: *const Document, selector: *const c_char) -> YerbaTypedList {
  guarded(|| {
    let document = &*document;
    let selector_string = CStr::from_ptr(selector).to_str().unwrap_or("");

    located_nodes_to_list(&document.get_all_located(selector_string))
  })
}

#[cfg(feature = "glob")]
#[no_mangle]
pub unsafe extern "C" fn yerba_glob_find(
  glob_pattern: *const c_char,
  selector: *const c_char,
  condition: *const c_char,
  select: *const c_char,
) -> YerbaTypedList {
  guarded(|| {
    let pattern = CStr::from_ptr(glob_pattern).to_str().unwrap_or("");
    let selector_string = CStr::from_ptr(selector).to_str().unwrap_or("");
    let condition_string = if condition.is_null() { None } else { CStr::from_ptr(condition).to_str().ok() };
    let select_string = if select.is_null() { None } else { CStr::from_ptr(select).to_str().ok() };

    let all_results = crate::glob_find(pattern, selector_string, condition_string, select_string).unwrap_or_default();
    let length = all_results.len();
    let json = serde_json::to_string_pretty(&all_results).unwrap_or_else(|_| "[]".to_string());

    YerbaTypedList {
      json: CString::new(json).unwrap_or_default().into_raw(),
      length,
    }
  })
}
