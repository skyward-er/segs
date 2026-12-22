use std::time::Instant;

use ahash::HashMap;

use crate::dataflow::{Command, CommandId, CommandSequence, CommandStatus, DataStream, DataValue, StreamKey};

/// Central data store that holds all processed data streams, raw messages, and command sequences.
///
/// Data adapters will update this store with new data points as they are processed.
/// UI will read from this store to display information to the user.
pub struct DataStore {
    /// Origin of the clock that every sample timestamp is measured from.
    pub(super) clock_origin: Instant,
    /// Store-clock time of the most recent frame received from any source.
    pub(super) last_received: Option<f64>,
    /// Processed data streams.
    pub(super) streams: HashMap<StreamKey, DataStream>,
    /// Commands sequences, either pending response or completed.
    pub(super) commands: Vec<CommandSequence>,
    /// Next stable command identifier.
    next_command_id: u64,
    /// The index of the first sequence to be sent in the commands vector.
    next_outgoing_index: u64,
}

impl Default for DataStore {
    /// Creates an empty store whose sample clock starts now.
    fn default() -> Self {
        Self {
            clock_origin: Instant::now(),
            last_received: None,
            streams: HashMap::default(),
            commands: Vec::new(),
            next_command_id: 0,
            next_outgoing_index: 0,
        }
    }
}

impl DataStore {
    pub fn new() -> Self {
        Default::default()
    }

    /// Returns the current time on the store's sample clock.
    ///
    /// The value is in seconds and is directly comparable with sample timestamps,
    /// which adapters record from this same clock so they stay monotonic across
    /// adapter changes.
    pub fn now(&self) -> f64 {
        self.clock_origin.elapsed().as_secs_f64()
    }

    /// Returns the store-clock time in seconds of the most recent frame from any source.
    ///
    /// Returns `None` when no adapter has delivered a frame into this store yet.
    pub fn last_received(&self) -> Option<f64> {
        self.last_received
    }

    /// Returns the complete stream associated with `key`.
    pub fn stream(&self, key: StreamKey) -> Option<&DataStream> {
        self.streams.get(&key)
    }

    /// Returns the most recent sample in the stream associated with `key`.
    ///
    /// The returned tuple contains the store-clock timestamp in seconds
    /// followed by the sample value. `None` means the stream is absent or has
    /// no samples.
    pub fn latest(&self, key: StreamKey) -> Option<(f64, DataValue)> {
        self.stream(key).and_then(DataStream::last)
    }

    /// Returns the command sequence with the given datastore-issued identifier.
    pub fn command_sequence(&self, id: CommandId) -> &CommandSequence {
        let sequence = &self.commands[id.0 as usize];
        debug_assert_eq!(sequence.id, id);
        sequence
    }

    /// Returns a mutable reference to the command sequence with the given datastore-issued identifier.
    pub(super) fn command_sequence_mut(&mut self, id: CommandId) -> &mut CommandSequence {
        let sequence = &mut self.commands[id.0 as usize];
        debug_assert_eq!(sequence.id, id);
        sequence
    }

    /// Enqueues the given command for transmission.
    pub fn enqueue_command(&mut self, command: Command) -> CommandId {
        let id = CommandId(self.next_command_id);

        self.commands.push(CommandSequence {
            id,
            status: CommandStatus::Pending,
            request: command,
            responses: Vec::new(),
        });
        self.next_command_id += 1;

        id
    }

    /// Returns the next outgoing command to be sent.
    pub(super) fn next_outgoing_command_if(
        &mut self,
        predicate: impl FnOnce(&CommandSequence) -> bool,
    ) -> Option<&mut CommandSequence> {
        if self.next_outgoing_index >= self.commands.len() as u64 {
            return None;
        }

        let sequence = &mut self.commands[self.next_outgoing_index as usize];
        if !predicate(sequence) {
            return None;
        }

        self.next_outgoing_index += 1;
        Some(sequence)
    }
}
