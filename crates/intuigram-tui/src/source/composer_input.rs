use super::*;

pub(super) fn resolve_composer_key(
    view: &View,
    key: CrosstermKey,
    modifiers: KeyModifiers,
) -> Option<Intent> {
    if !focus_visible(view, Focus::Composer) {
        return None;
    }
    match (key, modifiers) {
        (CrosstermKey::Left, KeyModifiers::NONE) => movement(ComposerMovement::Left),
        (CrosstermKey::Right, KeyModifiers::NONE) => movement(ComposerMovement::Right),
        (CrosstermKey::Up, KeyModifiers::NONE) => movement(ComposerMovement::Up),
        (CrosstermKey::Down, KeyModifiers::NONE) => movement(ComposerMovement::Down),
        (CrosstermKey::Left, KeyModifiers::ALT | KeyModifiers::CONTROL) => {
            movement(ComposerMovement::PreviousWord)
        }
        (CrosstermKey::Right, KeyModifiers::ALT | KeyModifiers::CONTROL) => {
            movement(ComposerMovement::NextWord)
        }
        (CrosstermKey::Home, KeyModifiers::NONE)
        | (CrosstermKey::Char('a'), KeyModifiers::CONTROL)
        | (CrosstermKey::Left, KeyModifiers::SUPER) => movement(ComposerMovement::LineStart),
        (CrosstermKey::End, KeyModifiers::NONE)
        | (CrosstermKey::Char('e'), KeyModifiers::CONTROL)
        | (CrosstermKey::Right, KeyModifiers::SUPER) => movement(ComposerMovement::LineEnd),
        (CrosstermKey::Delete, KeyModifiers::NONE) => deletion(ComposerDeletion::NextCharacter),
        (CrosstermKey::Backspace | CrosstermKey::Delete, KeyModifiers::ALT)
        | (CrosstermKey::Backspace, KeyModifiers::CONTROL)
        | (CrosstermKey::Char('w'), KeyModifiers::CONTROL) => {
            deletion(ComposerDeletion::PreviousWord)
        }
        (CrosstermKey::Delete, KeyModifiers::CONTROL)
        | (CrosstermKey::Char('d'), KeyModifiers::ALT) => deletion(ComposerDeletion::NextWord),
        (CrosstermKey::Backspace, KeyModifiers::SUPER) => deletion(ComposerDeletion::LineStart),
        (CrosstermKey::Delete, KeyModifiers::SUPER) => deletion(ComposerDeletion::LineEnd),
        _ => None,
    }
}

fn movement(movement: ComposerMovement) -> Option<Intent> {
    Some(Intent::MoveComposerCursor(movement))
}

fn deletion(deletion: ComposerDeletion) -> Option<Intent> {
    Some(Intent::DeleteComposer(deletion))
}
