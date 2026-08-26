use super::*;

fn composer_with_text(text: &str) -> App {
    let mut app = App::new();
    apply(
        &mut app,
        Input::Adapter(AdapterEvent::Bootstrap(bootstrap())),
    );
    apply(&mut app, Input::Intent(Intent::Action(Action::Open)));
    apply(&mut app, Input::Intent(Intent::Insert(text.to_owned())));
    app
}

#[test]
fn composer_movements_follow_text_boundaries() {
    let text = "alpha 世界  gamma\nlast word";
    let mut app = composer_with_text(text);
    let last_line = "alpha 世界  gamma\n".len();

    apply(
        &mut app,
        Input::Intent(Intent::MoveComposerCursor(ComposerMovement::LineStart)),
    );
    assert_eq!(app.view().composer.cursor, last_line);

    apply(
        &mut app,
        Input::Intent(Intent::MoveComposerCursor(ComposerMovement::LineEnd)),
    );
    assert_eq!(app.view().composer.cursor, text.len());

    apply(
        &mut app,
        Input::Intent(Intent::MoveComposerCursor(ComposerMovement::PreviousWord)),
    );
    assert_eq!(app.view().composer.cursor, "alpha 世界  gamma\nlast ".len());
    apply(
        &mut app,
        Input::Intent(Intent::MoveComposerCursor(ComposerMovement::PreviousWord)),
    );
    assert_eq!(app.view().composer.cursor, last_line);

    apply(
        &mut app,
        Input::Intent(Intent::SetComposerCursor("alpha".len())),
    );
    apply(
        &mut app,
        Input::Intent(Intent::MoveComposerCursor(ComposerMovement::NextWord)),
    );
    assert_eq!(app.view().composer.cursor, "alpha 世界".len());
}

#[test]
fn composer_deletions_preserve_utf8_boundaries() {
    let mut app = composer_with_text("alpha 世界  gamma\nlast word");

    apply(
        &mut app,
        Input::Intent(Intent::DeleteComposer(ComposerDeletion::PreviousWord)),
    );
    assert_eq!(app.view().composer.text, "alpha 世界  gamma\nlast ");
    apply(
        &mut app,
        Input::Intent(Intent::DeleteComposer(ComposerDeletion::LineStart)),
    );
    assert_eq!(app.view().composer.text, "alpha 世界  gamma\n");

    apply(&mut app, Input::Intent(Intent::SetComposerCursor(0)));
    apply(
        &mut app,
        Input::Intent(Intent::DeleteComposer(ComposerDeletion::NextWord)),
    );
    assert_eq!(app.view().composer.text, " 世界  gamma\n");
    apply(
        &mut app,
        Input::Intent(Intent::DeleteComposer(ComposerDeletion::NextCharacter)),
    );
    apply(
        &mut app,
        Input::Intent(Intent::DeleteComposer(ComposerDeletion::NextCharacter)),
    );
    assert_eq!(app.view().composer.text, "界  gamma\n");
    apply(
        &mut app,
        Input::Intent(Intent::DeleteComposer(ComposerDeletion::LineEnd)),
    );
    assert_eq!(app.view().composer.text, "\n");

    let cursor = app.view().composer.text.len();
    apply(&mut app, Input::Intent(Intent::SetComposerCursor(cursor)));
    apply(
        &mut app,
        Input::Intent(Intent::DeleteComposer(ComposerDeletion::PreviousCharacter)),
    );
    assert!(app.view().composer.text.is_empty());
    assert_eq!(app.view().composer.cursor, 0);
}
