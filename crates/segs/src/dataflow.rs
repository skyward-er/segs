#![allow(dead_code)]

pub mod adapter;
pub mod mapping;
pub mod preview;
pub mod protocol;
pub mod skyward_mavlink_adapter;
pub mod store;
pub mod transport;

use std::{fmt, num::NonZeroUsize, time::SystemTime};

use ahash::HashMap;
use lexical_write_float::{FormattedSize, Options, ToLexicalWithOptions, format::STANDARD};
use serde::{Deserialize, Serialize};

const FLOAT_FORMAT_OPTIONS: Options = Options::builder()
    .max_significant_digits(NonZeroUsize::new(8))
    .trim_floats(false)
    .build_strict();

/// An opaque handler that uniquely represents a data stream.
/// Adapters are responsible for generating a uniform key space based on the data source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DataKey(u64);

/// An opaque handler that uniquely represents a source of data, such as a specific system or component.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SourceKey(u32);

/// An opaque handler that uniquely represents a protocol message schema.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MessageKey(u64);

/// A protocol-independent identifier for a command sequence in the central datastore.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CommandId(u64);

/// An opaque handler that uniquely represents a data stream coming from a specific source.
/// This is the key that will be used to store and retrieve data in the central [`DataStore`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct StreamKey {
    pub source_key: SourceKey,
    pub data_key: DataKey,
}

#[derive(Debug, Clone, Copy)]
pub struct DataPoint<T> {
    /// Seconds on the owning [`store::DataStore`] clock
    pub timestamp: f64,
    pub value: T,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataType {
    U8,
    U16,
    U32,
    U64,
    I8,
    I16,
    I32,
    I64,
    F32,
    F64,
    Bool,
    String,
}

impl fmt::Display for DataType {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::U8 => "u8",
            Self::U16 => "u16",
            Self::U32 => "u32",
            Self::U64 => "u64",
            Self::I8 => "i8",
            Self::I16 => "i16",
            Self::I32 => "i32",
            Self::I64 => "i64",
            Self::F32 => "f32",
            Self::F64 => "f64",
            Self::Bool => "bool",
            Self::String => "string",
        })
    }
}

/// Chronologically ordered samples received for one data field.
///
/// Samples in every variant have monotonically nondecreasing timestamps, which
/// allows consumers to select time ranges with binary search.
pub enum DataStream {
    /// Floating-point samples ordered by timestamp.
    F64(Vec<DataPoint<f64>>),
    /// Integer samples ordered by timestamp.
    I64(Vec<DataPoint<i64>>),
    /// Text samples ordered by timestamp.
    String(Vec<DataPoint<String>>),
}

