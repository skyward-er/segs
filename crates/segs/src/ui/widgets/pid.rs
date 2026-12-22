mod canvas;
mod editor;
mod file;
mod history;
mod import_v1;
mod paint;
mod properties;

pub use editor::PidEditor;

use ahash::{HashMap, HashMapExt};
use egui::{Color32, Pos2, Rect, Ui, Vec2, pos2, vec2};
use serde::{Deserialize, Serialize};

use crate::{
    dataflow::{DataValue, StreamKey, preview::PreviewContext, store::DataStore},
    ui::{
        components::{staleness, threshold::Thresholds},
        widget_settings::{WidgetDataSetting, WidgetSetting},
        widgets::WidgetTrait,
    },
};

/// Gap left between an existing diagram and one appended to it, in diagram units.
const APPEND_GAP: f32 = 10.0;

/// Piping and instrumentation diagram showing live valve states and values.
///
/// Stores only the diagram definition. Live state is derived from the [`DataStore`] on every frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PidWidget {
    /// Diagram elements in insertion order, which is also the paint order.
    elements: Vec<Element>,
    /// Pipes between element anchors, painted under the elements.
    connections: Vec<Connection>,
    /// Id given to the next added element, so ids are never reused within a diagram.
    next_element_id: u32,
    /// Milliseconds without a new sample after which a symbol is dimmed and flagged stale.
    stale_after_ms: i64,
}

impl Default for PidWidget {
    /// Creates an empty diagram with the default stale threshold.
    fn default() -> Self {
        Self {
            elements: Vec::new(),
            connections: Vec::new(),
            next_element_id: 0,
            stale_after_ms: staleness::DEFAULT_STALE_AFTER_MS,
        }
    }
}

impl WidgetTrait for PidWidget {
    fn show(&self, ui: &mut Ui, data_store: &mut DataStore) {
        paint::show(self, ui, data_store);
    }

    /// Replaces the empty gallery diagram with a small example bound to the sample streams.
    fn configure_preview(&mut self, preview: &PreviewContext) {
        if self.elements.is_empty() {
            *self = Self::example(preview.integer_stream, preview.numeric_stream);
        }
    }

    /// Streams are bound per symbol inside the diagram editor.
    fn data_settings(&mut self) -> Vec<WidgetDataSetting<'_>> {
        Vec::new()
    }

    /// Returns the stale threshold, edited below the diagram editor button.
    fn settings(&mut self) -> Vec<WidgetSetting<'_>> {
        vec![staleness::stale_after_setting(&mut self.stale_after_ms)]
    }

    fn display_name(&self) -> &'static str {
        "P&ID"
    }

    fn min_size(&self) -> Vec2 {
        Vec2::new(2.0, 2.0)
    }

    fn default_size(&self) -> Vec2 {
        Vec2::new(6.0, 4.0)
    }
}

impl PidWidget {
    /// Adds a new unrotated element centered at `pos`.
    ///
    /// Returns the identifier of the new element, unique within this diagram.
    pub fn add_element(&mut self, pos: Pos2, symbol: Symbol) -> ElementId {
        self.add_rotated_element(pos, Rotation::default(), symbol)
    }

    /// Adds a new element centered at `pos` with the given orientation.
    ///
    /// Returns the identifier of the new element, unique within this diagram.
    fn add_rotated_element(&mut self, pos: Pos2, rotation: Rotation, symbol: Symbol) -> ElementId {
        let id = ElementId(self.next_element_id);
        self.next_element_id += 1;
        self.elements.push(Element {
            id,
            pos,
            rotation,
            symbol,
        });
        id
    }

    /// Removes an element and every connection attached to it.
    pub fn remove_element(&mut self, id: ElementId) {
        self.elements.retain(|element| element.id != id);
        self.remove_connections(|_, connection| connection.start.element == id || connection.end.element == id);
    }

    /// Removes pipe `index`, dissolving a junction it leaves with fewer than three pipes.
    /// Out-of-range indices are ignored.
    pub fn remove_connection(&mut self, index: usize) {
        self.remove_connections(|position, _| position == index);
    }

    /// Replaces an element's symbol and removes connections to anchors the new symbol lacks.
    ///
    /// Always use this instead of assigning `symbol` directly, so no connection is
    /// left pointing past the end of the anchor list. Unknown ids are ignored.
    pub fn set_symbol(&mut self, id: ElementId, symbol: Symbol) {
        let Some(element) = self.elements.iter_mut().find(|element| element.id == id) else {
            return;
        };
        let anchor_count = symbol.anchors().len();
        element.symbol = symbol;

        // Drop a connection if one of its ends on this element is no longer a valid anchor
        self.remove_connections(|_, connection| {
            [connection.start, connection.end]
                .iter()
                .any(|end| end.element == id && end.anchor >= anchor_count)
        });
    }

