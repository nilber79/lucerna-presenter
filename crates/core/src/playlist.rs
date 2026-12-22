//! A media loop: files from a folder played one after another on the
//! background layer, in order or shuffled, starting over at the end. Used
//! before a service and for lobby screens. Videos play to their end;
//! images stay up for a set time. The app does the timing and playing;
//! this keeps the order.

/// The order a loop plays its files in.
#[derive(Debug, Clone, PartialEq)]
pub struct Playlist {
    files: Vec<String>,
    order: Vec<usize>,
    position: usize,
    shuffle: bool,
    repeat: bool,
    seed: u64,
}

impl Playlist {
    /// A loop over `files`. `seed` varies the shuffle; any number works.
    pub fn new(files: Vec<String>, shuffle: bool, seed: u64) -> Self {
        let mut playlist = Playlist {
            order: (0..files.len()).collect(),
            files,
            position: 0,
            shuffle,
            repeat: true,
            seed: seed | 1,
        };
        if shuffle {
            playlist.shuffle_order(None);
        }
        playlist
    }

    /// Sets whether it starts over after the last file.
    pub fn set_repeat(&mut self, repeat: bool) {
        self.repeat = repeat;
    }

    /// Whether it starts over after the last file.
    pub fn repeats(&self) -> bool {
        self.repeat
    }

    /// Moves to the file before, or stays at the first.
    pub fn back(&mut self) -> Option<&str> {
        self.position = self.position.saturating_sub(1);
        self.current()
    }

    /// The file after this one, if the round has one.
    pub fn upcoming(&self) -> Option<&str> {
        self.order
            .get(self.position + 1)
            .map(|&i| self.files[i].as_str())
    }

    /// How many files it plays.
    pub fn len(&self) -> usize {
        self.files.len()
    }

    /// Whether it has no files.
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// Whether it plays in a shuffled order.
    pub fn shuffled(&self) -> bool {
        self.shuffle
    }

    /// Where it is, counted from 0, in this round.
    pub fn position(&self) -> usize {
        self.position
    }

    /// The file playing now.
    pub fn current(&self) -> Option<&str> {
        self.order
            .get(self.position)
            .map(|&i| self.files[i].as_str())
    }

    /// Moves to the next file, starting a new round after the last one (a
    /// new shuffle that doesn't start with the file just played), and
    /// returns it. Without repeat, there is nothing after the last file.
    pub fn advance(&mut self) -> Option<&str> {
        if self.files.is_empty() {
            return None;
        }
        if !self.repeat && self.position + 1 >= self.order.len() {
            return None;
        }
        self.position += 1;
        if self.position >= self.order.len() {
            self.position = 0;
            if self.shuffle {
                let last = self.order.last().copied();
                self.shuffle_order(last);
            }
        }
        self.current()
    }

    /// Turns shuffle on or off. The file playing now stays; the rest of the
    /// round follows the new order.
    pub fn set_shuffle(&mut self, shuffle: bool) {
        if shuffle == self.shuffle {
            return;
        }
        self.shuffle = shuffle;
        let now = self.order.get(self.position).copied();
        if shuffle {
            self.shuffle_order(None);
            if let Some(now) = now
                && let Some(at) = self.order.iter().position(|&i| i == now)
            {
                self.order.swap(0, at);
            }
            self.position = 0;
        } else {
            self.order = (0..self.files.len()).collect();
            self.position = now.unwrap_or(0);
        }
    }

    /// A small random-number step (xorshift): enough to vary a playlist,
    /// with no dependency.
    fn next_random(&mut self) -> u64 {
        let mut x = self.seed;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.seed = x;
        x
    }

    /// Shuffles the order; `avoid_first` keeps that file from playing first
    /// when there is a choice, so a file never plays twice in a row.
    fn shuffle_order(&mut self, avoid_first: Option<usize>) {
        for i in (1..self.order.len()).rev() {
            let j = (self.next_random() % (i as u64 + 1)) as usize;
            self.order.swap(i, j);
        }
        if self.order.len() > 1 && self.order.first().copied() == avoid_first {
            let j = 1 + (self.next_random() % (self.order.len() as u64 - 1)) as usize;
            self.order.swap(0, j);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("f{i}")).collect()
    }

    #[test]
    fn in_order_it_plays_each_file_and_starts_over() {
        let mut p = Playlist::new(files(3), false, 1);
        assert_eq!(p.current(), Some("f0"));
        assert_eq!(p.advance(), Some("f1"));
        assert_eq!(p.advance(), Some("f2"));
        assert_eq!(p.advance(), Some("f0"));
    }

    #[test]
    fn shuffled_rounds_play_every_file_once_and_never_repeat_at_the_seam() {
        let mut p = Playlist::new(files(5), true, 42);
        let mut last = p.current().unwrap().to_string();
        for _round in 0..20 {
            let mut seen = vec![last.clone()];
            for _ in 1..5 {
                let next = p.advance().unwrap().to_string();
                assert_ne!(next, last);
                seen.push(next.clone());
                last = next;
            }
            seen.sort();
            assert_eq!(seen, files(5));
            let first = p.advance().unwrap().to_string();
            assert_ne!(first, last, "same file twice in a row");
            last = first;
        }
    }

    #[test]
    fn switching_shuffle_keeps_the_current_file() {
        let mut p = Playlist::new(files(6), false, 7);
        p.advance();
        p.advance();
        assert_eq!(p.current(), Some("f2"));
        p.set_shuffle(true);
        assert_eq!(p.current(), Some("f2"));
        p.set_shuffle(false);
        assert_eq!(p.current(), Some("f2"));
        assert_eq!(p.advance(), Some("f3"));
    }

    #[test]
    fn empty_and_single_file_loops() {
        let mut empty = Playlist::new(Vec::new(), true, 3);
        assert_eq!(empty.current(), None);
        assert_eq!(empty.advance(), None);
        let mut one = Playlist::new(files(1), true, 3);
        assert_eq!(one.advance(), Some("f0"));
    }

    #[test]
    fn without_repeat_it_stops_at_the_end() {
        let mut list = Playlist::new(files(2), false, 1);
        list.set_repeat(false);
        assert_eq!(list.upcoming(), Some("f1"));
        assert_eq!(list.advance(), Some("f1"));
        assert_eq!(list.advance(), None);
        assert_eq!(list.current(), Some("f1"));
        assert_eq!(list.back(), Some("f0"));
        assert_eq!(list.back(), Some("f0"));
    }
}