impl DataStream {
    /// Returns the most recent sample in this stream.
    ///
    /// The returned tuple contains the store-clock timestamp in seconds
    /// followed by the sample value. `None` means the stream has no samples.
    pub fn last(&self) -> Option<(f64, DataValue)> {
        match self {
            Self::F64(points) => points
                .last()
                .map(|point| (point.timestamp, DataValue::F64(point.value))),
            Self::I64(points) => points
                .last()
                .map(|point| (point.timestamp, DataValue::I64(point.value))),
            Self::String(points) => points
                .last()
                .map(|point| (point.timestamp, DataValue::String(point.value.clone()))),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum DataValue {
    U8(u8),
    U16(u16),
    U32(u32),
    U64(u64),
    I8(i8),
    I16(i16),
    I32(i32),
    I64(i64),
    F32(f32),
    F64(f64),
    Bool(bool),
    String(String),
}

impl DataValue {
    /// Returns the value as a floating-point number.
    ///
    /// Returns `None` for booleans and strings, which have no numeric magnitude.
    /// 64-bit integers beyond 2^53 lose precision in the conversion.
    pub fn as_f64(&self) -> Option<f64> {
        match *self {
            Self::U8(value) => Some(value.into()),
            Self::U16(value) => Some(value.into()),
            Self::U32(value) => Some(value.into()),
            Self::U64(value) => Some(value as f64),
            Self::I8(value) => Some(value.into()),
            Self::I16(value) => Some(value.into()),
            Self::I32(value) => Some(value.into()),
            Self::I64(value) => Some(value as f64),
            Self::F32(value) => Some(value.into()),
            Self::F64(value) => Some(value),
            Self::Bool(_) | Self::String(_) => None,
        }
    }
}

impl fmt::Display for DataValue {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::U8(value) => value.fmt(formatter),
            Self::U16(value) => value.fmt(formatter),
            Self::U32(value) => value.fmt(formatter),
            Self::U64(value) => value.fmt(formatter),
            Self::I8(value) => value.fmt(formatter),
            Self::I16(value) => value.fmt(formatter),
            Self::I32(value) => value.fmt(formatter),
            Self::I64(value) => value.fmt(formatter),
            Self::F32(value) if formatter.precision().is_some() => value.fmt(formatter),
            Self::F32(value) => {
                // Use bounded adaptive formatting when no precision was requested
                let mut buffer = [0; f32::FORMATTED_SIZE_DECIMAL];
                let formatted = value.to_lexical_with_options::<STANDARD>(&mut buffer, &FLOAT_FORMAT_OPTIONS);
                formatter.write_str(std::str::from_utf8(formatted).map_err(|_| fmt::Error)?)
            }
            Self::F64(value) if formatter.precision().is_some() => value.fmt(formatter),
            Self::F64(value) => {
                // Use bounded adaptive formatting when no precision was requested
                let mut buffer = [0; f64::FORMATTED_SIZE_DECIMAL];
                let formatted = value.to_lexical_with_options::<STANDARD>(&mut buffer, &FLOAT_FORMAT_OPTIONS);
                formatter.write_str(std::str::from_utf8(formatted).map_err(|_| fmt::Error)?)
            }
            Self::Bool(value) => value.fmt(formatter),
            Self::String(value) => value.fmt(formatter),
        }
    }
}

pub enum CommandStatus {
    /// The command is pending response.
    Pending,
    /// The command did not receive a final response before its deadline.
    TimedOut,
    /// The command was completed successfully.
    Success,
    /// The command was rejected by the target.
    Rejected,
    /// The command encountered a local error.
    LocalError,
}

impl fmt::Display for CommandStatus {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Pending => "Pending",
            Self::TimedOut => "Timed out",
            Self::Success => "Success",
            Self::Rejected => "Rejected",
            Self::LocalError => "Local error",
        })
    }
}

/// Command type stored as key-value pairs for maximum flexibility of representation.
pub struct Command {
    pub key: MessageKey,
    pub target: SourceKey,
    pub timestamp: SystemTime,
    pub fields: HashMap<DataKey, DataValue>,
}

pub struct CommandSequence {
    pub id: CommandId,
    pub status: CommandStatus,
    pub request: Command,
    pub responses: Vec<Command>,
}

/// Testing module exposing functionality that would otherwise be private.
#[cfg(test)]
pub mod testing {
    use super::*;

    pub const fn stream_key(source_key: u32, data_key: u64) -> StreamKey {
        StreamKey {
            source_key: SourceKey(source_key),
            data_key: DataKey(data_key),
        }
    }

    pub const fn message_key(value: u64) -> MessageKey {
        MessageKey(value)
    }

    #[test]
    fn float_values_use_bounded_adaptive_formatting() {
        assert_eq!(DataValue::F64(9.5e-44).to_string(), "9.5e-44");
        assert_eq!(DataValue::F64(1e30).to_string(), "1.0e30");
        assert_eq!(DataValue::F64(45.12345678).to_string(), "45.123457");
        assert_eq!(DataValue::F32(1.25).to_string(), "1.25");
        assert_eq!(DataValue::F32(1.0).to_string(), "1.0");
    }
}
