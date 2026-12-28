//! The steps of actions, calendar events and slides, as the files keep them.

use lucerna_core::Step;

use crate::settings::StepSetting;

/// A step as the files keep it.
pub fn to_step_setting(s: &Step) -> StepSetting {
    let step = |kind: &str, a: u64, b: u64, text: &str| StepSetting {
        kind: kind.into(),
        a,
        b,
        text: text.into(),
        value: String::new(),
    };
    match s {
        Step::ShowSlide { item, slide } => step("show_slide", *item as u64, *slide as u64, ""),
        Step::ShowRow { row, slide } => step("show_row", 0, *slide as u64, row),
        Step::OpenShow(path) => step("open_show", 0, 0, path),
        Step::StartShow(path) => step("start_show", 0, 0, path),
        Step::ShowPresentation(path) => step("show_presentation", 0, 0, path),
        Step::ShowPassage(reference) => step("show_passage", 0, 0, reference),
        Step::Previous => step("previous", 0, 0, ""),
        Step::PlayBackground(path) => step("play_background", 0, 0, path),
        Step::PlayPlaylist(id) => step("play_playlist", u64::from(*id), 0, ""),
        Step::PauseBackground => step("pause_background", 0, 0, ""),
        Step::PlaySound(path) => step("play_sound", 0, 0, path),
        Step::PauseMusic => step("pause_music", 0, 0, ""),
        Step::NextSong => step("next_song", 0, 0, ""),
        Step::StopMusic => step("stop_music", 0, 0, ""),
        // Kept from 0 up: 0 is -60 dB.
        Step::SetFader(strip, db) => step("set_fader", (*db + 60).max(0) as u64, 0, strip),
        Step::Mute(strip, on) => step("mute", u64::from(*on), 0, strip),
        Step::PauseTimer(id) => step("pause_timer", u64::from(*id), 0, ""),
        Step::ResetTimer(id) => step("reset_timer", u64::from(*id), 0, ""),
        Step::ShowMessage(id) => step("show_message", u64::from(*id), 0, ""),
        Step::HideMessages => step("hide_messages", 0, 0, ""),
        Step::OverlayOn(id, on) => step("overlay_on", u64::from(*id), u64::from(*on), ""),
        Step::HideOverlays => step("hide_overlays", 0, 0, ""),
        Step::OutputOn(id, on) => step("output_on", u64::from(*id), u64::from(*on), ""),
        Step::SetLayout(id, layout) => step("set_layout", u64::from(*id), 0, layout),
        Step::UseLook(id) => step("use_look", u64::from(*id), 0, ""),
        Step::SendCommand(id) => step("send_command", u64::from(*id), 0, ""),
        Step::TvOn(id, on) => step("tv_on", u64::from(*id), u64::from(*on), ""),
        Step::TvInput(id, hdmi) => step("tv_input", u64::from(*id), u64::from(*hdmi), ""),
        Step::Lights(id) => step("lights", u64::from(*id), 0, ""),
        Step::Poll(id) => step("poll", u64::from(*id), 0, ""),
        Step::RunAction(id) => step("run_action", u64::from(*id), 0, ""),
        Step::Next => step("next", 0, 0, ""),
        Step::ClearSlide => step("clear_slide", 0, 0, ""),
        Step::ClearBackground => step("clear_background", 0, 0, ""),
        Step::ClearAll => step("clear_all", 0, 0, ""),
        Step::Black(on) => step("black", u64::from(*on), 0, ""),
        Step::StartLoop(folder) => step("start_loop", 0, 0, folder),
        Step::StopLoop => step("stop_loop", 0, 0, ""),
        Step::Captions(on) => step("captions", u64::from(*on), 0, ""),
        Step::Metronome(on) => step("metronome", u64::from(*on), 0, ""),
        Step::StartTimer(id) => step("start_timer", u64::from(*id), 0, ""),
        Step::TimerOnScreen(id, on) => step("timer_on_screen", u64::from(*id), u64::from(*on), ""),
        Step::SetVariable(name, value) => StepSetting {
            value: value.clone(),
            ..step("set_variable", 0, 0, name)
        },
        Step::Wait(seconds) => step("wait", u64::from(*seconds), 0, ""),
        Step::WaitForGo => step("wait_for_go", 0, 0, ""),
    }
}

/// `None` for a step a newer version added.
pub fn to_step(s: &StepSetting) -> Option<Step> {
    Some(match s.kind.as_str() {
        "show_slide" => Step::ShowSlide {
            item: s.a as usize,
            slide: s.b as usize,
        },
        "show_row" => Step::ShowRow {
            row: s.text.clone(),
            slide: s.b as usize,
        },
        "open_show" => Step::OpenShow(s.text.clone()),
        "start_show" => Step::StartShow(s.text.clone()),
        "show_passage" => Step::ShowPassage(s.text.clone()),
        "show_presentation" => Step::ShowPresentation(s.text.clone()),
        "previous" => Step::Previous,
        "play_background" => Step::PlayBackground(s.text.clone()),
        "play_playlist" => Step::PlayPlaylist(s.a as u32),
        "pause_background" => Step::PauseBackground,
        "play_sound" => Step::PlaySound(s.text.clone()),
        "pause_music" => Step::PauseMusic,
        "next_song" => Step::NextSong,
        "stop_music" => Step::StopMusic,
        "set_fader" => Step::SetFader(s.text.clone(), (s.a as i32).min(70) - 60),
        "mute" => Step::Mute(s.text.clone(), s.a != 0),
        "pause_timer" => Step::PauseTimer(s.a as u32),
        "reset_timer" => Step::ResetTimer(s.a as u32),
        "show_message" => Step::ShowMessage(s.a as u32),
        "hide_messages" => Step::HideMessages,
        "overlay_on" => Step::OverlayOn(s.a as u32, s.b != 0),
        "hide_overlays" => Step::HideOverlays,
        "output_on" => Step::OutputOn(s.a as u32, s.b != 0),
        "send_command" => Step::SendCommand(s.a as u32),
        "tv_on" => Step::TvOn(s.a as u32, s.b != 0),
        "tv_input" => Step::TvInput(s.a as u32, s.b as u8),
        "set_layout" => Step::SetLayout(s.a as u32, s.text.clone()),
        "use_look" => Step::UseLook(s.a as u32),
        "lights" => Step::Lights(s.a as u32),
        "poll" => Step::Poll(s.a as u32),
        "run_action" => Step::RunAction(s.a as u32),
        "next" => Step::Next,
        "clear_slide" => Step::ClearSlide,
        "clear_background" => Step::ClearBackground,
        "clear_all" => Step::ClearAll,
        "black" => Step::Black(s.a != 0),
        "start_loop" => Step::StartLoop(s.text.clone()),
        "stop_loop" => Step::StopLoop,
        "captions" => Step::Captions(s.a != 0),
        "metronome" => Step::Metronome(s.a != 0),
        "start_timer" => Step::StartTimer(s.a as u32),
        "timer_on_screen" => Step::TimerOnScreen(s.a as u32, s.b != 0),
        "set_variable" => Step::SetVariable(s.text.clone(), s.value.clone()),
        "wait" => Step::Wait(s.a as u32),
        "wait_for_go" => Step::WaitForGo,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_layout_step_keeps_its_output_and_layout() {
        let step = Step::SetLayout(3, "custom:Announcements".into());
        assert_eq!(to_step(&to_step_setting(&step)), Some(step));
    }
}
