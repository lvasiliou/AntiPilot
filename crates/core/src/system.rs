//! The things Windows can do that have no shortcut worth remembering, or none at all.

use crate::config::SystemAction;
use crate::hotkey::Hotkey;
use crate::{input, launch, log};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator, eCapture, eCommunications};
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK, VK_VOLUME_MUTE};

const VK_D: u16 = 0x44;

/// Mutes the microphone calls use, or unmutes it. Returns whether it is muted now.
fn toggle_microphone() -> windows::core::Result<bool> {
    unsafe {
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let microphone = enumerator.GetDefaultAudioEndpoint(eCapture, eCommunications)?;
        let volume: IAudioEndpointVolume = microphone.Activate(CLSCTX_ALL, None)?;
        let muted = !volume.GetMute()?.as_bool();
        volume.SetMute(muted, std::ptr::null())?;
        Ok(muted)
    }
}

fn mute_microphone() -> Result<(), String> {
    let initialised = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.is_ok();
    let outcome = toggle_microphone();
    if initialised {
        unsafe { CoUninitialize() };
    }

    match outcome {
        Ok(muted) => {
            log::write(if muted { "Microphone muted." } else { "Microphone unmuted." });
            // Nothing on screen changes when a microphone is muted, so say which way it went.
            launch::app(&["--say", if muted { "mic-muted" } else { "mic-on" }]);
            Ok(())
        }
        Err(error) => Err(format!("Could not reach the microphone: {}", error.message())),
    }
}

/// Carries out a system action. `Err` is what went wrong, in words fit to show the user.
pub fn perform(action: SystemAction) -> Result<(), String> {
    match action {
        SystemAction::PlayPause => input::send_hotkey(&Hotkey::key(VK_MEDIA_PLAY_PAUSE.0)),
        SystemAction::NextTrack => input::send_hotkey(&Hotkey::key(VK_MEDIA_NEXT_TRACK.0)),
        SystemAction::PreviousTrack => input::send_hotkey(&Hotkey::key(VK_MEDIA_PREV_TRACK.0)),
        SystemAction::MuteSound => input::send_hotkey(&Hotkey::key(VK_VOLUME_MUTE.0)),
        SystemAction::MuteMicrophone => return mute_microphone(),
        SystemAction::Lock => {
            input::release_stuck_modifiers();
            return unsafe { LockWorkStation() }.map_err(|error| format!("Could not lock the PC: {}", error.message()));
        }
        SystemAction::Screenshot => {
            input::release_stuck_modifiers();
            if !launch::open("ms-screenclip:") {
                return Err("Could not start the Snipping Tool.".to_owned());
            }
        }
        SystemAction::ShowDesktop => input::send_hotkey(&Hotkey { virtual_key: VK_D, windows: true, ..Hotkey::default() }),
    }

    Ok(())
}
