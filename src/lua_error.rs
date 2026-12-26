// Shared Lua/panic error-formatting toolkit. Each platform entry point
// (`main_desktop`, `main_android`, `main_web`) and the Android `cdylib` lib
// target compiles this module but exercises a different subset of its helpers,
// so some are unused per target.
#![allow(dead_code)]

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};

/// A value's type in the words that scripts use. Whole numbers are not a type of their own.
pub(crate) fn type_name(value: &mlua::Value) -> &'static str {
    match value {
        mlua::Value::Integer(_) => "number",
        value => value.type_name(),
    }
}

fn panic_payload_to_string(payload: &(dyn Any + Send)) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        return (*message).to_string();
    }
    if let Some(message) = payload.downcast_ref::<String>() {
        return message.clone();
    }
    if let Some(error) = payload.downcast_ref::<mlua::Error>() {
        return format!("mlua::Error: {}", describe_lua_error(error));
    }
    "non-string panic payload".to_string()
}

fn format_traceback(traceback: &str) -> Option<String> {
    let trimmed = traceback.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn join_context(context: &str, message: String) -> String {
    let trimmed = context.trim();
    if trimmed.is_empty() {
        return message;
    }
    if message.is_empty() || message.starts_with(trimmed) {
        return message;
    }
    format!("{trimmed}\n{message}")
}

fn flatten_lua_error(error: &mlua::Error) -> (String, Option<String>) {
    match error {
        mlua::Error::CallbackError { traceback, cause } => {
            let (message, nested_traceback) = flatten_lua_error(cause.as_ref());
            (
                message,
                nested_traceback.or_else(|| format_traceback(traceback)),
            )
        }
        mlua::Error::WithContext { context, cause } => {
            let (message, traceback) = flatten_lua_error(cause.as_ref());
            (join_context(context, message), traceback)
        }
        mlua::Error::ExternalError(err) => {
            let mut message = err.to_string().trim().to_string();
            let mut source = err.source();
            // Bound traversal: custom Error implementations can contain cycles.
            for _ in 0..16 {
                let Some(cause) = source else { break };
                message.push_str("\nCaused by: ");
                message.push_str(&cause.to_string());
                source = cause.source();
            }
            (message, None)
        }
        _ => {
            let message = error.to_string().trim().to_string();
            (message, None)
        }
    }
}

pub fn describe_lua_error(error: &mlua::Error) -> String {
    let (mut message, traceback) = flatten_lua_error(error);
    if message.trim().is_empty() {
        return format!("(empty Lua error message)\nDebug: {error:?}");
    }

    if !message.contains("stack traceback:") {
        if let Some(traceback) = traceback {
            message.push('\n');
            message.push_str(&traceback);
        }
    }

    message
}

pub fn describe_panic(payload: &(dyn Any + Send)) -> String {
    panic_payload_to_string(payload)
}

pub fn protect_lua_call<F>(context: &str, call: F) -> mlua::Result<()>
where
    F: FnOnce() -> mlua::Result<()>,
{
    protect_lua_call_with(|| context, call)
}

pub(crate) fn protect_lua_call_with<F, C>(context: impl FnOnce() -> C, call: F) -> mlua::Result<()>
where
    F: FnOnce() -> mlua::Result<()>,
    C: std::fmt::Display,
{
    match catch_unwind(AssertUnwindSafe(call)) {
        Ok(result) => result.map_err(|error| {
            mlua::Error::external(format!("{}\n{}", context(), describe_lua_error(&error)))
        }),
        Err(payload) => Err(mlua::Error::external(format!(
            "Rust panic while {}\nPanic: {}",
            context(),
            describe_panic(payload.as_ref())
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Debug)]
    struct Wrapped(std::io::Error);
    impl std::fmt::Display for Wrapped {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            write!(f, "opening save")
        }
    }
    impl std::error::Error for Wrapped {
        fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
            Some(&self.0)
        }
    }
    #[test]
    fn retains_external_error_sources() {
        let error = mlua::Error::external(Wrapped(std::io::Error::other("disk unavailable")));
        assert_eq!(
            describe_lua_error(&error),
            "opening save\nCaused by: disk unavailable"
        );
    }
}
