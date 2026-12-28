//! Sends outputs to a Blackmagic Design card or box.

use anyhow::Result;
use lucerna_media::decklink::{DeckLink, Signal};

use crate::feed::{Format, Picture, Receiver};

/// Blackmagic's page with Desktop Video, the software its cards need.
pub const SOFTWARE: &str = "https://www.blackmagicdesign.com/support/family/capture-and-playback";

struct Card {
    name: String,
    signal: Signal,
    key: bool,
    /// Started with the first picture.
    running: Option<DeckLink>,
}

/// Gets a card ready.
pub fn card(name: &str, signal: Signal, format: &Format) -> Result<Box<dyn Receiver>> {
    Ok(Box::new(Card {
        name: name.to_string(),
        signal,
        key: format.clear,
        running: None,
    }))
}

impl Receiver for Card {
    fn send(&mut self, picture: &Picture) -> Result<()> {
        let card = match &mut self.running {
            Some(card) => card,
            None => self.running.insert(DeckLink::open(
                &self.name,
                self.signal,
                self.key,
                picture.is_rgba,
            )?),
        };
        Ok(card.send(&picture.bytes)?)
    }

    fn watchers(&mut self) -> u32 {
        1
    }

    fn repeats(&self) -> bool {
        true
    }
}