    /// Removes the pipes for which `remove` returns `true`, given each pipe's index, then
    /// dissolves the junctions those pipes were attached to.
    fn remove_connections(&mut self, mut remove: impl FnMut(usize, &Connection) -> bool) {
        let mut index = 0;
        let mut touched = Vec::new();
        self.connections.retain(|connection| {
            let removed = remove(index, connection);
            index += 1;
            if removed {
                touched.extend([connection.start.element, connection.end.element]);
            }
            !removed
        });
        for element in touched {
            self.dissolve_junction(element);
        }
    }

    /// Cleans up junction `id` once fewer than three pipes meet there: with two pipes left they
    /// are merged into one passing through the junction's position, with none the junction is
    /// removed. A single pipe keeps the junction as its dead end, so removing one half of a
    /// split pipe never deletes the other. Anything that is not a junction is left alone.
    fn dissolve_junction(&mut self, id: ElementId) {
        let Some(center) = self
            .element(id)
            .filter(|element| element.symbol == Symbol::Junction)
            .map(|element| element.pos)
        else {
            return;
        };
        let attached: Vec<usize> = self
            .connections
            .iter()
            .enumerate()
            .filter(|(_, connection)| connection.start.element == id || connection.end.element == id)
            .map(|(index, _)| index)
            .collect();

        // Rejoin two halves into one pipe, keeping the junction's spot as a bend point, unless
        // the result would loop back to one element or duplicate a pipe
        let mut remove_junction = attached.is_empty();
        if let [first, second] = attached[..] {
            let incoming = self.connections[first].clone().ending_at(id);
            let outgoing = self.connections[second].clone().ending_at(id).reversed();
            let merged = Connection {
                start: incoming.start,
                end: outgoing.end,
                waypoints: [incoming.waypoints, vec![center], outgoing.waypoints].concat(),
            };
            if merged.start.element != merged.end.element && !self.has_connection(merged.start, merged.end) {
                self.connections.remove(second);
                self.connections.remove(first);
                self.connections.push(merged);
                remove_junction = true;
            }
        }
        if remove_junction {
            self.elements.retain(|element| element.id != id);
        }
    }

    /// Returns whether a pipe already joins anchors `a` and `b`, in either direction.
    fn has_connection(&self, a: AnchorRef, b: AnchorRef) -> bool {
        self.connections.iter().any(|connection| {
            (connection.start, connection.end) == (a, b) || (connection.start, connection.end) == (b, a)
        })
    }

    /// Connects two element anchors with a straight pipe.
    ///
    /// Returns `false`, leaving the diagram unchanged, when either end names a
    /// missing element or an anchor index the element's symbol does not have.
    pub fn connect(&mut self, start: AnchorRef, end: AnchorRef) -> bool {
        let valid = |anchor: AnchorRef| {
            self.element(anchor.element)
                .is_some_and(|element| anchor.anchor < element.symbol.anchors().len())
        };
        if !valid(start) || !valid(end) {
            return false;
        }
        self.connections.push(Connection {
            start,
            end,
            waypoints: Vec::new(),
        });
        true
    }

    /// Adds everything in `other` to the right of this diagram so nothing overlaps, giving its
    /// elements new ids and keeping its pipes, rotations and settings.
    fn append(&mut self, other: PidWidget) {
        let offset = match (paint::diagram_bounds(self), paint::diagram_bounds(&other)) {
            (Some(existing), Some(incoming)) => vec2(
                existing.max.x + APPEND_GAP - incoming.min.x,
                existing.center().y - incoming.center().y,
            ),
            _ => Vec2::ZERO,
        };

        // Copy the elements under fresh ids, then rewire the pipes to them
        let mut new_ids = HashMap::with_capacity(other.elements.len());
        for element in other.elements {
            let id = self.add_rotated_element(element.pos + offset, element.rotation, element.symbol);
            new_ids.insert(element.id, id);
        }
        for connection in other.connections {
            let (Some(&start), Some(&end)) = (
                new_ids.get(&connection.start.element),
                new_ids.get(&connection.end.element),
            ) else {
                continue;
            };
            self.connections.push(Connection {
                start: AnchorRef {
                    element: start,
                    anchor: connection.start.anchor,
                },
                end: AnchorRef {
                    element: end,
                    anchor: connection.end.anchor,
                },
                waypoints: connection.waypoints.iter().map(|&point| point + offset).collect(),
            });
        }
    }

