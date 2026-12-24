//! Who goes next: the apps in turn, then each app's chats in turn, and the oldest send of a chat
//! first.

use std::collections::BTreeMap;

use crate::link::AccountId;

#[derive(Debug, Default)]
pub struct Turns<App> {
    last_app: Option<App>,
    last_chats: BTreeMap<App, AccountId>,
}

/// The first after `last`, and failing that the first of all.
fn after<Key: Ord + Clone>(
    keys: impl Iterator<Item = Key> + Clone,
    last: Option<&Key>,
) -> Option<Key> {
    keys.clone()
        .filter(|key| last.is_some_and(|last| key > last))
        .min()
        .or_else(|| keys.min())
}

impl<App: Ord + Clone> Turns<App> {
    /// Which of those that are due goes now. They are listed oldest first.
    #[must_use]
    pub fn next(&self, due: &[(App, AccountId)]) -> Option<usize> {
        let apps = due.iter().map(|(app, _)| app.clone());
        let app = after(apps, self.last_app.as_ref())?;
        let chats = due
            .iter()
            .filter(|(of, _)| *of == app)
            .map(|&(_, chat)| chat);
        let chat = after(chats, self.last_chats.get(&app))?;
        due.iter().position(|(of, to)| *of == app && *to == chat)
    }

    pub fn took(&mut self, app: App, chat: AccountId) {
        self.last_chats.insert(app.clone(), chat);
        self.last_app = Some(app);
    }
}
