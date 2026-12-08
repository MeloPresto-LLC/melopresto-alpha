// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
use std::{cell::RefCell,ffi::{c_char,CString}};
thread_local! {static ERROR:RefCell<CString>=RefCell::new(CString::new("No error").unwrap());}
pub(crate) fn report(error:impl std::fmt::Display){ERROR.with(|slot|*slot.borrow_mut()=CString::new(error.to_string().replace('\0'," ")).unwrap());}
#[no_mangle] pub extern "C" fn melo_output_error()->*const c_char {ERROR.with(|slot|slot.borrow().as_ptr())}