    /// Returns the element with the given id, or `None` if it is not in the diagram.
    fn element(&self, id: ElementId) -> Option<&Element> {
        self.elements.iter().find(|element| element.id == id)
    }

    /// Returns a pipe's diagram-space points from its start anchor through its bend points to
    /// its end anchor.
    ///
    /// `None` means one of its ends no longer exists.
    fn pipe_path(&self, connection: &Connection) -> Option<impl Iterator<Item = Pos2>> {
        let start = self.anchor_pos(connection.start)?;
        let end = self.anchor_pos(connection.end)?;
        Some(
            std::iter::once(start)
                .chain(connection.waypoints.iter().copied())
                .chain(std::iter::once(end)),
        )
    }

    /// Returns the diagram-space position of a connection end.
    ///
    /// `None` means the element or its anchor no longer exists.
    fn anchor_pos(&self, anchor: AnchorRef) -> Option<Pos2> {
        let element = self.element(anchor.element)?;
        let local = *element.symbol.anchors().get(anchor.anchor)?;
        Some(element.to_diagram(local))
    }

    /// Builds the gallery example: a vessel feeding a motor valve and a manual valve,
    /// with a pressure transducer and its reading on top.
    fn example(valve_stream: StreamKey, pressure_stream: StreamKey) -> Self {
        let mut diagram = Self::default();

        // Place the components along a horizontal line at y = 10
        let vessel = diagram.add_element(pos2(5.0, 10.0), Symbol::Icon(IconKind::Vessel));
        let motor_valve = diagram.add_element(
            pos2(20.0, 9.0),
            Symbol::MotorValve {
                kind: MotorValveKind::TwoWay,
                stream: Some(valve_stream),
            },
        );
        let manual_valve = diagram.add_element(pos2(35.0, 10.0), Symbol::Icon(IconKind::ManualValve));
        let transducer = diagram.add_element(pos2(5.0, -6.0), Symbol::Icon(IconKind::PressureTransducer));
        diagram.add_element(
            pos2(16.0, -6.0),
            Symbol::ValueDisplay {
                stream: Some(pressure_stream),
                unit: "bar".to_owned(),
                size: vec2(10.0, 4.0),
                color: None,
                decimals: Some(1),
                thresholds: Thresholds::default(),
            },
        );
        diagram.add_element(
            pos2(5.0, 21.0),
            Symbol::Label {
                text: "Tank".to_owned(),
                size: vec2(8.0, 3.0),
            },
        );

        // Pipe the vessel's side outlet through both valves and its top into the transducer
        let at = |element, anchor| AnchorRef { element, anchor };
        diagram.connect(at(vessel, 1), at(motor_valve, 0));
        diagram.connect(at(motor_valve, 1), at(manual_valve, 0));
        diagram.connect(at(transducer, 0), at(vessel, 2));
        diagram
    }
}

/// Identifier of an element, unique within its diagram and never reused there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ElementId(u32);

/// One placed symbol of the diagram.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Element {
    /// Identifier pipes use to refer to this element.
    id: ElementId,
    /// Symbol center in diagram space, independent of the dashboard grid.
    pos: Pos2,
    /// Orientation of the symbol around its center.
    rotation: Rotation,
    /// What is drawn, with its own settings and anchors.
    symbol: Symbol,
}

impl Element {
    /// Converts a point in symbol space (origin at the unrotated top-left corner)
    /// to diagram space, applying the element's position and rotation.
    fn to_diagram(&self, local: Pos2) -> Pos2 {
        let from_center = local.to_vec2() - self.symbol.size() / 2.0;
        self.pos + self.rotation.apply(from_center)
    }

    /// Returns the rotated area covered by the element in diagram space.
    fn bounds(&self) -> Rect {
        Rect::from_center_size(self.pos, self.rotation.apply_to_size(self.symbol.size()))
    }
}

/// Element orientation in clockwise quarter turns, so rotated anchors stay exactly on the grid.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Rotation {
    /// Upright, as the artwork is drawn.
    #[default]
    Deg0,
    /// One quarter turn clockwise.
    Deg90,
    /// Upside down.
    Deg180,
    /// Three quarter turns clockwise, or one counter-clockwise.
    Deg270,
}

impl Rotation {
    /// Returns the orientation after one more quarter turn clockwise.
    pub fn clockwise(self) -> Self {
        match self {
            Self::Deg0 => Self::Deg90,
            Self::Deg90 => Self::Deg180,
            Self::Deg180 => Self::Deg270,
            Self::Deg270 => Self::Deg0,
        }
    }

