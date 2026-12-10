// SPDX-License-Identifier: GPL-3.0-only
//! Integer tags stored in guest Class mirrors.

use super::super::{
    MIDP_CANVAS, MIDP_COMMAND, MIDP_COMMAND_LISTENER, MIDP_CONNECTION,
    MIDP_CONNECTION_NOT_FOUND_EXCEPTION, MIDP_CONNECTOR, MIDP_CONTENT_CONNECTION,
    MIDP_CONTROLLABLE, MIDP_DISPLAY, MIDP_DISPLAYABLE, MIDP_FONT, MIDP_FORM, MIDP_GAME_CANVAS,
    MIDP_GRAPHICS, MIDP_HTTP_CONNECTION, MIDP_HTTP_CONNECTION_IMPL, MIDP_HTTP_INPUT_STREAM,
    MIDP_IMAGE, MIDP_INPUT_CONNECTION, MIDP_INVALID_RECORD_ID_EXCEPTION, MIDP_ITEM,
    MIDP_ITEM_STATE_LISTENER, MIDP_MEDIA_CONTROL, MIDP_MEDIA_EXCEPTION, MIDP_MEDIA_MANAGER,
    MIDP_MIDLET, MIDP_MIDLET_STATE_CHANGE_EXCEPTION, MIDP_OUTPUT_CONNECTION, MIDP_PCM_PLAYER,
    MIDP_PLAYER, MIDP_PLAYER_LISTENER, MIDP_RECORD_STORE, MIDP_RECORD_STORE_EXCEPTION,
    MIDP_RECORD_STORE_FULL_EXCEPTION, MIDP_RECORD_STORE_NOT_FOUND_EXCEPTION,
    MIDP_RECORD_STORE_NOT_OPEN_EXCEPTION, MIDP_SCREEN, MIDP_STREAM_CONNECTION, MIDP_VOLUME_CONTROL,
};
use super::{ClassEnvironment, ClassId};

pub(in crate::execution) fn class_tag(class: ClassId) -> u16 {
    match class {
        MIDP_RECORD_STORE => 34,
        MIDP_RECORD_STORE_EXCEPTION => 35,
        MIDP_RECORD_STORE_NOT_FOUND_EXCEPTION => 36,
        MIDP_RECORD_STORE_NOT_OPEN_EXCEPTION => 37,
        MIDP_RECORD_STORE_FULL_EXCEPTION => 38,
        MIDP_INVALID_RECORD_ID_EXCEPTION => 39,
        MIDP_MIDLET => 7,
        MIDP_MIDLET_STATE_CHANGE_EXCEPTION => 8,
        MIDP_IMAGE => 15,
        MIDP_GRAPHICS => 16,
        MIDP_FONT => 81,
        MIDP_DISPLAY => 20,
        MIDP_DISPLAYABLE => 21,
        MIDP_CANVAS => 22,
        MIDP_GAME_CANVAS => 40,
        MIDP_FORM => 41,
        MIDP_SCREEN => 62,
        MIDP_ITEM => 63,
        MIDP_ITEM_STATE_LISTENER => 64,
        MIDP_MEDIA_MANAGER => 69,
        MIDP_PLAYER => 70,
        MIDP_PCM_PLAYER => 71,
        MIDP_PLAYER_LISTENER => 72,
        MIDP_MEDIA_EXCEPTION => 73,
        MIDP_CONTROLLABLE => 74,
        MIDP_MEDIA_CONTROL => 75,
        MIDP_VOLUME_CONTROL => 76,
        MIDP_CONNECTION => 101,
        MIDP_INPUT_CONNECTION => 102,
        MIDP_OUTPUT_CONNECTION => 103,
        MIDP_STREAM_CONNECTION => 104,
        MIDP_CONTENT_CONNECTION => 105,
        MIDP_HTTP_CONNECTION => 106,
        MIDP_HTTP_CONNECTION_IMPL => 107,
        MIDP_CONNECTOR => 108,
        MIDP_HTTP_INPUT_STREAM => 110,
        MIDP_CONNECTION_NOT_FOUND_EXCEPTION => 112,
        MIDP_COMMAND => 29,
        MIDP_COMMAND_LISTENER => 30,
        ClassId::User(index @ 0..=63) => 0x0100 + index,
        ClassId::TypedArray(index @ 0..=255) => 0x0200 + index,
        ClassId::User(index) => 0x1000 + index,
        ClassId::TypedArray(index) => 0x2000 + index,
        ClassId::Object => 1,
        ClassId::Runnable => 61,
        ClassId::Throwable => 2,
        ClassId::Exception => 3,
        ClassId::RuntimeException => 4,
        ClassId::NullPointerException => 5,
        ClassId::IllegalMonitorStateException => 6,
        ClassId::Thread => 31,
        ClassId::IllegalThreadStateException => 32,
        ClassId::InterruptedException => 33,
        ClassId::IntArray => 9,
        ClassId::ByteArray => 10,
        ClassId::BooleanArray => 44,
        ClassId::CharArray => 24,
        ClassId::ShortArray => 77,
        ClassId::LongArray => 78,
        ClassId::FloatArray => 79,
        ClassId::DoubleArray => 80,
        ClassId::ObjectArray => 28,
        ClassId::String => 25,
        ClassId::OutputStream => 26,
        ClassId::StandardOutputSink => 27,
        ClassId::IndexOutOfBoundsException => 11,
        ClassId::ArrayIndexOutOfBoundsException => 12,
        ClassId::NegativeArraySizeException => 13,
        ClassId::ArrayStoreException => 14,
        ClassId::StringIndexOutOfBoundsException => 82,
        ClassId::Error => 83,
        ClassId::NoClassDefFoundError => 84,
        ClassId::IllegalArgumentException => 17,
        ClassId::IllegalStateException => 18,
        ClassId::ArithmeticException => 19,
        ClassId::ClassCastException => 23,
        ClassId::NumberFormatException => 48,
        ClassId::IoException => 50,
        ClassId::EofException => 51,
        ClassId::InputStream => 52,
        ClassId::PackageInputStream => 96,
        ClassId::UtfDataFormatException => 56,
        ClassId::Class => 59,
        ClassId::ClassNotFoundException => 60,
        ClassId::InstantiationException => 85,
        ClassId::IllegalAccessException => 86,
        ClassId::Math => 87,
        ClassId::BoxedLong => 88,
        ClassId::BoxedInteger => 89,
        ClassId::BoxedByte => 119,
        ClassId::System => 91,
        ClassId::Enumeration => 93,
        ClassId::NoSuchElementException => 94,
        ClassId::Reader => 95,
        ClassId::Reference => 99,
        ClassId::WeakReference => 100,
        ClassId::Writer => 98,
        ClassId::SecurityException => 111,
    }
}

