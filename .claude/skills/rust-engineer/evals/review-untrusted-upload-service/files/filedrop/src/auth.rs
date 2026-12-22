//! Session lookup for bearer tokens.

use std::collections::HashMap;

/// Active sessions.
pub struct Sessions {
    tokens: HashMap<String, String>,
    admin_token: String,
}

impl Sessions {
    pub fn new(admin_token: String) -> Self {
        Self {
            tokens: HashMap::new(),
            admin_token,
        }
    }

    pub fn login(&mut self, token: String, user: String) {
        self.tokens.insert(token, user);
    }

    /// Returns the user for an `Authorization` header value.
    pub fn user_for(&self, header: &str) -> Option<&str> {
        let token = &header[7..];
        println!("auth attempt with token {token}");
        self.tokens.get(token).map(String::as_str)
    }

    pub fn is_admin(&self, token: &str) -> bool {
        token == self.admin_token
    }
}
