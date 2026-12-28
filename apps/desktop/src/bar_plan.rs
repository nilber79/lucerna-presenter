//! What the top bar shows in a window that is too narrow for all of it. The
//! tabs, the search, the lock and the clock always stay.

/// The least and the most width of the run-of-show switcher.
const SWITCHER: (f32, f32) = (150.0, 236.0);

/// An icon button.
const BUTTON: f32 = 34.0;

/// What is around the parts of the bar: its padding, the logo and the room
/// before the tabs.
const FRAME: f32 = 32.0 + 28.0 + 12.0;

/// How wide the parts are that depend on words; 0 for what isn't there.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Parts {
    /// The words of the tabs, and how many tabs there are.
    pub tabs: (f32, usize),
    /// "Update screens" with its icon. Room for it is always kept when it
    /// comes to the tabs, so that they don't move when it turns up.
    pub button: f32,
    /// Whether it is there now.
    pub waits: bool,
    pub state: f32,
    pub profile: f32,
    pub pills: f32,
    /// The button in place of the pills.
    pub few: f32,
    pub clock: f32,
    /// Icon buttons that are always there, and whether the one for all
    /// outputs could be too: it is also in the list of the outputs.
    pub icons: usize,
    pub all_outputs: bool,
    /// Whether there are profiles, and one that limits is in use.
    pub profiles: bool,
    pub limited: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Plan {
    pub switcher: f32,
    /// Between the parts, and left and right of a tab's name.
    pub gap: f32,
    pub tab_pad: f32,
    /// Whether "Update screens" says so, or is only an icon.
    pub button_named: bool,
    pub all_outputs: bool,
    pub profile_named: bool,
    pub state: bool,
    pub pills: bool,
}

/// Brings something more into the bar.
type More = fn(&mut Plan);

impl Plan {
    fn least(switcher: f32, gap: f32, tab_pad: f32) -> Self {
        Plan {
            switcher,
            gap,
            tab_pad,
            button_named: true,
            all_outputs: false,
            profile_named: false,
            state: false,
            pills: false,
        }
    }

    fn needs(&self, p: &Parts, waits: bool) -> f32 {
        let (words, tabs) = p.tabs;
        let mut parts = vec![
            self.switcher,
            words + tabs as f32 * self.tab_pad * 2.0 + tabs.saturating_sub(1) as f32 * 4.0,
            // What pushes the rest to the right.
            0.0,
            if self.pills { p.pills } else { p.few },
            p.clock,
        ];
        parts.extend(vec![BUTTON; p.icons]);
        if waits {
            parts.push(if self.button_named { p.button } else { BUTTON });
        }
        if self.state {
            parts.push(p.state);
        }
        if p.profiles {
            parts.push(BUTTON + if self.profile_named { p.profile } else { 0.0 });
        }
        if self.all_outputs {
            parts.push(BUTTON);
        }
        FRAME + parts.iter().sum::<f32>() + parts.len() as f32 * self.gap
    }

    pub fn for_width(width: f32, p: &Parts) -> Self {
        let mut plan = [
            Plan::least(SWITCHER.0, 12.0, 12.0),
            Plan::least(SWITCHER.0, 8.0, 8.0),
        ]
        .into_iter()
        .find(|plan| plan.needs(p, true) <= width)
        .unwrap_or(Plan {
            button_named: false,
            ..Plan::least(110.0, 5.0, 5.0)
        });
        // The name of the run of show can take what is left.
        let left = (width - plan.needs(p, true)).max(0.0);
        plan.switcher = (plan.switcher + left).min(SWITCHER.1).floor();
        // The rest comes in where there is room, what matters most first.
        let more: [(bool, More); 5] = [
            (p.profiles && p.limited, |plan| plan.profile_named = true),
            (p.all_outputs, |plan| plan.all_outputs = true),
            (p.state > 0.0, |plan| plan.state = true),
            (p.pills > 0.0, |plan| plan.pills = true),
            (p.profiles, |plan| plan.profile_named = true),
        ];
        for (there, add) in more {
            let mut with = plan;
            add(&mut with);
            if there && with.needs(p, p.waits) <= width {
                plan = with;
            }
        }
        plan
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts() -> Parts {
        Parts {
            tabs: (290.0, 6),
            button: 150.0,
            waits: false,
            state: 45.0,
            profile: 90.0,
            pills: 330.0,
            few: 95.0,
            clock: 42.0,
            icons: 4,
            all_outputs: true,
            profiles: true,
            limited: false,
        }
    }

    #[test]
    fn everything_stays_inside_at_every_width() {
        for waits in [false, true] {
            for limited in [false, true] {
                let p = Parts {
                    waits,
                    limited,
                    ..parts()
                };
                for width in (960..2600).step_by(3) {
                    let plan = Plan::for_width(width as f32, &p);
                    assert!(
                        plan.needs(&p, waits) <= width as f32,
                        "{width} {waits} {limited}: {plan:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_wide_window_shows_all_of_it() {
        let plan = Plan::for_width(1920.0, &parts());
        assert!(plan.pills && plan.state && plan.all_outputs && plan.profile_named);
    }

    #[test]
    fn the_tabs_stay_where_they_are_when_the_button_turns_up() {
        for width in (960..2600).step_by(7) {
            let without = Plan::for_width(width as f32, &parts());
            let with = Plan::for_width(
                width as f32,
                &Parts {
                    waits: true,
                    ..parts()
                },
            );
            assert_eq!(
                (without.switcher, without.gap, without.tab_pad),
                (with.switcher, with.gap, with.tab_pad)
            );
        }
    }
}
