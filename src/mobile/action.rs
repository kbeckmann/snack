//! What the app asks the engine to do. `docs/mobile.md` describes each one.
use super::json::Value;

/// The draft as the app shows it. `cursor` counts UTF-16 units.
#[derive(Debug, Clone, PartialEq)]
pub struct Draft { pub view: u64, pub seq: i64, pub text: String, pub cursor: usize }

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Login { jid: String, password: String, remember: bool },
    CancelLogin,
    SavedLogin,
    ForgetLogin,
    RetryCleanup,
    RetryConfig,
    RecoverConfig,
    Disconnect,
    Reconnect,
    Save,
    Select { jid: String },
    Reopen { jid: String },
    StartChat { jid: String },
    MemberChat { view: u64, name: String, jid: String },
    /// Leaves a room, drops one that was never entered, or closes a direct chat.
    Close { jid: String },
    Join { jid: String, save: bool },
    DismissJoin,
    RetryJoin { jid: String },
    Compose(Draft),
    Send(Draft),
    Complete { draft: Draft, backward: bool },
    Quote { draft: Draft, id: i64 },
    Clean,
    CopyRejected { token: String },
    DiscardRejected { token: String },
    Scrolled { view: u64, bottom: bool, top: bool },
    Found { token: String, bottom: bool },
    FindOpen,
    FindClose,
    Find { query: String },
    FindAll { all: bool },
    FindNext,
    FindPrevious,
    ImageMissing { url: String },
    /// Something covers the transcript, or no longer does.
    Covered { covered: bool },
    Foreground { away_ms: i64 },
    Background,
    /// The system is about to stop the app: close the connection.
    Pause,
    Network,
    TimeZone,
    LowMemory,
    /// Send every event again.
    Resync,
}

impl Action {
    pub fn parse(value: &Value) -> Option<Self> {
        let text = |name: &str| value.text(name).map(str::to_owned);
        let flag = |name: &str| value.bool(name);
        let view = || u64::try_from(value.int("view")?).ok();
        let draft = || Some(Draft {
            view: view()?, seq: value.int("seq")?, text: text("text")?, cursor: usize::try_from(value.int("cursor")?).ok()?,
        });
        Some(match value.text("a")? {
            "login" => Self::Login { jid: text("jid")?, password: text("password")?, remember: flag("remember")? },
            "cancel_login" => Self::CancelLogin,
            "saved_login" => Self::SavedLogin,
            "forget_login" => Self::ForgetLogin,
            "retry_cleanup" => Self::RetryCleanup,
            "retry_config" => Self::RetryConfig,
            "recover_config" => Self::RecoverConfig,
            "disconnect" => Self::Disconnect,
            "reconnect" => Self::Reconnect,
            "save" => Self::Save,
            "select" => Self::Select { jid: text("jid")? },
            "reopen" => Self::Reopen { jid: text("jid")? },
            "start_chat" => Self::StartChat { jid: text("jid")? },
            "member_chat" => Self::MemberChat { view: view()?, name: text("name")?, jid: text("jid")? },
            "close" => Self::Close { jid: text("jid")? },
            "join" => Self::Join { jid: text("jid")?, save: flag("save")? },
            "dismiss_join" => Self::DismissJoin,
            "retry_join" => Self::RetryJoin { jid: text("jid")? },
            "compose" => Self::Compose(draft()?),
            "send" => Self::Send(draft()?),
            "complete" => Self::Complete { draft: draft()?, backward: flag("backward")? },
            "quote" => Self::Quote { draft: draft()?, id: value.int("id")? },
            "clean" => Self::Clean,
            "copy_rejected" => Self::CopyRejected { token: text("token")? },
            "discard_rejected" => Self::DiscardRejected { token: text("token")? },
            "scrolled" => Self::Scrolled { view: view()?, bottom: flag("bottom")?, top: flag("top")? },
            "found" => Self::Found { token: text("token")?, bottom: flag("bottom")? },
            "find_open" => Self::FindOpen,
            "find_close" => Self::FindClose,
            "find" => Self::Find { query: text("query")? },
            "find_all" => Self::FindAll { all: flag("all")? },
            "find_next" => Self::FindNext,
            "find_previous" => Self::FindPrevious,
            "image_missing" => Self::ImageMissing { url: text("url")? },
            "covered" => Self::Covered { covered: flag("covered")? },
            "foreground" => Self::Foreground { away_ms: value.int("away_ms")? },
            "background" => Self::Background,
            "pause" => Self::Pause,
            "network" => Self::Network,
            "time_zone" => Self::TimeZone,
            "low_memory" => Self::LowMemory,
            "resync" => Self::Resync,
            _ => return None,
        })
    }
}
