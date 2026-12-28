//! Sends outputs over the network with OMT, the open alternative to NDI.

use anyhow::{Result, ensure};
use lucerna_omt::Sender;
pub use lucerna_omt::is_supported;

use crate::feed::{Format, Picture, Receiver};

struct Source {
    sender: Sender,
    format: Format,
}

/// Puts an output on the network.
pub fn sender(format: &Format) -> Result<Box<dyn Receiver>> {
    Ok(Box::new(Source {
        sender: Sender::new(&format.name)?,
        format: format.clone(),
    }))
}

impl Receiver for Source {
    fn send(&mut self, picture: &Picture) -> Result<()> {
        let went = self.sender.send(&lucerna_omt::Picture {
            bytes: &picture.bytes,
            size: self.format.size,
            is_rgba: picture.is_rgba,
            has_alpha: self.format.clear,
            rate: self.format.rate,
        });
        ensure!(went, "OMT can\u{2019}t send pictures of this size");
        Ok(())
    }

    fn watchers(&mut self) -> u32 {
        self.sender.watchers()
    }
}
