//! What shared code uses of iced, for builds without a window system.
//!
//! `lib.rs` re-exports this under the name `iced`, so the engine is the same
//! source in every build. Everything comes from iced's renderer-free crates,
//! except the text editor, which iced only has with a renderer.
pub use iced_core::{ keyboard, mouse, Event, Point, Rectangle, Size, Vector };
pub use iced_futures::{ futures, stream, Subscription };
pub use iced_runtime::Task;

pub mod clipboard {
    pub use iced_runtime::clipboard::write;
}

pub mod time {
    pub use iced_futures::backend::default::time::every;
}

pub mod window {
    pub use iced_core::window::{ Event, Id };
    pub use iced_runtime::window::{ close, gain_focus, minimize, oldest };
}

pub mod widget {
    pub use iced_core::widget::Id;
    pub use iced_runtime::widget::operation;
    pub use super::text_editor;

    pub mod scrollable {
        pub use iced_core::widget::operation::scrollable::RelativeOffset;
    }

    pub mod image {
        pub use iced_core::image::Handle;
    }
}

mod editor;
pub mod text_editor {
    pub use iced_core::text::editor::{ Action, Cursor, Edit, Line, LineEnding, Motion, Position };
    pub use super::editor::Content;
}
