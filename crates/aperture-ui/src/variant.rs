//! QVariant constructors for model roles.
//!
//! cxx-qt-lib 0.10 only implements `From<&T>`, so these helpers keep the
//! model code free of temporary-reference noise.

use cxx_qt_lib::{QString, QVariant};

pub fn text(value: &str) -> QVariant {
    QVariant::from(&QString::from(value))
}

pub fn flag(value: bool) -> QVariant {
    QVariant::from(&value)
}

pub fn number(value: i64) -> QVariant {
    QVariant::from(&value)
}