    /// Returns the orientation after one more quarter turn counter-clockwise.
    pub fn counter_clockwise(self) -> Self {
        match self {
            Self::Deg0 => Self::Deg270,
            Self::Deg90 => Self::Deg0,
            Self::Deg180 => Self::Deg90,
            Self::Deg270 => Self::Deg180,
        }
    }

    /// Rotates a vector clockwise on screen, where y points down.
    fn apply(self, v: Vec2) -> Vec2 {
        match self {
            Self::Deg0 => v,
            Self::Deg90 => vec2(-v.y, v.x),
            Self::Deg180 => -v,
            Self::Deg270 => vec2(v.y, -v.x),
        }
    }

    /// Returns the width and height after rotation, swapped on quarter turns.
    fn apply_to_size(self, size: Vec2) -> Vec2 {
        match self {
            Self::Deg0 | Self::Deg180 => size,
            Self::Deg90 | Self::Deg270 => vec2(size.y, size.x),
        }
    }
}

/// Kind of element and its settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Symbol {
    /// Static artwork with no settings.
    Icon(IconKind),
    /// Valve colored by its live position.
    MotorValve {
        /// Number of ways, which sets the anchors and how the stream is read.
        kind: MotorValveKind,
        /// Integer stream holding the valve position, or `None` while unbound.
        stream: Option<StreamKey>,
    },
    /// Latest value of a stream, as text.
    ValueDisplay {
        /// Stream whose latest value is shown, or `None` while unbound.
        stream: Option<StreamKey>,
        /// Unit appended after the value, empty for none.
        unit: String,
        /// Box the text is fitted into, in diagram units.
        size: Vec2,
        /// Text color, or `None` for the theme's text color.
        #[serde(default)]
        color: Option<Color32>,
        /// Digits after the decimal point for floating-point values, or `None` for the
        /// app's adaptive formatting. Integer values are never padded.
        #[serde(default)]
        decimals: Option<u8>,
        /// Limits past which the value is shown in red and the widget is tagged.
        thresholds: Thresholds,
    },
    /// Fixed text.
    Label {
        /// Text shown, on a single line.
        text: String,
        /// Box the text is fitted into, in diagram units.
        size: Vec2,
    },
    /// Point where several pipes meet, with one anchor shared by all of them.
    Junction,
}

impl Symbol {
    /// Returns the unrotated size in diagram units, matching the v1 symbol artwork.
    pub fn size(&self) -> Vec2 {
        match self {
            Self::Icon(icon) => match icon {
                IconKind::Arrow => vec2(4.0, 4.0),
                IconKind::BurstDisk => vec2(4.0, 6.0),
                IconKind::CheckValve | IconKind::ManualValve => vec2(10.0, 5.0),
                IconKind::FlexibleConnection => vec2(10.0, 6.0),
                IconKind::PressureGauge | IconKind::PressureTransducer => vec2(7.0, 7.0),
                IconKind::PressureRegulator => vec2(10.0, 10.0),
                IconKind::QuickConnector => vec2(6.0, 5.0),
                IconKind::ReliefValve => vec2(6.0, 10.0),
                IconKind::Vessel => vec2(8.2, 15.2),
            },
            Self::MotorValve { .. } => vec2(10.0, 8.0),
            Self::ValueDisplay { size, .. } | Self::Label { size, .. } => *size,
            Self::Junction => vec2(1.0, 1.0),
        }
    }

    /// Returns the points where pipes attach, in symbol space (origin at the unrotated
    /// top-left corner). Connections refer to them by index.
    pub fn anchors(&self) -> Vec<Pos2> {
        match self {
            Self::Icon(icon) => match icon {
                IconKind::Arrow => vec![pos2(0.0, 2.0), pos2(4.0, 2.0)],
                IconKind::BurstDisk => vec![pos2(0.0, 3.0), pos2(4.0, 3.0)],
                IconKind::CheckValve | IconKind::ManualValve => vec![pos2(0.0, 2.5), pos2(10.0, 2.5)],
                IconKind::FlexibleConnection => vec![pos2(0.0, 3.0), pos2(10.0, 3.0)],
                IconKind::PressureGauge | IconKind::PressureTransducer => vec![pos2(3.5, 7.0)],
                IconKind::PressureRegulator => vec![pos2(0.0, 7.0), pos2(10.0, 7.0)],
                IconKind::QuickConnector => vec![pos2(0.0, 2.5), pos2(6.0, 2.5)],
                IconKind::ReliefValve => vec![pos2(3.0, 10.0)],
                IconKind::Vessel => vec![pos2(0.0, 7.6), pos2(8.2, 7.6), pos2(4.1, 0.0), pos2(4.1, 15.1)],
            },
            Self::MotorValve {
                kind: MotorValveKind::TwoWay,
                ..
            } => vec![pos2(0.0, 5.0), pos2(10.0, 5.0)],
            Self::MotorValve {
                kind: MotorValveKind::ThreeWay { .. },
                ..
            } => vec![pos2(0.0, 3.0), pos2(10.0, 3.0), pos2(5.0, 8.0)],
            Self::ValueDisplay { .. } | Self::Label { .. } => vec![],
            Self::Junction => vec![pos2(0.5, 0.5)],
        }
    }
}