pub(super) fn class_from_tag(tag: usize, environment: &ClassEnvironment) -> Option<ClassId> {
    match tag {
        1 => Some(ClassId::Object),
        2 => Some(ClassId::Throwable),
        3 => Some(ClassId::Exception),
        4 => Some(ClassId::RuntimeException),
        5 => Some(ClassId::NullPointerException),
        6 => Some(ClassId::IllegalMonitorStateException),
        31 => Some(ClassId::Thread),
        32 => Some(ClassId::IllegalThreadStateException),
        33 => Some(ClassId::InterruptedException),
        34..=39 => {
            let id = match tag {
                34 => MIDP_RECORD_STORE,
                35 => MIDP_RECORD_STORE_EXCEPTION,
                36 => MIDP_RECORD_STORE_NOT_FOUND_EXCEPTION,
                37 => MIDP_RECORD_STORE_NOT_OPEN_EXCEPTION,
                38 => MIDP_RECORD_STORE_FULL_EXCEPTION,
                39 => MIDP_INVALID_RECORD_ID_EXCEPTION,
                _ => unreachable!(),
            };
            environment.class(id).map(|_| id)
        }
        7 => environment.class(MIDP_MIDLET).map(|_| MIDP_MIDLET),
        8 => environment
            .class(MIDP_MIDLET_STATE_CHANGE_EXCEPTION)
            .map(|_| MIDP_MIDLET_STATE_CHANGE_EXCEPTION),
        9 => Some(ClassId::IntArray),
        10 => Some(ClassId::ByteArray),
        44 => Some(ClassId::BooleanArray),
        24 => Some(ClassId::CharArray),
        77 => Some(ClassId::ShortArray),
        78 => Some(ClassId::LongArray),
        79 => Some(ClassId::FloatArray),
        80 => Some(ClassId::DoubleArray),
        28 => Some(ClassId::ObjectArray),
        25 => Some(ClassId::String),
        26 | 27 => {
            let id = if tag == 26 {
                ClassId::OutputStream
            } else {
                ClassId::StandardOutputSink
            };
            environment.class(id).map(|_| id)
        }
        11 => Some(ClassId::IndexOutOfBoundsException),
        12 => Some(ClassId::ArrayIndexOutOfBoundsException),
        13 => Some(ClassId::NegativeArraySizeException),
        14 => Some(ClassId::ArrayStoreException),
        15 => Some(MIDP_IMAGE),
        16 => Some(MIDP_GRAPHICS),
        81 => Some(MIDP_FONT),
        82 => Some(ClassId::StringIndexOutOfBoundsException),
        83 => Some(ClassId::Error),
        84 => Some(ClassId::NoClassDefFoundError),
        17 => Some(ClassId::IllegalArgumentException),
        18 => Some(ClassId::IllegalStateException),
        19 => Some(ClassId::ArithmeticException),
        48 => environment
            .class(ClassId::NumberFormatException)
            .map(|_| ClassId::NumberFormatException),
        88 | 89 => {
            let class = if tag == 88 {
                ClassId::BoxedLong
            } else {
                ClassId::BoxedInteger
            };
            environment.class(class).map(|_| class)
        }
        119 => environment
            .class(ClassId::BoxedByte)
            .map(|_| ClassId::BoxedByte),
        91 => environment.class(ClassId::System).map(|_| ClassId::System),
        98 => environment.class(ClassId::Writer).map(|_| ClassId::Writer),
        101..=108 | 110..=112 => {
            let class = match tag {
                101 => MIDP_CONNECTION,
                102 => MIDP_INPUT_CONNECTION,
                103 => MIDP_OUTPUT_CONNECTION,
                104 => MIDP_STREAM_CONNECTION,
                105 => MIDP_CONTENT_CONNECTION,
                106 => MIDP_HTTP_CONNECTION,
                107 => MIDP_HTTP_CONNECTION_IMPL,
                108 => MIDP_CONNECTOR,
                110 => MIDP_HTTP_INPUT_STREAM,
                111 => ClassId::SecurityException,
                112 => MIDP_CONNECTION_NOT_FOUND_EXCEPTION,
                _ => unreachable!(),
            };
            environment.class(class).map(|_| class)
        }
        96 => environment
            .class(ClassId::PackageInputStream)
            .map(|_| ClassId::PackageInputStream),
        93 | 94 => {
            let class = if tag == 93 {
                ClassId::Enumeration
            } else {
                ClassId::NoSuchElementException
            };
            environment.class(class).map(|_| class)
        }
        50..=52 | 56 => {
            let class = match tag {
                50 => ClassId::IoException,
                51 => ClassId::EofException,
                52 => ClassId::InputStream,
                _ => ClassId::UtfDataFormatException,
            };
            environment.class(class).map(|_| class)
        }
        23 => Some(ClassId::ClassCastException),
        20 => Some(MIDP_DISPLAY),
        21 => Some(MIDP_DISPLAYABLE),
        22 => Some(MIDP_CANVAS),
        40 => environment
            .class(MIDP_GAME_CANVAS)
            .map(|_| MIDP_GAME_CANVAS),
        41 => environment.class(MIDP_FORM).map(|_| MIDP_FORM),
        29 => environment.class(MIDP_COMMAND).map(|_| MIDP_COMMAND),
        30 | 59..=64 | 69..=76 | 85..=87 => {
            let id = match tag {
                30 => MIDP_COMMAND_LISTENER,
                59 => ClassId::Class,
                60 => ClassId::ClassNotFoundException,
                61 => ClassId::Runnable,
                62 => MIDP_SCREEN,
                63 => MIDP_ITEM,
                64 => MIDP_ITEM_STATE_LISTENER,
                69 => MIDP_MEDIA_MANAGER,
                70 => MIDP_PLAYER,
                71 => MIDP_PCM_PLAYER,
                72 => MIDP_PLAYER_LISTENER,
                73 => MIDP_MEDIA_EXCEPTION,
                74 => MIDP_CONTROLLABLE,
                75 => MIDP_MEDIA_CONTROL,
                76 => MIDP_VOLUME_CONTROL,
                85 => ClassId::InstantiationException,
                86 => ClassId::IllegalAccessException,
                _ => ClassId::Math,
            };
            environment.class(id).map(|_| id)
        }
        0x0100..=0x013f | 0x1040..=0x17ff => {
            let base = if tag < 0x1000 { 0x0100 } else { 0x1000 };
            let id = ClassId::User((tag - base) as u16);
            environment.class(id).map(|_| id)
        }
        0x0200..=0x02ff | 0x2100..=0x2fff => {
            let base = if tag < 0x2000 { 0x0200 } else { 0x2000 };
            let id = ClassId::TypedArray((tag - base) as u16);
            environment.class(id).map(|_| id)
        }
        _ => None,
    }
}
