use intuigram_lib::{ComposerDeletion, ComposerMovement, Intent};

use super::*;

fn key_event(code: CrosstermKey, modifiers: KeyModifiers) -> Event {
    Event::Key(KeyEvent::new_with_kind(
        code,
        modifiers,
        KeyEventKind::Press,
    ))
}

fn resolve_composer_event(
    actions: Vec<Action>,
    code: CrosstermKey,
    modifiers: KeyModifiers,
) -> Option<UiEvent> {
    let mut composer = view(actions);
    composer.focus = Focus::Composer;
    resolve_event(
        &EffectiveKeymap::defaults(),
        &composer,
        key_event(code, modifiers),
    )
}

#[test]
fn terminal_events_resolve_against_the_current_view() {
    let current_view = view(vec![Action::Quit, Action::Search]);
    let keymap = EffectiveKeymap::defaults();

    assert_eq!(
        resolve_event(
            &keymap,
            &current_view,
            key_event(CrosstermKey::Char('c'), KeyModifiers::CONTROL),
        ),
        Some(UiEvent::Intent(Intent::Action(Action::Quit)))
    );
    assert_eq!(
        resolve_event(
            &keymap,
            &current_view,
            key_event(CrosstermKey::Char('f'), KeyModifiers::CONTROL),
        ),
        Some(UiEvent::Intent(Intent::Action(Action::Search)))
    );
    assert_eq!(
        resolve_event(&keymap, &current_view, Event::Paste("hello".to_owned())),
        Some(UiEvent::Intent(Intent::Insert("hello".to_owned())))
    );
    assert_eq!(
        resolve_event(&keymap, &current_view, Event::Resize(100, 30)),
        Some(UiEvent::Redraw)
    );

    assert_eq!(
        resolve_composer_event(
            vec![Action::Send, Action::Newline],
            CrosstermKey::Enter,
            KeyModifiers::NONE,
        ),
        Some(UiEvent::Intent(Intent::Action(Action::Send)))
    );
    assert_eq!(
        resolve_composer_event(
            vec![Action::Send, Action::Newline],
            CrosstermKey::Enter,
            KeyModifiers::SHIFT,
        ),
        Some(UiEvent::Intent(Intent::Action(Action::Newline)))
    );
}

#[test]
fn composer_movement_shortcuts_resolve_edit_intents() {
    let shortcuts = [
        (
            CrosstermKey::Left,
            KeyModifiers::ALT,
            ComposerMovement::PreviousWord,
        ),
        (
            CrosstermKey::Left,
            KeyModifiers::CONTROL,
            ComposerMovement::PreviousWord,
        ),
        (
            CrosstermKey::Right,
            KeyModifiers::ALT,
            ComposerMovement::NextWord,
        ),
        (
            CrosstermKey::Right,
            KeyModifiers::CONTROL,
            ComposerMovement::NextWord,
        ),
        (
            CrosstermKey::Home,
            KeyModifiers::NONE,
            ComposerMovement::LineStart,
        ),
        (
            CrosstermKey::Char('a'),
            KeyModifiers::CONTROL,
            ComposerMovement::LineStart,
        ),
        (
            CrosstermKey::Left,
            KeyModifiers::SUPER,
            ComposerMovement::LineStart,
        ),
        (
            CrosstermKey::End,
            KeyModifiers::NONE,
            ComposerMovement::LineEnd,
        ),
        (
            CrosstermKey::Char('e'),
            KeyModifiers::CONTROL,
            ComposerMovement::LineEnd,
        ),
        (
            CrosstermKey::Right,
            KeyModifiers::SUPER,
            ComposerMovement::LineEnd,
        ),
    ];

    for (code, modifiers, movement) in shortcuts {
        assert_eq!(
            resolve_composer_event(Vec::new(), code, modifiers),
            Some(UiEvent::Intent(Intent::MoveComposerCursor(movement)))
        );
    }
    assert_eq!(
        resolve_composer_event(
            vec![Action::PreviousAttachment],
            CrosstermKey::Left,
            KeyModifiers::ALT,
        ),
        Some(UiEvent::Intent(Intent::MoveComposerCursor(
            ComposerMovement::PreviousWord
        )))
    );
    assert_eq!(
        resolve_composer_event(
            vec![Action::PreviousAttachment],
            CrosstermKey::Left,
            KeyModifiers::ALT | KeyModifiers::SHIFT,
        ),
        Some(UiEvent::Intent(Intent::Action(Action::PreviousAttachment)))
    );
}

#[test]
fn composer_deletion_shortcuts_resolve_edit_intents() {
    let shortcuts = [
        (
            CrosstermKey::Delete,
            KeyModifiers::NONE,
            ComposerDeletion::NextCharacter,
        ),
        (
            CrosstermKey::Backspace,
            KeyModifiers::ALT,
            ComposerDeletion::PreviousWord,
        ),
        (
            CrosstermKey::Delete,
            KeyModifiers::ALT,
            ComposerDeletion::PreviousWord,
        ),
        (
            CrosstermKey::Backspace,
            KeyModifiers::CONTROL,
            ComposerDeletion::PreviousWord,
        ),
        (
            CrosstermKey::Char('w'),
            KeyModifiers::CONTROL,
            ComposerDeletion::PreviousWord,
        ),
        (
            CrosstermKey::Delete,
            KeyModifiers::CONTROL,
            ComposerDeletion::NextWord,
        ),
        (
            CrosstermKey::Char('d'),
            KeyModifiers::ALT,
            ComposerDeletion::NextWord,
        ),
        (
            CrosstermKey::Backspace,
            KeyModifiers::SUPER,
            ComposerDeletion::LineStart,
        ),
        (
            CrosstermKey::Delete,
            KeyModifiers::SUPER,
            ComposerDeletion::LineEnd,
        ),
    ];

    for (code, modifiers, deletion) in shortcuts {
        assert_eq!(
            resolve_composer_event(Vec::new(), code, modifiers),
            Some(UiEvent::Intent(Intent::DeleteComposer(deletion)))
        );
    }
    assert_eq!(
        resolve_composer_event(Vec::new(), CrosstermKey::Backspace, KeyModifiers::NONE,),
        Some(UiEvent::Intent(Intent::Backspace))
    );
}
