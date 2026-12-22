//! Saving a P&ID to a file of its own and loading it back, to reuse a diagram in other layouts.
//!
//! Stream bindings are saved as they are. They point at the same data again only when the file
//! is loaded with the same data source and MAVLink profile it was saved with.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::PidWidget;
use crate::{
    layout::CURRENT_LAYOUT_SCHEMA,
    ui::components::{staleness, threshold::Thresholds},
};

/// Marks a file as a SEGS v2 P&ID export.
const FORMAT: &str = "segs-pid";
/// Layout schema that added the diagram's stale threshold.
const STALE_THRESHOLD_SCHEMA: u32 = 11;
/// Layout schema that added value thresholds to value display symbols.
const VALUE_THRESHOLDS_SCHEMA: u32 = 12;

/// Writes `diagram` to `path` as JSON.
///
/// Returns a readable error when the file cannot be written.
pub(super) fn export(path: &Path, diagram: &PidWidget) -> Result<(), String> {
    let file = ExportFile {
        format: FORMAT,
        schema_version: CURRENT_LAYOUT_SCHEMA,
        diagram,
    };
    let json = serde_json::to_string_pretty(&file).map_err(|error| format!("Cannot encode the diagram: {error}"))?;
    std::fs::write(path, json).map_err(|error| format!("Cannot write {}: {error}", path.display()))
}

/// Reads a diagram exported with [`export`] and appends it to `diagram`.
///
/// Files from before schema 11 lack the stale threshold, and files from before schema 12 lack
/// the value display thresholds; both are filled in before decoding. Any later change to the P&ID wire format must convert older files here as well.
///
/// Returns the number of symbols added, or a readable error when the file cannot be read,
/// is not a P&ID export, or was written by a newer version; on error `diagram` is unchanged.
pub(super) fn import(path: &Path, diagram: &mut PidWidget) -> Result<usize, String> {
    let text = std::fs::read_to_string(path).map_err(|error| format!("Cannot read {}: {error}", path.display()))?;

    // Check what the file is before decoding the diagram, for a clearer error
    let header: Header = serde_json::from_str(&text).map_err(|_| "Not a SEGS P&ID file".to_owned())?;
    if header.format != FORMAT {
        return Err("Not a SEGS P&ID file".to_owned());
    }
    if header.schema_version > CURRENT_LAYOUT_SCHEMA {
        return Err(format!(
            "Saved by a newer version with layout schema {}, this version reads up to {}",
            header.schema_version, CURRENT_LAYOUT_SCHEMA
        ));
    }

    // Fill in the stale threshold missing from older files, which appending does not use
    let mut file: Value = serde_json::from_str(&text).map_err(|error| format!("Damaged P&ID file: {error}"))?;
    if header.schema_version < STALE_THRESHOLD_SCHEMA
        && let Some(diagram) = file.get_mut("diagram").and_then(Value::as_object_mut)
    {
        diagram
            .entry("stale_after_ms")
            .or_insert(staleness::DEFAULT_STALE_AFTER_MS.into());
    }

    // Fill in disabled value display thresholds missing from older files
    if header.schema_version < VALUE_THRESHOLDS_SCHEMA
        && let Some(elements) = file.pointer_mut("/diagram/elements").and_then(Value::as_array_mut)
    {
        let disabled = serde_json::to_value(Thresholds::default()).expect("thresholds serialize to JSON");
        for element in elements {
            if let Some(display) = element
                .pointer_mut("/symbol/ValueDisplay")
                .and_then(Value::as_object_mut)
            {
                display.entry("thresholds").or_insert_with(|| disabled.clone());
            }
        }
    }
    let file: ImportFile = serde_json::from_value(file).map_err(|error| format!("Damaged P&ID file: {error}"))?;
    let elements = file.diagram.elements.len();
    diagram.append(file.diagram);
    Ok(elements)
}

#[derive(Serialize)]
struct ExportFile<'a> {
    format: &'a str,
    /// Layout schema the diagram was serialized with, since it shares the layout wire format.
    schema_version: u32,
    diagram: &'a PidWidget,
}

#[derive(Deserialize)]
struct Header {
    format: String,
    schema_version: u32,
}

#[derive(Deserialize)]
struct ImportFile {
    diagram: PidWidget,
}
