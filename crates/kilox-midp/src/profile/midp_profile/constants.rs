// SPDX-License-Identifier: GPL-3.0-only
//! Public `static final int` constants defined by MIDP 2.0/2.1 (JSR-118) built-in classes.
//!
//! Standard `javac` usually inlines compile-time constants, but obfuscators,
//! non-inlining compilers, and subclass field lookups can emit `getstatic`
//! references against these built-in owners at runtime.

pub(crate) fn integer_constant(owner: &[u8], name: &[u8], descriptor: &[u8]) -> Option<i32> {
    if descriptor != b"I" {
        return None;
    }
    match owner {
        b"javax/microedition/lcdui/Display" => display_constant(name),
        b"javax/microedition/lcdui/Canvas" => canvas_constant(name),
        b"javax/microedition/lcdui/game/GameCanvas" => game_canvas_constant(name),
        b"javax/microedition/lcdui/Graphics" => graphics_constant(name),
        b"javax/microedition/lcdui/Item" => item_constant(name),
        b"javax/microedition/lcdui/Command" => command_constant(name),
        b"javax/microedition/rms/RecordStore" => record_store_constant(name),
        b"javax/microedition/io/Connector" => connector_constant(name),
        b"javax/microedition/io/HttpConnection" => http_connection_constant(name),
        _ => None,
    }
}

fn display_constant(name: &[u8]) -> Option<i32> {
    Some(match name {
        b"LIST_ELEMENT" => 1,
        b"CHOICE_GROUP_ELEMENT" => 2,
        b"ALERT" => 3,
        b"COLOR_BACKGROUND" => 0,
        b"COLOR_FOREGROUND" => 1,
        b"COLOR_HIGHLIGHTED_BACKGROUND" => 2,
        b"COLOR_HIGHLIGHTED_FOREGROUND" => 3,
        b"COLOR_BORDER" => 4,
        b"COLOR_HIGHLIGHTED_BORDER" => 5,
        _ => return None,
    })
}

fn canvas_constant(name: &[u8]) -> Option<i32> {
    Some(match name {
        b"UP" => 1,
        b"DOWN" => 6,
        b"LEFT" => 2,
        b"RIGHT" => 5,
        b"FIRE" => 8,
        b"GAME_A" => 9,
        b"GAME_B" => 10,
        b"GAME_C" => 11,
        b"GAME_D" => 12,
        b"KEY_NUM0" => 48,
        b"KEY_NUM1" => 49,
        b"KEY_NUM2" => 50,
        b"KEY_NUM3" => 51,
        b"KEY_NUM4" => 52,
        b"KEY_NUM5" => 53,
        b"KEY_NUM6" => 54,
        b"KEY_NUM7" => 55,
        b"KEY_NUM8" => 56,
        b"KEY_NUM9" => 57,
        b"KEY_STAR" => 42,
        b"KEY_POUND" => 35,
        _ => return None,
    })
}

fn game_canvas_constant(name: &[u8]) -> Option<i32> {
    Some(match name {
        b"UP_PRESSED" => 1 << 1,
        b"DOWN_PRESSED" => 1 << 6,
        b"LEFT_PRESSED" => 1 << 2,
        b"RIGHT_PRESSED" => 1 << 5,
        b"FIRE_PRESSED" => 1 << 8,
        b"GAME_A_PRESSED" => 1 << 9,
        b"GAME_B_PRESSED" => 1 << 10,
        b"GAME_C_PRESSED" => 1 << 11,
        b"GAME_D_PRESSED" => 1 << 12,
        _ => return None,
    })
}

fn graphics_constant(name: &[u8]) -> Option<i32> {
    Some(match name {
        b"HCENTER" => 1,
        b"VCENTER" => 2,
        b"LEFT" => 4,
        b"RIGHT" => 8,
        b"TOP" => 16,
        b"BOTTOM" => 32,
        b"BASELINE" => 64,
        b"SOLID" => 0,
        b"DOTTED" => 1,
        _ => return None,
    })
}

