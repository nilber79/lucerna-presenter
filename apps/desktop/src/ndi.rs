//! Sends outputs over the network with NDI.
//!
//! NDI® is a registered trademark of Vizrt NDI AB.

use anyhow::Result;
pub use lucerna_media::ndi::is_there;
use lucerna_media::ndi::{self, Sender};

use crate::feed::{Format, Picture, Receiver};

/// About NDI; its terms ask for this link wherever it can be chosen.
pub const PAGE: &str = "https://ndi.video";

/// Where the installer is.
pub const INSTALLER: &str = if cfg!(windows) {
    "http://ndi.link/NDIRedistV6"
} else if cfg!(target_os = "macos") {
    "http://ndi.link/NDIRedistV6Apple"
} else {
    PAGE
};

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
        self.sender.send(&ndi::Picture {
            bytes: &picture.bytes,
            size: self.format.size,
            is_rgba: picture.is_rgba,
            has_alpha: self.format.clear,
            rate: self.format.rate,
        });
        Ok(())
    }

    fn watchers(&mut self) -> u32 {
        self.sender.watchers()
    }
}