/// Static symbols, ported from the v1 artwork.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum IconKind {
    /// Flow direction arrow.
    Arrow,
    /// Rupture disk.
    BurstDisk,
    /// One-way valve.
    CheckValve,
    /// Hose between two fittings.
    FlexibleConnection,
    /// Hand-operated valve.
    ManualValve,
    /// Analog pressure dial.
    PressureGauge,
    /// Pressure-reducing valve.
    PressureRegulator,
    /// Electronic pressure sensor.
    PressureTransducer,
    /// Quick-disconnect coupling.
    QuickConnector,
    /// Spring-loaded overpressure valve.
    ReliefValve,
    /// Tank.
    Vessel,
}

/// Number of ways of a motor valve.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MotorValveKind {
    /// Open or closed between two ports.
    TwoWay,
    /// Routes the bottom port to the left or the right outlet.
    ThreeWay {
        /// Swaps which outlet is active for each stream value.
        invert: bool,
    },
}

/// Live position of a motor valve, derived from its stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValveState {
    /// Two-way valve letting flow through.
    Open,
    /// Two-way valve blocking flow.
    Closed,
    /// Three-way valve routing to its left outlet.
    ActiveLeft,
    /// Three-way valve routing to its right outlet.
    ActiveRight,
    /// No stream, no data yet, or a value outside the expected range.
    Unknown,
}

impl MotorValveKind {
    /// Reads the latest valve position from the data store.
    ///
    /// Returns the position mapped from the stream value:
    /// - two-way: 0 is closed, 1 is open;
    /// - three-way: 0 is left, 1 is right, swapped when `invert` is set;
    /// - anything else, or no data: [`ValveState::Unknown`].
    pub fn state(&self, stream: Option<StreamKey>, data_store: &DataStore) -> ValveState {
        let Some((_, DataValue::I64(value))) = stream.and_then(|stream| data_store.latest(stream)) else {
            return ValveState::Unknown;
        };
        match (self, value) {
            (Self::TwoWay, 0) => ValveState::Closed,
            (Self::TwoWay, 1) => ValveState::Open,
            (Self::ThreeWay { invert }, 0 | 1) if (value == 1) != *invert => ValveState::ActiveRight,
            (Self::ThreeWay { .. }, 0 | 1) => ValveState::ActiveLeft,
            _ => ValveState::Unknown,
        }
    }
}

/// Returns the text shown by a value display: the latest value, rounded to `decimals` if set,
/// followed by `unit`.
///
/// The returned tuple contains the display text and the value it was formatted from.
/// Returns `Err` with "No stream" or "No data" when there is nothing to show.
fn value_text(
    stream: Option<StreamKey>,
    unit: &str,
    decimals: Option<u8>,
    data_store: &DataStore,
) -> Result<(String, DataValue), &'static str> {
    let stream = stream.ok_or("No stream")?;
    let (_, value) = data_store.latest(stream).ok_or("No data")?;
    let text = match decimals {
        Some(decimals) => format!("{value:.*}", usize::from(decimals)),
        None => value.to_string(),
    };
    if unit.is_empty() {
        Ok((text, value))
    } else {
        Ok((format!("{text} {unit}"), value))
    }
}

/// Pipe between two element anchors.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Connection {
    /// Anchor the pipe starts at.
    start: AnchorRef,
    /// Anchor the pipe ends at.
    end: AnchorRef,
    /// Bend points in diagram space, from start to end.
    waypoints: Vec<Pos2>,
}

impl Connection {
    /// Returns the same pipe running the other way.
    fn reversed(mut self) -> Self {
        std::mem::swap(&mut self.start, &mut self.end);
        self.waypoints.reverse();
        self
    }

    /// Returns the pipe oriented so it ends on `element`, which must be one of its ends.
    fn ending_at(self, element: ElementId) -> Self {
        if self.end.element == element {
            self
        } else {
            self.reversed()
        }
    }
}

/// One anchor of one element, where a pipe attaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnchorRef {
    /// Element the anchor belongs to.
    element: ElementId,
    /// Index into the symbol's anchor list.
    anchor: usize,
}
