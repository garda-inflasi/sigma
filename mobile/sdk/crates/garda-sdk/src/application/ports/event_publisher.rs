use crate::domain::session::RequiredAction;

/// Something the whole app must react to, whichever request noticed it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SdkEvent {
    /// The server no longer accepts this version (426).
    UpdateRequired,
    /// The server no longer accepts the session. The queue stays on the phone.
    SessionEnded,
    /// The account must first change its password or turn on two-factor.
    ActionRequired(RequiredAction),
    /// The key of the old local data is gone, so a new empty store was made.
    LocalDataLost,
    /// Whether `api-mobile` answers. A connected Wi-Fi without internet does not count.
    ConnectionChanged { is_online: bool },
}

pub trait EventPublisher: Send + Sync {
    fn publish(&self, event: SdkEvent);
}
