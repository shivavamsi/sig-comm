//! Why a request is refused. The words and numbers are part of the protocol and never change.

macro_rules! rejections {
    ($($name:ident = $code:literal, $reason:literal;)+) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Rejection {
            $($name,)+
        }

        impl Rejection {
            pub const ALL: &[Self] = &[$(Self::$name),+];

            #[must_use]
            pub const fn code(self) -> i32 {
                match self {
                    $(Self::$name => $code,)+
                }
            }

            /// The word an app decides by.
            #[must_use]
            pub const fn reason(self) -> &'static str {
                match self {
                    $(Self::$name => $reason,)+
                }
            }
        }
    };
}

rejections! {
    InvalidJson = -32_700, "invalid_json";
    InvalidRequest = -32_600, "invalid_request";
    UnknownMethod = -32_601, "unknown_method";
    InvalidParams = -32_602, "invalid_params";
    Internal = -32_603, "internal";
    DeniedChat = -32_000, "denied_chat";
    InvalidQuote = -32_000, "invalid_quote";
    UnknownEvent = -32_000, "unknown_event";
    Conflict = -32_000, "conflict";
    StaleScope = -32_000, "stale_scope";
    Unavailable = -32_000, "unavailable";
    Capacity = -32_000, "capacity";
    TextEmpty = -32_000, "text_empty";
    TextTooLong = -32_000, "text_too_long";
    TimerActive = -32_000, "timer_active";
    TimerUnknown = -32_000, "timer_unknown";
    WrongApp = -32_001, "wrong_app";
    AlreadyConnected = -32_001, "already_connected";
    UnsupportedVersion = -32_001, "unsupported_version";
    LineTooLong = -32_001, "line_too_long";
}

impl Rejection {
    /// Whether an open connection is closed with it. Before the introduction every refusal closes.
    #[must_use]
    pub const fn closes(self) -> bool {
        matches!(self.code(), -32_700 | -32_001)
    }

    /// The fixed words that go with the code.
    #[must_use]
    pub const fn message(self) -> &'static str {
        match self.code() {
            -32_700 => "Parse error",
            -32_600 => "Invalid Request",
            -32_601 => "Method not found",
            -32_602 => "Invalid params",
            -32_603 => "Internal error",
            -32_001 => "Connection refused",
            _ => "Request refused",
        }
    }

    #[must_use]
    pub fn from_reason(reason: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|rejection| rejection.reason() == reason)
    }
}
