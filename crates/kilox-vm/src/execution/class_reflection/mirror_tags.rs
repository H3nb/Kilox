// SPDX-License-Identifier: GPL-3.0-only
//! Integer tags stored in guest Class mirrors.

use super::{ClassEnvironment, ClassId};

pub(in crate::execution) fn class_tag(class: ClassId) -> u16 {
    match class {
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
        ClassId::RecordStore => 34,
        ClassId::RecordStoreException => 35,
        ClassId::RecordStoreNotFoundException => 36,
        ClassId::RecordStoreNotOpenException => 37,
        ClassId::RecordStoreFullException => 38,
        ClassId::InvalidRecordIdException => 39,
        ClassId::Midlet => 7,
        ClassId::MidletStateChangeException => 8,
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
        ClassId::ByteArrayOutputStream => 27,
        ClassId::IndexOutOfBoundsException => 11,
        ClassId::ArrayIndexOutOfBoundsException => 12,
        ClassId::NegativeArraySizeException => 13,
        ClassId::ArrayStoreException => 14,
        ClassId::Image => 15,
        ClassId::Graphics => 16,
        ClassId::Font => 81,
        ClassId::StringIndexOutOfBoundsException => 82,
        ClassId::Error => 83,
        ClassId::NoClassDefFoundError => 84,
        ClassId::IllegalArgumentException => 17,
        ClassId::IllegalStateException => 18,
        ClassId::ArithmeticException => 19,
        ClassId::ClassCastException => 23,
        ClassId::NumberFormatException => 48,
        ClassId::Display => 20,
        ClassId::Displayable => 21,
        ClassId::Canvas => 22,
        ClassId::GameCanvas => 40,
        ClassId::Form => 41,
        ClassId::StringItem => 42,
        ClassId::TextField => 43,
        ClassId::ChoiceGroup => 45,
        ClassId::Alert => 46,
        ClassId::AlertType => 47,
        ClassId::StringBuffer => 49,
        ClassId::IoException => 50,
        ClassId::EofException => 51,
        ClassId::InputStream => 52,
        ClassId::ByteArrayInputStream => 53,
        ClassId::PackageInputStream => 96,
        ClassId::DataInputStream => 54,
        ClassId::DataInput => 55,
        ClassId::UtfDataFormatException => 56,
        ClassId::DataOutputStream => 57,
        ClassId::DataOutput => 58,
        ClassId::Class => 59,
        ClassId::ClassNotFoundException => 60,
        ClassId::Screen => 62,
        ClassId::Item => 63,
        ClassId::ItemStateListener => 64,
        ClassId::Choice => 65,
        ClassId::Timer => 66,
        ClassId::TimerTask => 67,
        ClassId::List => 68,
        ClassId::MediaManager => 69,
        ClassId::Player => 70,
        ClassId::PcmPlayer => 71,
        ClassId::PlayerListener => 72,
        ClassId::MediaException => 73,
        ClassId::Controllable => 74,
        ClassId::MediaControl => 75,
        ClassId::VolumeControl => 76,
        ClassId::InstantiationException => 85,
        ClassId::IllegalAccessException => 86,
        ClassId::Math => 87,
        ClassId::BoxedLong => 88,
        ClassId::BoxedInteger => 89,
        ClassId::BoxedByte => 119,
        ClassId::PrintStream => 90,
        ClassId::System => 91,
        ClassId::Enumeration => 93,
        ClassId::NoSuchElementException => 94,
        ClassId::Reader => 95,
        ClassId::InputStreamReader => 97,
        ClassId::Reference => 99,
        ClassId::WeakReference => 100,
        ClassId::RecordEnumeration => 120,
        ClassId::RecordEnumerationImpl => 121,
        ClassId::RecordFilter => 122,
        ClassId::RecordComparator => 123,
        ClassId::Writer => 98,
        ClassId::Connection => 101,
        ClassId::InputConnection => 102,
        ClassId::OutputConnection => 103,
        ClassId::StreamConnection => 104,
        ClassId::ContentConnection => 105,
        ClassId::HttpConnection => 106,
        ClassId::HttpConnectionImpl => 107,
        ClassId::Connector => 108,
        ClassId::HttpInputStream => 110,
        ClassId::SecurityException => 111,
        ClassId::ConnectionNotFoundException => 112,
        ClassId::Command => 29,
        ClassId::CommandListener => 30,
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
                34 => ClassId::RecordStore,
                35 => ClassId::RecordStoreException,
                36 => ClassId::RecordStoreNotFoundException,
                37 => ClassId::RecordStoreNotOpenException,
                38 => ClassId::RecordStoreFullException,
                39 => ClassId::InvalidRecordIdException,
                _ => unreachable!(),
            };
            environment.class(id).map(|_| id)
        }
        7 => environment.class(ClassId::Midlet).map(|_| ClassId::Midlet),
        8 => environment
            .class(ClassId::MidletStateChangeException)
            .map(|_| ClassId::MidletStateChangeException),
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
                ClassId::ByteArrayOutputStream
            };
            environment.class(id).map(|_| id)
        }
        11 => Some(ClassId::IndexOutOfBoundsException),
        12 => Some(ClassId::ArrayIndexOutOfBoundsException),
        13 => Some(ClassId::NegativeArraySizeException),
        14 => Some(ClassId::ArrayStoreException),
        15 => Some(ClassId::Image),
        16 => Some(ClassId::Graphics),
        81 => Some(ClassId::Font),
        82 => Some(ClassId::StringIndexOutOfBoundsException),
        83 => Some(ClassId::Error),
        84 => Some(ClassId::NoClassDefFoundError),
        17 => Some(ClassId::IllegalArgumentException),
        18 => Some(ClassId::IllegalStateException),
        19 => Some(ClassId::ArithmeticException),
        48 => environment
            .class(ClassId::NumberFormatException)
            .map(|_| ClassId::NumberFormatException),
        49 => environment
            .class(ClassId::StringBuffer)
            .map(|_| ClassId::StringBuffer),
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
        90 | 91 => {
            let class = if tag == 90 {
                ClassId::PrintStream
            } else {
                ClassId::System
            };
            environment.class(class).map(|_| class)
        }
        95 => environment.class(ClassId::Reader).map(|_| ClassId::Reader),
        97 => environment
            .class(ClassId::InputStreamReader)
            .map(|_| ClassId::InputStreamReader),
        99 => environment
            .class(ClassId::Reference)
            .map(|_| ClassId::Reference),
        100 => environment
            .class(ClassId::WeakReference)
            .map(|_| ClassId::WeakReference),
        120..=123 => {
            let id = match tag {
                120 => ClassId::RecordEnumeration,
                121 => ClassId::RecordEnumerationImpl,
                122 => ClassId::RecordFilter,
                123 => ClassId::RecordComparator,
                _ => unreachable!(),
            };
            environment.class(id).map(|_| id)
        }
        98 => environment.class(ClassId::Writer).map(|_| ClassId::Writer),
        101..=108 | 110..=112 => {
            let class = match tag {
                101 => ClassId::Connection,
                102 => ClassId::InputConnection,
                103 => ClassId::OutputConnection,
                104 => ClassId::StreamConnection,
                105 => ClassId::ContentConnection,
                106 => ClassId::HttpConnection,
                107 => ClassId::HttpConnectionImpl,
                108 => ClassId::Connector,
                110 => ClassId::HttpInputStream,
                111 => ClassId::SecurityException,
                112 => ClassId::ConnectionNotFoundException,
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
        50..=58 => {
            let class = match tag {
                50 => ClassId::IoException,
                51 => ClassId::EofException,
                52 => ClassId::InputStream,
                53 => ClassId::ByteArrayInputStream,
                54 => ClassId::DataInputStream,
                55 => ClassId::DataInput,
                56 => ClassId::UtfDataFormatException,
                57 => ClassId::DataOutputStream,
                _ => ClassId::DataOutput,
            };
            environment.class(class).map(|_| class)
        }
        23 => Some(ClassId::ClassCastException),
        20 => Some(ClassId::Display),
        21 => Some(ClassId::Displayable),
        22 => Some(ClassId::Canvas),
        40 => environment
            .class(ClassId::GameCanvas)
            .map(|_| ClassId::GameCanvas),
        41..=43 | 45..=47 => {
            let class = match tag {
                41 => ClassId::Form,
                42 => ClassId::StringItem,
                43 => ClassId::TextField,
                45 => ClassId::ChoiceGroup,
                46 => ClassId::Alert,
                _ => ClassId::AlertType,
            };
            environment.class(class).map(|_| class)
        }
        29 => environment
            .class(ClassId::Command)
            .map(|_| ClassId::Command),
        30 | 59..=76 | 85..=87 => {
            let id = match tag {
                30 => ClassId::CommandListener,
                59 => ClassId::Class,
                60 => ClassId::ClassNotFoundException,
                61 => ClassId::Runnable,
                62 => ClassId::Screen,
                63 => ClassId::Item,
                64 => ClassId::ItemStateListener,
                65 => ClassId::Choice,
                66 => ClassId::Timer,
                67 => ClassId::TimerTask,
                68 => ClassId::List,
                69 => ClassId::MediaManager,
                70 => ClassId::Player,
                71 => ClassId::PcmPlayer,
                72 => ClassId::PlayerListener,
                73 => ClassId::MediaException,
                74 => ClassId::Controllable,
                75 => ClassId::MediaControl,
                76 => ClassId::VolumeControl,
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
