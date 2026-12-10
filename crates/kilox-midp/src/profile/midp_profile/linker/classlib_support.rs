// SPDX-License-Identifier: GPL-3.0-only

#[allow(unused_imports)]
use crate::profile::extensions::*;
pub(super) fn companion_class(name: &[u8]) -> Option<&'static [u8]> {
    match name {
        b"javax/microedition/media/control/ToneControl" => {
            Some(b"javax/microedition/media/control/KiloxToneControl")
        }
        b"javax/microedition/media/control/RateControl" => {
            Some(b"javax/microedition/media/control/KiloxRateControl")
        }
        b"javax/microedition/media/control/TempoControl" => {
            Some(b"javax/microedition/media/control/KiloxTempoControl")
        }
        b"javax/microedition/media/control/PitchControl" => {
            Some(b"javax/microedition/media/control/KiloxPitchControl")
        }
        b"javax/microedition/media/control/MIDIControl" => {
            Some(b"javax/microedition/media/control/KiloxMidiControl")
        }
        b"javax/microedition/media/control/StopTimeControl" => {
            Some(b"javax/microedition/media/control/KiloxStopTimeControl")
        }
        b"javax/microedition/media/control/MetaDataControl" => {
            Some(b"javax/microedition/media/control/KiloxMetaDataControl")
        }
        b"javax/microedition/media/TimeBase" => Some(b"javax/microedition/media/KiloxTimeBase"),
        b"javax/microedition/media/protocol/DataSource" => {
            Some(b"javax/microedition/media/protocol/KiloxDataSourceHelper")
        }
        b"javax/microedition/rms/RecordStore" => Some(b"javax/microedition/rms/RecordStoreEvents"),
        b"javax/microedition/rms/RecordEnumeration" => {
            Some(b"javax/microedition/rms/RecordEnumerationImpl")
        }
        _ => None,
    }
}

pub(super) fn method_support_class(name: &[u8], descriptor: &[u8]) -> Option<&'static [u8]> {
    (name == b"append" && descriptor == b"(Ljavax/microedition/lcdui/Image;)I")
        .then_some(b"javax/microedition/lcdui/ImageItem")
}
