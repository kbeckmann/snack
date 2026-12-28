//! Texts and marks that every interface shows the same way.
use crate::room::message::{ ChatStatus, EventKind };

/// A join, leave or status change in a room.
pub(crate) fn event(kind: &EventKind, nick: &str) -> String
{
    match kind
    {
        EventKind::Joined => format!("* {nick} has joined the room"),
        EventKind::Left => format!("* {nick} has left the room"),
        EventKind::StatusChanged(show) => match show.as_deref()
        {
            None => format!("* {nick} is now online"),
            Some("away") => format!("* {nick} is now away"),
            Some("xa") => format!("* {nick} is now extended away"),
            Some("dnd") => format!("* {nick} is do not disturb"),
            Some("chat") => format!("* {nick} is free for chat"),
            Some(other) => format!("* {nick} status: {other}"),
        },
    }
}

pub(crate) fn privacy_notices(privacy: ::xmpp::RoomPrivacy) -> Vec<&'static str>
{
    let mut notices = Vec::new();
    if privacy.publicly_logged == Some(true) { notices.push("This room is publicly logged. Messages may be published outside this chat."); }
    if privacy.non_anonymous == Some(true) { notices.push("This room exposes your real XMPP address to all participants."); }
    notices
}

/// Up to two initials: the first letters of the first two words, or the
/// first letter of a single word.
pub(crate) fn initials(name: &str) -> String {
    let words: Vec<&str> = name.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).collect();
    let letters: String = words.iter().take(2).filter_map(|word| word.chars().next()).collect();
    if letters.is_empty() { "?".into() } else { letters.to_uppercase() }
}

/// What to say next to a message that has not arrived for certain, and whether
/// it has failed. Slow sends are only mentioned after a grace period.
pub(crate) fn send_badge(status: &ChatStatus) -> Option<(&'static str, bool)>
{
    match status {
        ChatStatus::Pending(_) | ChatStatus::Queued(_) => Some(("sending…", false)),
        ChatStatus::Unconfirmed => Some(("not confirmed", false)),
        ChatStatus::Failed(_) => Some(("not sent", true)),
        ChatStatus::Sending(_) | ChatStatus::Confirmed | ChatStatus::Submitted(_) => None,
    }
}

/// How many avatar colors there are (`ui::style::palette::AVATARS`).
pub(crate) const AVATAR_COLORS: usize = 8;

/// The avatar color for an address or nickname, always the same one.
pub(crate) fn avatar_color(key: &str) -> usize {
    let hash = key.bytes().fold(5381u32, |h, b| h.wrapping_mul(33) ^ b as u32);
    hash as usize % AVATAR_COLORS
}
