//! Shared incremental handling for model reasoning prefixes.
use super::LlmError;
/// Strips zero or more leading `<think>...</think>` blocks (and any whitespace between/after them)
/// from a streaming buffer.
///
/// Returns `Ok(true)` once `pending` is ready to advance past leading thinking blocks,
/// `Ok(false)` when more streamed bytes are needed before deciding, or
/// `Err(LlmError::InvalidResponse)` if the stream finishes with an unclosed `<think>` tag.
pub fn strip_leading_think_blocks(
    pending: &mut String,
    skipping_ws: &mut bool,
    finished: bool,
) -> Result<bool, LlmError> {
    loop {
        if *skipping_ws {
            let start = pending.len() - pending.trim_start().len();
            pending.drain(..start);
            if pending.is_empty() && !finished {
                return Ok(false);
            }
            *skipping_ws = false;
        }
        let trimmed = pending.trim_start();
        if trimmed.starts_with("<think>") {
            if let Some(end) = pending.find("</think>") {
                pending.drain(..end + "</think>".len());
                *skipping_ws = true;
            } else if finished {
                return Err(LlmError::InvalidResponse);
            } else {
                return Ok(false);
            }
        } else if "<think>".starts_with(trimmed) && !finished {
            return Ok(false);
        } else {
            return Ok(true);
        }
    }
}

pub(crate) struct ThinkStripper {
    pending: String,
    skipping_ws: bool,
    done_prefix: bool,
    output_chars: usize,
}

impl ThinkStripper {
    pub(crate) fn new() -> Self {
        Self {
            pending: String::new(),
            skipping_ws: false,
            done_prefix: false,
            output_chars: 0,
        }
    }

    pub(crate) fn push(&mut self, chunk: &str) -> Result<String, LlmError> {
        self.pending.push_str(chunk);
        self.drain(false)
    }

    pub(crate) fn finish(&mut self) -> Result<String, LlmError> {
        self.drain(true)
    }

    fn drain(&mut self, finished: bool) -> Result<String, LlmError> {
        if !self.done_prefix {
            if !strip_leading_think_blocks(&mut self.pending, &mut self.skipping_ws, finished)? {
                return Ok(String::new());
            }
            self.done_prefix = true;
        }
        let emitted = std::mem::take(&mut self.pending);
        self.output_chars += emitted.chars().count();
        if self.output_chars > 20_000 {
            return Err(LlmError::InvalidResponse);
        }
        Ok(emitted)
    }
}
