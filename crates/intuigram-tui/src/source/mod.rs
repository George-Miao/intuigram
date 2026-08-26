use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use compio::term::event::EventStream;
use crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode as CrosstermKey, KeyEventKind,
    KeyModifiers, KeyboardEnhancementFlags, MouseButton, MouseEventKind,
    PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode, window_size,
};
use futures_util::{Stream, StreamExt};
use intuigram_lib::{
    Action, ActivationTarget, ChatId, ChatKind, ChatLoadingState, ChatView, ComposerDeletion,
    ComposerMovement, ConnectionState, DeliveryState, Focus, Intent, MessageDirection, MessageId,
    MessageView, ScrollDirection, ScrollTarget, SearchScope, TextEntityKind, TopicId, View,
};
use qrcode::render::unicode::Dense1x2;
use qrcode::types::Color as QrColor;
use qrcode::{EcLevel, QrCode};
use ratatui::backend::{Backend, CrosstermBackend, TestBackend};
use ratatui::buffer::Buffer;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, List, ListItem, Paragraph, Wrap};
use ratatui::{Frame, Terminal};
use snafu::{OptionExt, ResultExt, Snafu};

use crate::recovery::{self, RecoveryView};

mod action_presentation;
mod avatar;
mod composer_input;
mod composer_wrap;
mod effort;
mod events;
pub(crate) mod graphics;
mod key_chord;
mod login;
mod output;
mod overlay;
mod palette;
mod pointer;
pub(crate) mod qr;
pub(crate) mod render;
pub(crate) mod terminal;
mod test_renderer;
mod view_mode;

use action_presentation::{action_label_width, push_action_label};
use avatar::{avatar_block, avatar_spans, avatar_width, visible_avatar_peers};
use composer_input::resolve_composer_key;
use effort::effort_spans;
pub use events::*;
pub use graphics::Error as GraphicsError;
use graphics::{
    GraphicsFrame, GraphicsProtocol, GraphicsRequest, GraphicsWorker, avatar_image_id, image_id,
    popup_image_id,
};
pub use key_chord::{Binding, Key, KeyChord};
pub use login::{LoginField, LoginInput, LoginPrompt, LoginUi};
use output::{TerminalOutput, open_terminal_output};
use overlay::{focus_visible, overlay_open};
pub(crate) use palette::*;
use pointer::resolve_pointer;
use qr::render::{chord_from_crossterm, qr_login_symbols, render_qr_login};
pub use qr::*;
use render::accounts::{render_account_confirmation, render_account_picker};
pub(crate) use render::chrome::ChatViewport;
use render::chrome::{
    centered_rect, interaction_rule, render_bottom_chrome, render_folder_picker, render_folders,
    render_help, selection_rule, surface_style,
};
use render::composer::{composer_cursor_at, composer_height, render_composer};
use render::details::render_thread_details;
use render::folder_manager::render_folder_manager;
use render::headers::{render_active_chat_header, render_chat_list_header};
use render::layout::render_with_graphics;
use render::overlays::{
    render_action_menu, render_attachment_path, render_delete_confirmation, render_forward_picker,
    render_image_popup, render_link_confirmation, render_poll_vote, render_reaction_picker,
    render_save_as, render_todo_editor,
};
use render::rich_media::render_rich_media;
use render::saved_dialogs::render_saved_dialogs;
use render::scheduled::render_scheduled;
use render::text::capped_text;
use render::topics::render_topics;
use render::transcript::render_transcript;
pub use terminal::*;
use terminal::{enter_terminal, restore_terminal};
pub use test_renderer::*;
pub use view_mode::{ViewMode, ViewOptions};

