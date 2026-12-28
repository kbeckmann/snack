use iced::widget::text_editor;

use crate::xmpp;

#[derive(Debug, Clone)]
pub enum ComposerAction {
    Input(text_editor::Action),
    Edit(crate::edit_history::EditCommand),
    Undo,
    Redo,
    Send,
    Clean(std::sync::Arc<str>),
    Complete(bool),
}

#[derive(Debug, Clone)]
pub enum TranscriptAction {
    Select(i64),
    Quote(i64),
    Editor { id: i64, action: text_editor::Action },
    Drag { id: i64, point: iced::Point },
    Copy(crate::uuid::Uuid),
    Clear(crate::uuid::Uuid),
    #[cfg(feature = "desktop")]
    Scrolled { search: Option<crate::uuid::Uuid>, viewport: iced::widget::scrollable::Viewport },
}

#[derive(Debug, Clone)]
pub enum SidebarAction {
    SelectRoom(String),
    SelectChat(String),
    ReopenChat(String),
    ToggleEarlierChats,
    Disconnect,
    ForgetAutoLogin,
    ForceReconnect,
    ShowJoinPanel,
    RetryCredentialRemoval,
}

#[derive(Debug, Clone)]
pub enum LoginAction {
    Jid(String),
    Password(String),
    Remember(bool),
    FocusPassword,
    Connect,
    Cancel,
    RetrySavedLogin,
    RetryCredentialRemoval,
    RetryConfigLoad,
    RecoverConfiguration,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RoomRetryContext {
    pub channel: Option<xmpp::CommandChannel>,
    pub profile: Option<String>,
    pub room: String,
    pub operation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct NavigationContext {
    pub channel: Option<xmpp::CommandChannel>,
    pub profile: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ShortcutContext {
    pub view: crate::uuid::Uuid,
    pub search: Option<crate::uuid::Uuid>,
    pub selection: crate::uuid::Uuid,
}

#[derive(Debug, Clone)]
pub enum ShortcutAction { Escape, Copy, Join, Find }

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FocusContext {
    pub login: crate::uuid::Uuid,
    pub view: crate::uuid::Uuid,
    pub phase: crate::app::AppState,
    pub search: Option<crate::uuid::Uuid>,
    pub join: bool,
    pub selected: bool,
}

#[derive(Debug, Clone)]
pub enum FindAction { Input(String), Scope(bool), Next, Prev, Close, Retry, Submit }

#[derive(Debug, Clone)]
pub enum JoinFormAction { Input(String), Save(bool), Submit, Cancel }

#[derive(Debug, Clone)]
pub enum LightboxAction {
    /// An image link's URL and the id of the thumbnail that was clicked.
    Open { url: String, thumb: iced::widget::Id },
    /// Where the clicked thumbnail is on screen, for the opening animation.
    From(Option<iced::Rectangle>),
    Resized(iced::Size),
    Press,
    Moved(iced::Point),
    Release,
    Scroll(iced::mouse::ScrollDelta),
    Pinch(crate::lightbox::Pinch),
    Close,
    Frame,
}

#[derive(Debug, Clone)]
pub enum SaveNoticeAction { Retry, KeepOpen, Discard }

#[derive(Debug, Clone)]
pub enum Message
{
    Ignore,
    ToggleSidebar,
    ToggleMembers,
    ScopedShortcut { context: ShortcutContext, action: ShortcutAction },
    FlushXmppCommands,
    RetryHistoryWrites,
    ContinueArchiveSync { context: RoomRetryContext, token: crate::uuid::Uuid },
    ScopedFocus { context: FocusContext, backward: bool },
    TraverseFocus { backward: bool },
    TabPressed,
    ShiftTabPressed,
    Navigate { context: NavigationContext, forward: bool },
    NextSelection,
    PrevSelection,
    ScopedLogin { context: crate::uuid::Uuid, phase: crate::app::AppState, action: LoginAction },
    JidInputChanged(String),
    PasswordInputChanged(String),
    RememberMeToggled(bool),
    SaveRoomToggled(bool),
    FocusPassword,
    Connect,
    // User-triggered immediate reconnect: skips the remaining backoff delay
    // while the worker is retrying after a dropped connection.
    ForceReconnect,
    CancelConnect,
    ScopedXmppEvent { channel: xmpp::CommandChannel, event: xmpp::XmppEvent },
    XmppEvent(xmpp::XmppEvent),
    Disconnect,
    ScopedSidebar { channel: Option<xmpp::CommandChannel>, profile: Option<String>, action: SidebarAction },
    SelectRoom(String),
    SelectChat(String),
    // Reopen a closed direct conversation from the sidebar's Earlier list.
    ReopenChat(String),
    ToggleEarlierChats,
    StartChat(String),
    OpenMemberChat { context: crate::uuid::Uuid, nick: String, jid: String },
    ScopedComposer { context: crate::uuid::Uuid, action: ComposerAction },
    // Internal editing operations; composer widgets emit ScopedComposer and
    // the update handler validates its identity before dispatching these.
    InputAction(text_editor::Action),
    // A platform-native editing command that needs the composer's text.
    ComposerEdit(crate::edit_history::EditCommand),
    UndoInput,
    RedoInput,
    CleanMessageInput,
    CopyRejectedSend(crate::uuid::Uuid),
    DiscardRejectedSend(crate::uuid::Uuid),
    BodyDrag { id: i64, point: iced::Point },
    EndBodyDrag,
    SendMessage,
    // Grace check on an optimistically-shown outgoing room message (keyed by its
    // negative temp id): reveal the "sending…" badge once the grace period passes.
    // Delivery retries are backed by the persistent outbox, not this timer.
    MarkSendPending { conversation: String, temp_id: i64 },
    ShowJoinPanel,
    HideJoinPanel,
    ScopedJoinForm { context: crate::uuid::Uuid, action: JoinFormAction },
    JoinInputChanged(String),
    JoinRoom,
    RetryRoomJoin(String),
    /// Drop a room that is listed but was never entered.
    ForgetRoom(String),
    ScopedRoomRetry(RoomRetryContext),
    DismissJoinError,
    LeaveRoom,
    CloseChat,
    LeaveSelection,
    // Return keyboard focus to the composer, e.g. Tab from the transcript.
    FocusComposer { context: crate::uuid::Uuid },
    // Cmd/Ctrl-W: closes direct conversations only, never leaves a room.
    CloseShortcut { context: crate::uuid::Uuid },
    CloseConversation { context: crate::uuid::Uuid },
    OpenUrl(String),
    // Message selection for copy-to-clipboard. `SelectMessage` toggles the chat
    // message with the given history row id (Shift+click, detected via the
    // tracked modifier state, range-extends instead); `CopySelection` writes the
    // selected message(s) to the system clipboard and `ClearSelection` deselects
    // everything. `ModifiersUpdate` keeps the tracked Shift/primary-modifier state
    // in sync.
    ScopedTranscript { context: crate::uuid::Uuid, action: TranscriptAction },
    SelectMessage { id: i64 },
    // Append a quoted reply to the current draft and focus the composer.
    QuoteMessage { id: i64 },
    CopySelection,
    ClearSelection,
    ModifiersUpdate { shift: bool, primary: bool },
    // An action from a per-message read-only body `text_editor` (keyed by the
    // chat message's history row id). With the primary modifier held this routes
    // to whole-message selection; otherwise it drives the body editor's own text
    // selection (edits are dropped to keep it read-only).
    BodyEditorAction { id: i64, action: text_editor::Action },
    // Set the macOS dock icon (a no-op elsewhere). Fired shortly after launch,
    // once the app has finished launching so the icon actually sticks.
    SetDockIcon,
    ForgetAutoLogin,
    RetryCredentialRemoval,
    RetrySavedLogin,
    SavedPasswordLoaded { token: crate::uuid::Uuid, jid: String, result: UnlockedPassword },
    RetryConfigLoad,
    RecoverConfiguration,
    ActivateWindow,
    WindowFocused,
    WindowUnfocused,
    WindowCloseRequested(iced::window::Id),
    SaveNotice { prompt: Option<crate::uuid::Uuid>, action: SaveNoticeAction },
    RetrySettingsSave,
    KeepWindowOpen,
    CloseWithoutSaving,
    // Message-list scroll position changed; drives infinite-scroll paging and
    // live-tail re-bounding.
    #[cfg(feature = "desktop")]
    MessagesScrolled(iced::widget::scrollable::Viewport),
    // The same, reported by the terminal interface and phone apps.
    TerminalScrolled { at_bottom: bool, near_top: bool },
    SearchViewport { token: crate::uuid::Uuid, at_bottom: bool },
    // A link's preview was checked (and downloaded if it is an image).
    PreviewReady { url: String, preview: crate::media::Preview },
    Lightbox(LightboxAction),
    // Redraw to show the next frame of animated GIFs.
    AnimationTick,
    // Find bar.
    ScopedFind { context: crate::uuid::Uuid, action: FindAction },
    ToggleFind,
    CloseFind,
    FindInputChanged(String),
    FindScopeToggled(bool),
    FindNext,
    FindPrev,
}

/// The outcome of unlocking a saved password, with a redacted `Debug` so the
/// secret cannot reach a log through a printed `Message`.
#[derive(Clone)]
pub struct UnlockedPassword(pub Result<Option<String>, String>);

impl std::fmt::Debug for UnlockedPassword
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str("UnlockedPassword(..)") }
}
