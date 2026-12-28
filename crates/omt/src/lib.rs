//! Pictures over the network with Open Media Transport (OMT), the open
//! alternative to NDI: <https://github.com/openmediatransport>.
//!
//! The codec is OMT's own (`vendor/libvmx`). The network part is written
//! from OMT's description of its protocol. Where OMT's library does
//! something else than that says, this does what the library does.

pub mod codec;
mod discovery;
mod protocol;
mod receive;
mod send;

pub use codec::is_supported;
pub use discovery::sources;
pub use receive::{Frame, Pixels, Receiver};
pub use send::{Picture, Sender};

use std::sync::{Mutex, MutexGuard, PoisonError};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
