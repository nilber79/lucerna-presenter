//! Finds sources on the network, and tells others about ours.

use std::{
    collections::{BTreeMap, HashMap},
    net::{IpAddr, SocketAddr},
    sync::Mutex,
    time::Duration,
};

use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};

use crate::lock;

const KIND: &str = "_omt._tcp.local.";

/// A name on the network has no more letters than this.
const LONGEST: usize = 63;

/// Starts once and runs until the program ends.
static NETWORK: Mutex<Option<ServiceDaemon>> = Mutex::new(None);

/// What was found: the name on the network, what people see, and where.
type Found = BTreeMap<String, (String, Vec<SocketAddr>)>;

static FOUND: Mutex<Option<Found>> = Mutex::new(None);

fn network() -> Option<ServiceDaemon> {
    let mut network = lock(&NETWORK);
    if network.is_none() {
        *network = ServiceDaemon::new()
            .map_err(|error| eprintln!("could not look for others on the network: {error}"))
            .ok();
    }
    network.clone()
}

/// Our name for a source: the computer and, in parentheses, what it shows.
pub fn full_name(name: &str) -> String {
    named(&gethostname::gethostname().to_string_lossy(), name)
}

fn named(computer: &str, name: &str) -> String {
    // A dot ends a name on the network.
    let computer = computer.to_uppercase().replace('.', "-");
    let name = name.replace('.', " ");
    // Some computers have names that leave no room for the source's.
    let computer = cut(&computer, LONGEST - 3 - name.len().min(LONGEST / 2));
    let name = cut(&name, LONGEST - 3 - computer.len());
    format!("{computer} ({})", name.trim())
}

/// As much of `text` as fits in `room` bytes.
fn cut(text: &str, room: usize) -> &str {
    let mut end = text.len().min(room);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// A source of ours that others are told about until this is dropped.
pub struct Told(Option<String>);

impl Told {
    /// Tells the network that the source with this name is at this port.
    pub fn new(full_name: &str, port: u16) -> Self {
        let host = gethostname::gethostname().to_string_lossy().into_owned();
        let host = host.split('.').next().unwrap_or("lucerna").to_owned();
        let told = network().and_then(|network| {
            let none = HashMap::<String, String>::new();
            let host = format!("{host}.local.");
            let service = ServiceInfo::new(KIND, full_name, &host, (), port, none)
                .map_err(|error| eprintln!("OMT can’t use the name {full_name}: {error}"))
                .ok()?
                .enable_addr_auto();
            let name = service.get_fullname().to_owned();
            network
                .register(service)
                .map_err(|error| eprintln!("could not tell others about {full_name}: {error}"))
                .ok()?;
            Some(name)
        });
        Self(told)
    }
}

impl Drop for Told {
    fn drop(&mut self) {
        if let (Some(name), Some(network)) = (self.0.take(), network()) {
            network.unregister(&name).ok();
        }
    }
}

/// Starts looking, if nothing does yet. Says whether it just started.
fn look() -> bool {
    let mut found = lock(&FOUND);
    if found.is_some() {
        return false;
    }
    let Some(events) = network().and_then(|network| network.browse(KIND).ok()) else {
        return false;
    };
    *found = Some(Found::new());
    drop(found);
    std::thread::Builder::new()
        .name("omt-look".into())
        .spawn(move || {
            while let Ok(event) = events.recv() {
                let mut found = lock(&FOUND);
                let found = found.get_or_insert_default();
                match event {
                    ServiceEvent::ServiceResolved(source) => {
                        let name = source.get_fullname().to_owned();
                        let seen = seen_name(&name);
                        let port = source.get_port();
                        let mut places: Vec<_> = source
                            .get_addresses()
                            .iter()
                            .map(|a| SocketAddr::new(a.to_ip_addr(), port))
                            .filter(|a| !is_only_here(a.ip()))
                            .collect();
                        // Simple addresses first.
                        places.sort_by_key(|a| (a.is_ipv6(), !a.ip().is_loopback(), *a));
                        found.insert(name, (seen, places));
                    }
                    ServiceEvent::ServiceRemoved(_, name) => {
                        found.remove(&name);
                    }
                    _ => {}
                }
            }
        })
        .is_ok()
}

/// Addresses that also need to know which network card, which this doesn't
/// keep.
fn is_only_here(address: IpAddr) -> bool {
    matches!(address, IpAddr::V6(address) if address.is_unicast_link_local())
}

/// What people see of a name on the network.
fn seen_name(name: &str) -> String {
    let name = name
        .strip_suffix(KIND)
        .map_or(name, |name| name.trim_end_matches('.'));
    // Marks before special letters.
    let mut seen = String::new();
    let mut letters = name.chars();
    while let Some(letter) = letters.next() {
        seen.push(if letter == '\\' {
            letters.next().unwrap_or(letter)
        } else {
            letter
        });
    }
    seen
}

/// The names of the sources on the network. Takes up to a second and a half
/// the first time, because computers answer one after another.
pub fn sources() -> Vec<String> {
    if look() {
        std::thread::sleep(Duration::from_millis(1500));
    }
    let found = lock(&FOUND);
    let mut names: Vec<_> = found
        .iter()
        .flat_map(|found| found.values())
        .map(|(seen, _)| seen.clone())
        .collect();
    names.sort();
    names.dedup();
    names
}

/// Where a source is, as far as is known by now.
pub fn places(name: &str) -> Vec<SocketAddr> {
    look();
    let found = lock(&FOUND);
    found
        .iter()
        .flat_map(|found| found.values())
        .filter(|(seen, _)| seen == name)
        .flat_map(|(_, places)| places.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_fit() {
        let name = full_name("Audience");
        assert!(name.ends_with(" (Audience)"), "{name}");
        let name = full_name(&"\u{e9}".repeat(60));
        assert!(name.len() <= LONGEST && name.ends_with("\u{e9})"), "{name}");
        let name = named(&"mac-".repeat(30), "Audience");
        assert!(
            name.len() <= LONGEST && name.ends_with(" (Audience)"),
            "{name}"
        );
        assert_eq!(named("pc.local", "Stage"), "PC-LOCAL (Stage)");
    }

    #[test]
    fn names_lose_their_marks() {
        assert_eq!(seen_name("PC (OBS)._omt._tcp.local."), "PC (OBS)");
        assert_eq!(seen_name("PC (v1\\.2)._omt._tcp.local."), "PC (v1.2)");
    }
}
