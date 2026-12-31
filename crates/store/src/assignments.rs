//! The saved routes, kept as one record so that they change all at once or not at all.

use std::time::{Duration, SystemTime};

use sig_comm_core::assignment::{AccountIdentity, AppBinding, Assignment, AssignmentId, Routes};
use sig_comm_core::chat_id::ChatId;
use sig_comm_core::client_request::ScopeId;
use sig_comm_core::limits::Collection;
use sig_comm_core::link::LinkNumber;
use sig_comm_core::name::Name;

use crate::protocol::Reader;
use crate::{Purpose, Store, StoreError, Transaction};

/// Version 2 keeps when each assignment began.
const RECORD_VERSION: u8 = 2;
const WITHOUT_STARTS: u8 = 1;
const ROUTES: Collection = Collection::Routes;

fn push_text(record: &mut Vec<u8>, text: &str) -> Result<(), StoreError> {
    record.push(u8::try_from(text.len()).map_err(|_cause| StoreError::TooLarge)?);
    record.extend(text.as_bytes());
    Ok(())
}

fn record(routes: &Routes) -> Result<Vec<u8>, StoreError> {
    let too_large = |_cause| StoreError::TooLarge;
    let mut record = vec![RECORD_VERSION];
    record.push(u8::try_from(routes.apps.len()).map_err(too_large)?);
    for app in &routes.apps {
        push_text(&mut record, app.name.as_str())?;
        record.extend(app.user_id.to_be_bytes());
        record.extend(app.identity.bytes());
        push_text(&mut record, app.scope.as_str())?;
    }
    let count = u16::try_from(routes.assignments.len()).map_err(too_large)?;
    record.extend(count.to_be_bytes());
    for assignment in &routes.assignments {
        record.extend(assignment.chat.bytes());
        push_text(&mut record, assignment.app.as_str())?;
        record.extend(assignment.id.bytes());
        // In milliseconds, as Signal's times are. Nothing is kept as zero.
        let since = assignment
            .since
            .and_then(|since| since.duration_since(SystemTime::UNIX_EPOCH).ok())
            .map_or(Ok(0), |since| u64::try_from(since.as_millis()))
            .map_err(too_large)?;
        record.extend(since.to_be_bytes());
    }
    Ok(record)
}

fn text<'record>(reader: &mut Reader<'record>) -> Result<&'record str, StoreError> {
    let [length] = reader.take()?;
    let (text, rest) = reader
        .0
        .split_at_checked(usize::from(length))
        .ok_or(StoreError::Unavailable)?;
    reader.0 = rest;
    std::str::from_utf8(text).map_err(|_cause| StoreError::Unavailable)
}

fn name(reader: &mut Reader<'_>) -> Result<Name, StoreError> {
    Name::parse(text(reader)?).ok_or(StoreError::Unavailable)
}

fn since(reader: &mut Reader<'_>) -> Result<Option<SystemTime>, StoreError> {
    match u64::from_be_bytes(reader.take()?) {
        0 => Ok(None),
        milliseconds => SystemTime::UNIX_EPOCH
            .checked_add(Duration::from_millis(milliseconds))
            .map(Some)
            .ok_or(StoreError::Unavailable),
    }
}

fn routes_from(value: &[u8]) -> Result<Routes, StoreError> {
    let mut reader = Reader(value);
    let [version] = reader.take()?;
    if version != RECORD_VERSION && version != WITHOUT_STARTS {
        return Err(StoreError::Unavailable);
    }
    let mut routes = Routes::default();
    let [apps] = reader.take()?;
    for _ in 0..apps {
        routes.apps.push(AppBinding {
            name: name(&mut reader)?,
            user_id: u32::from_be_bytes(reader.take()?),
            identity: AccountIdentity::from_bytes(reader.take()?),
            scope: ScopeId::parse(text(&mut reader)?).ok_or(StoreError::Unavailable)?,
        });
    }
    for _ in 0..u16::from_be_bytes(reader.take()?) {
        routes.assignments.push(Assignment {
            chat: ChatId::from_bytes(reader.take()?),
            app: name(&mut reader)?,
            id: AssignmentId::from_bytes(reader.take()?),
            since: if version == WITHOUT_STARTS {
                None
            } else {
                since(&mut reader)?
            },
        });
    }
    if reader.0.is_empty() {
        Ok(routes)
    } else {
        Err(StoreError::Unavailable)
    }
}

pub(crate) fn put_routes(
    transaction: &mut Transaction<'_>,
    link: LinkNumber,
    routes: &Routes,
) -> Result<(), StoreError> {
    transaction.put_record(ROUTES, &link.key(&[]), &record(routes)?)
}

impl Store {
    /// The routes saved for `link`, which are none until some are saved.
    ///
    /// # Errors
    /// Fails when the data cannot be read or is not a set of routes.
    pub fn routes(&self, link: LinkNumber) -> Result<Routes, StoreError> {
        self.read(|transaction| transaction.record(ROUTES, &link.key(&[])))?
            .map_or(Ok(Routes::default()), |value| routes_from(&value))
    }

    /// Replaces the routes of `link`. It may use the reserve, so that access can always be taken
    /// away.
    ///
    /// # Errors
    /// Fails when the data cannot be written.
    pub fn save_routes(&mut self, link: LinkNumber, routes: &Routes) -> Result<(), StoreError> {
        self.write(Purpose::Completion, |transaction| {
            put_routes(transaction, link, routes)
        })
    }
}
