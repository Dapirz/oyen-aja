//! The audio output: what its pop-up calls it, and when losing it pauses the
//! music.

/// Windows' endpoint form factors for headphones and headsets.
const HEADPHONES: u32 = 3;
const HEADSET: u32 = 5;

/// Whether what plays through this output is heard by one person only, so it
/// mustn't carry on through the speakers when it goes. A Bluetooth output
/// counts whatever it calls itself: many earbuds say they are speakers.
pub fn is_headphones(form_factor: u32, bluetooth: bool) -> bool {
    bluetooth || matches!(form_factor, HEADPHONES | HEADSET)
}

/// Pause the music when the default output changes: only when headphones
/// *went away*. One still there was picked away from by hand.
pub fn unplug_pauses(enabled: bool, was_headphones: bool, still_active: bool, playing: bool) -> bool {
    enabled && was_headphones && !still_active && playing
}

/// The output's name for its pop-up. `desc` is what Windows calls the
/// endpoint ("Speakers", "Headset"), `device` the hardware behind it. A
/// Bluetooth or USB device is known by its own name ("WH-1000XM4"); a sound
/// chip's isn't worth showing.
pub fn output_name(desc: &str, device: &str, own_device: bool) -> String {
    let desc = desc.trim();
    let mut device = device.trim();
    for tail in [" Hands-Free AG Audio", " Hands-Free", " Stereo"] {
        device = device.strip_suffix(tail).unwrap_or(device);
    }
    let name = match (own_device && !device.is_empty(), desc.is_empty()) {
        (true, _) => device,
        (false, false) => desc,
        (false, true) => device,
    };
    if name.is_empty() { "Audio output".into() } else { name.into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_headphones_that_went_away_pause_a_playing_song() {
        assert!(unplug_pauses(true, true, false, true));
        // Switched off, speakers, another device picked by hand, nothing playing.
        assert!(!unplug_pauses(false, true, false, true));
        assert!(!unplug_pauses(true, false, false, true));
        assert!(!unplug_pauses(true, true, true, true));
        assert!(!unplug_pauses(true, true, false, false));
    }

    #[test]
    fn headphones_headsets_and_bluetooth_count() {
        assert!(is_headphones(3, false) && is_headphones(5, false));
        assert!(is_headphones(1, true));
        assert!(!is_headphones(1, false));
    }

    #[test]
    fn a_device_of_its_own_is_named_and_a_sound_chip_is_not() {
        assert_eq!(output_name("Speakers", "Realtek(R) Audio", false), "Speakers");
        assert_eq!(output_name("Headphones", "WH-1000XM4 Stereo", true), "WH-1000XM4");
        assert_eq!(output_name("Headset", "Buds Hands-Free AG Audio", true), "Buds");
        assert_eq!(output_name("Headset", "", true), "Headset");
        assert_eq!(output_name("", "", false), "Audio output");
    }
}