fn item_constant(name: &[u8]) -> Option<i32> {
    Some(match name {
        b"LAYOUT_DEFAULT" => 0,
        b"LAYOUT_LEFT" => 1,
        b"LAYOUT_RIGHT" => 2,
        b"LAYOUT_CENTER" => 3,
        b"LAYOUT_TOP" => 0x10,
        b"LAYOUT_BOTTOM" => 0x20,
        b"LAYOUT_VCENTER" => 0x30,
        b"LAYOUT_NEWLINE_BEFORE" => 0x100,
        b"LAYOUT_NEWLINE_AFTER" => 0x200,
        b"LAYOUT_SHRINK" => 0x400,
        b"LAYOUT_EXPAND" => 0x800,
        b"LAYOUT_VSHRINK" => 0x1000,
        b"LAYOUT_VEXPAND" => 0x2000,
        b"LAYOUT_2" => 0x4000,
        b"PLAIN" => 0,
        b"HYPERLINK" => 1,
        b"BUTTON" => 2,
        _ => return None,
    })
}

fn command_constant(name: &[u8]) -> Option<i32> {
    Some(match name {
        b"SCREEN" => 1,
        b"BACK" => 2,
        b"CANCEL" => 3,
        b"OK" => 4,
        b"HELP" => 5,
        b"STOP" => 6,
        b"EXIT" => 7,
        b"ITEM" => 8,
        _ => return None,
    })
}

fn record_store_constant(name: &[u8]) -> Option<i32> {
    Some(match name {
        b"AUTHMODE_PRIVATE" => 0,
        b"AUTHMODE_ANY" => 1,
        _ => return None,
    })
}

fn connector_constant(name: &[u8]) -> Option<i32> {
    Some(match name {
        b"READ" => 1,
        b"WRITE" => 2,
        b"READ_WRITE" => 3,
        _ => return None,
    })
}

fn http_connection_constant(name: &[u8]) -> Option<i32> {
    Some(match name {
        b"HTTP_OK" => 200,
        b"HTTP_CREATED" => 201,
        b"HTTP_ACCEPTED" => 202,
        b"HTTP_NOT_AUTHORITATIVE" => 203,
        b"HTTP_NO_CONTENT" => 204,
        b"HTTP_RESET" => 205,
        b"HTTP_PARTIAL" => 206,
        b"HTTP_MULT_CHOICE" => 300,
        b"HTTP_MOVED_PERM" => 301,
        b"HTTP_MOVED_TEMP" => 302,
        b"HTTP_SEE_OTHER" => 303,
        b"HTTP_NOT_MODIFIED" => 304,
        b"HTTP_USE_PROXY" => 305,
        b"HTTP_TEMP_REDIRECT" => 307,
        b"HTTP_BAD_REQUEST" => 400,
        b"HTTP_UNAUTHORIZED" => 401,
        b"HTTP_PAYMENT_REQUIRED" => 402,
        b"HTTP_FORBIDDEN" => 403,
        b"HTTP_NOT_FOUND" => 404,
        b"HTTP_BAD_METHOD" => 405,
        b"HTTP_NOT_ACCEPTABLE" => 406,
        b"HTTP_PROXY_AUTH" => 407,
        b"HTTP_CLIENT_TIMEOUT" => 408,
        b"HTTP_CONFLICT" => 409,
        b"HTTP_GONE" => 410,
        b"HTTP_LENGTH_REQUIRED" => 411,
        b"HTTP_PRECON_FAILED" => 412,
        b"HTTP_ENTITY_TOO_LARGE" => 413,
        b"HTTP_REQ_TOO_LONG" => 414,
        b"HTTP_UNSUPPORTED_TYPE" => 415,
        b"HTTP_UNSUPPORTED_RANGE" => 416,
        b"HTTP_EXPECT_FAILED" => 417,
        b"HTTP_INTERNAL_ERROR" => 500,
        b"HTTP_NOT_IMPLEMENTED" => 501,
        b"HTTP_BAD_GATEWAY" => 502,
        b"HTTP_UNAVAILABLE" => 503,
        b"HTTP_GATEWAY_TIMEOUT" => 504,
        b"HTTP_VERSION" => 505,
        _ => return None,
    })
}