const BINDINGS: &[Binding] = &[
    binding(
        KeyChord::control(Key::Char('c')),
        "Quit",
        Action::Quit,
        true,
    ),
    binding(
        KeyChord::control(Key::Char('q')),
        "Quit",
        Action::Quit,
        false,
    ),
    binding(KeyChord::plain(Key::Char('?')), "Help", Action::Help, true),
    binding(KeyChord::plain(Key::Up), "Up", Action::MoveUp, true),
    binding(KeyChord::plain(Key::Down), "Down", Action::MoveDown, true),
    binding(
        KeyChord::plain(Key::Left),
        "Previous Folder",
        Action::PreviousFolder,
        true,
    ),
    binding(
        KeyChord::plain(Key::Right),
        "Next Folder",
        Action::NextFolder,
        true,
    ),
    binding(
        KeyChord::alt(Key::Left),
        "Previous Folder",
        Action::PreviousFolder,
        false,
    ),
    binding(
        KeyChord::alt(Key::Right),
        "Next Folder",
        Action::NextFolder,
        false,
    ),
    binding(
        KeyChord::alt(Key::Char('f')),
        "Manage Folders",
        Action::ManageFolders,
        true,
    ),
    binding(
        KeyChord::plain(Key::Char(' ')),
        "Toggle Choice",
        Action::TogglePollChoice,
        true,
    ),
    binding(
        KeyChord::plain(Key::Char(' ')),
        "Toggle TODO",
        Action::ToggleTodoItem,
        true,
    ),
    binding(
        KeyChord::plain(Key::Char('a')),
        "Append TODO",
        Action::AppendTodoItem,
        true,
    ),
    binding(
        KeyChord::plain(Key::Enter),
        "Submit Vote",
        Action::ConfirmPollVote,
        true,
    ),
    binding(
        KeyChord::plain(Key::Enter),
        "Append Item",
        Action::ConfirmTodoAppend,
        true,
    ),
    binding(
        KeyChord::plain(Key::Enter),
        "Open Destination",
        Action::ConfirmOpenLink,
        true,
    ),
    binding(
        KeyChord::plain(Key::Enter),
        "Save Here",
        Action::ConfirmSaveAs,
        true,
    ),
    binding(
        KeyChord::plain(Key::Enter),
        "Apply Reaction",
        Action::ConfirmReaction,
        true,
    ),
    binding(
        KeyChord::plain(Key::Enter),
        "Toggle Folder",
        Action::ToggleFolderMembership,
        true,
    ),
    binding(
        KeyChord::plain(Key::Enter),
        "Actions",
        Action::OpenActions,
        true,
    ),
    binding(KeyChord::plain(Key::Enter), "Open", Action::Open, true),
    binding(
        KeyChord::plain(Key::Char('a')),
        "Actions",
        Action::OpenActions,
        true,
    ),
    binding(
        KeyChord::alt(Key::Char('a')),
        "Actions",
        Action::OpenActions,
        true,
    ),
    binding(
        KeyChord::plain(Key::Enter),
        "Choose Action",
        Action::ChooseAction,
        true,
    ),
    binding(
        KeyChord::control(Key::Char('n')),
        "Draft",
        Action::Compose,
        true,
    ),
    binding(
        KeyChord::control(Key::Char('v')),
        "Paste",
        Action::Paste,
        true,
    ),
    binding(
        KeyChord::super_key(Key::Char('v')),
        "Paste",
        Action::Paste,
        false,
    ),
    binding(
        KeyChord::alt_shift(Key::Left),
        "Previous Attachment",
        Action::PreviousAttachment,
        false,
    ),
    binding(
        KeyChord::alt_shift(Key::Right),
        "Next Attachment",
        Action::NextAttachment,
        false,
    ),
    binding(
        KeyChord::control(Key::Char('d')),
        "Remove Attachment",
        Action::RemoveAttachment,
        true,
    ),
    binding(KeyChord::plain(Key::Enter), "Send", Action::Send, true),
    binding(
        KeyChord::shift(Key::Enter),
        "New Line",
        Action::Newline,
        true,
    ),
    binding(
        KeyChord::plain(Key::Enter),
        "Add Attachment",
        Action::ConfirmAttachment,
        true,
    ),
    binding(
        KeyChord::plain(Key::Enter),
        "Send Poll",
        Action::SendPoll,
        true,
    ),
    binding(
        KeyChord::control(Key::Enter),
        "Send (enhanced terminal)",
        Action::Send,
        false,
    ),
    binding(
        KeyChord::control(Key::Char('s')),
        "Send",
        Action::Send,
        false,
    ),
    binding(
        KeyChord::plain(Key::Up),
        "Edit Previous",
        Action::EditPrevious,
        true,
    ),
    binding(
        KeyChord::plain(Key::Enter),
        "Forward Here",
        Action::ConfirmForward,
        true,
    ),
    binding(
        KeyChord::plain(Key::Enter),
        "Confirm Delete",
        Action::ConfirmDelete,
        true,
    ),
    binding(
        KeyChord::plain(Key::Enter),
        "Save Edit",
        Action::SaveEdit,
        true,
    ),
    binding(
        KeyChord::plain(Key::Char('p')),
        "Pinned",
        Action::NavigatePinned,
        true,
    ),
    binding(
        KeyChord::plain(Key::Up),
        "Previous Message",
        Action::TargetPreviousMessage,
        true,
    ),
    binding(
        KeyChord::plain(Key::Down),
        "Next Message",
        Action::TargetNextMessage,
        true,
    ),
    binding(
        KeyChord::alt(Key::Up),
        "Previous Message",
        Action::TargetPreviousMessage,
        false,
    ),
    binding(
        KeyChord::alt(Key::Down),
        "Next Message",
        Action::TargetNextMessage,
        false,
    ),
    binding(
        KeyChord::control(Key::Char('f')),
        "Search",
        Action::Search,
        true,
    ),
    binding(KeyChord::plain(Key::Escape), "Back", Action::Cancel, true),
    binding(
        KeyChord::shift(Key::Up),
        "Earliest",
        Action::JumpEarliest,
        true,
    ),
    binding(
        KeyChord::plain(Key::Home),
        "Earliest",
        Action::JumpEarliest,
        false,
    ),
    binding(
        KeyChord::shift(Key::Down),
        "Latest",
        Action::JumpLatest,
        true,
    ),
    binding(
        KeyChord::plain(Key::End),
        "Latest",
        Action::JumpLatest,
        false,
    ),
    binding(
        KeyChord::alt(Key::Char('r')),
        "Reconnect",
        Action::Reconnect,
        true,
    ),
];

const fn binding(key: KeyChord, label: &'static str, action: Action, primary: bool) -> Binding {
    Binding {
        key,
        label,
        action,
        primary,
    }
}

/// Effective bindings for the active configuration.
pub struct EffectiveKeymap;
