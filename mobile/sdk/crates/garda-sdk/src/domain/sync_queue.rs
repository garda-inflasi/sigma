//! States of a price on its way to the server. Pure, so every order of events can be tested.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EntryState {
    /// The price, or a change to it, waits to be sent.
    Pending,
    /// On its way. Found at the start of a round, it means the app died before the answer.
    Sending,
    /// The price is on the server, its photo is not.
    PhotoPending,
    Done,
    /// Stored, but another officer sent a different price: the officer has to decide.
    Conflict,
    /// The server refused it for good; the officer has to correct it.
    Rejected,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PhotoState {
    None,
    /// Waits on the phone.
    Local,
    /// Waits because photos may only use Wi-Fi.
    WaitingForWifi,
    /// The server refused this photo; a new one is needed.
    Failed,
    Uploaded,
}

impl PhotoState {
    pub fn is_waiting(self) -> bool {
        matches!(self, Self::Local | Self::WaitingForWifi | Self::Failed)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueEvent {
    SendStarted,
    /// Network, 429, 5xx, or the app died.
    SendInterrupted,
    /// `sync/cek` does not know the entry.
    NotReceived,
    /// The code of conduct must be accepted first. Not a refusal of the price.
    CodeOfConductMissing,
    Stored,
    ConflictFound,
    /// The validator decided about it, so there is nothing left to choose.
    ConflictSettled,
    Refused,
    /// The officer changed a stored price or explained a conflict.
    ChangeRequested,
    /// The officer sends a refused entry again.
    Resent,
    PhotoReplaced,
    PhotoHeldForWifi,
    PhotoStored,
    PhotoRefused,
}

fn once_stored(photo: PhotoState) -> EntryState {
    if photo.is_waiting() {
        EntryState::PhotoPending
    } else {
        EntryState::Done
    }
}

/// `None` when the event means nothing in this state, e.g. an answer that arrives twice.
pub fn next_state(
    state: EntryState,
    photo: PhotoState,
    event: QueueEvent,
) -> Option<(EntryState, PhotoState)> {
    use EntryState::*;
    let moved = |state| Some((state, photo));
    match (state, event) {
        (Pending, QueueEvent::SendStarted) => moved(Sending),
        (
            Sending,
            QueueEvent::SendInterrupted | QueueEvent::NotReceived | QueueEvent::CodeOfConductMissing,
        ) => moved(Pending),
        (Sending, QueueEvent::Stored) => moved(once_stored(photo)),
        (Sending, QueueEvent::ConflictFound) => moved(Conflict),
        (Sending, QueueEvent::Refused) => moved(Rejected),
        (Conflict, QueueEvent::ConflictSettled) => moved(once_stored(photo)),
        (Conflict | PhotoPending | Done, QueueEvent::ChangeRequested) => moved(Pending),
        (Rejected, QueueEvent::Resent) => moved(Pending),
        (_, QueueEvent::PhotoReplaced) => {
            let state = if state == Done { PhotoPending } else { state };
            Some((state, PhotoState::Local))
        }
        (_, QueueEvent::PhotoHeldForWifi) if photo == PhotoState::Local => {
            Some((state, PhotoState::WaitingForWifi))
        }
        (_, QueueEvent::PhotoStored) if photo.is_waiting() => {
            let state = if state == PhotoPending { Done } else { state };
            Some((state, PhotoState::Uploaded))
        }
        (_, QueueEvent::PhotoRefused) if photo.is_waiting() => Some((state, PhotoState::Failed)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STATES: [EntryState; 6] = [
        EntryState::Pending,
        EntryState::Sending,
        EntryState::PhotoPending,
        EntryState::Done,
        EntryState::Conflict,
        EntryState::Rejected,
    ];
    const PHOTOS: [PhotoState; 5] = [
        PhotoState::None,
        PhotoState::Local,
        PhotoState::WaitingForWifi,
        PhotoState::Failed,
        PhotoState::Uploaded,
    ];
    const PRICE_EVENTS: [QueueEvent; 10] = [
        QueueEvent::SendStarted,
        QueueEvent::SendInterrupted,
        QueueEvent::NotReceived,
        QueueEvent::CodeOfConductMissing,
        QueueEvent::Stored,
        QueueEvent::ConflictFound,
        QueueEvent::ConflictSettled,
        QueueEvent::Refused,
        QueueEvent::ChangeRequested,
        QueueEvent::Resent,
    ];

    #[test]
    fn exactly_the_transitions_of_the_diagram_exist() {
        use EntryState::*;
        use QueueEvent::*;
        for photo in PHOTOS {
            let stored = if photo.is_waiting() { PhotoPending } else { Done };
            let diagram = [
                (Pending, SendStarted, Sending),
                (Sending, SendInterrupted, Pending),
                (Sending, NotReceived, Pending),
                (Sending, CodeOfConductMissing, Pending),
                (Sending, Stored, stored),
                (Sending, ConflictFound, Conflict),
                (Sending, Refused, Rejected),
                (Conflict, ConflictSettled, stored),
                (Conflict, ChangeRequested, Pending),
                (PhotoPending, ChangeRequested, Pending),
                (Done, ChangeRequested, Pending),
                (Rejected, Resent, Pending),
            ];
            for state in STATES {
                for event in PRICE_EVENTS {
                    let expected = diagram
                        .iter()
                        .find(|(from, by, _)| (*from, *by) == (state, event))
                        .map(|(.., to)| (*to, photo));
                    assert_eq!(next_state(state, photo, event), expected, "{state:?} {event:?}");
                }
            }
        }
    }

    #[test]
    fn a_photo_never_changes_what_happened_to_the_price() {
        use QueueEvent::*;
        for state in STATES {
            for photo in PHOTOS {
                for event in [PhotoReplaced, PhotoHeldForWifi, PhotoStored, PhotoRefused] {
                    let Some((after, _)) = next_state(state, photo, event) else {
                        continue;
                    };
                    let is_photo_step = matches!(
                        (state, after),
                        (EntryState::PhotoPending, EntryState::Done)
                            | (EntryState::Done, EntryState::PhotoPending)
                    );
                    assert!(after == state || is_photo_step, "{state:?} {event:?}");
                }
            }
        }
    }
}
