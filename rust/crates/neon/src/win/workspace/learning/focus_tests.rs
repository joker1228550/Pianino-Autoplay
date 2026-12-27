//! Both UIA Focus and Invoke enter the same product focus transition. Windows
//! may focus the target before Invoke; a snapshot between commands does not
//! expose that intermediate callback. Exercise that ordering explicitly.
use super::*;

const OWNER: u64 = 7;

fn content(control: Control) -> Action {
    Action::Learning(control)
}

fn workspace() -> State {
    State {
        learning: true,
        learning_tab: Tab::Exercises,
        focus: Some(content(Control::Count)),
        learning_focus: Some((OWNER, Tab::Exercises, Control::Count)),
        ..State::default()
    }
}

fn selected(state: &State) -> Control {
    let (owner, tab, control) = state.learning_focus.expect("owned return bookmark");
    assert_eq!((owner, tab), (OWNER, Tab::Exercises));
    control
}

#[test]
fn uia_navigation_prefocus_keeps_the_last_note_across_repeated_focus_and_invoke() {
    for destination in [Destination::Settings, Destination::Studio] {
        let mut state = workspace();
        let note = content(Control::FlipNote);
        let navigation = Action::Navigate(destination);
        change_focus_for(&mut state, note, Some(OWNER), Some(content(Control::Count)));
        assert_eq!(state.focus, Some(note));

        // The explicit Focus(note) is followed by Windows' automatic
        // Focus(navigation), then a possible repeated Focus and Invoke.
        change_focus_for(&mut state, navigation, Some(OWNER), Some(note));
        assert_eq!(selected(&state), Control::FlipNote);
        for _ in 0..2 {
            change_focus_for(&mut state, navigation, Some(OWNER), Some(navigation));
            assert_eq!(state.focus, Some(navigation));
            assert_eq!(selected(&state), Control::FlipNote);
        }

        // The hidden view's return-navigation callback has no learning owner.
        change_focus_for(
            &mut state,
            Action::Navigate(Destination::Learning),
            None,
            Some(navigation),
        );
        assert_eq!(selected(&state), Control::FlipNote);
    }
}

#[test]
fn uia_back_prefocus_remains_focused_without_replacing_the_content_return_target() {
    let mut state = workspace();
    let note = content(Control::FlipNote);
    let back = content(Control::Back);
    change_focus_for(&mut state, note, Some(OWNER), None);
    change_focus_for(&mut state, back, Some(OWNER), Some(note));
    assert_eq!(
        state.focus,
        Some(back),
        "Focus must still focus the requested Back control"
    );
    assert_eq!(selected(&state), Control::FlipNote);

    // Repeated SetFocus and the following Invoke must not turn the exit
    // button into the bookmarked content, including the roving-focus path.
    change_focus_for(&mut state, back, Some(OWNER), Some(back));
    change_focus_for(&mut state, back, Some(OWNER), None);
    remember_focus_for(&mut state, Some(OWNER), Some(back));
    assert_eq!(state.focus, Some(back));
    assert_eq!(selected(&state), Control::FlipNote);
}

#[test]
fn pointer_and_keyboard_leave_keep_the_latest_content_and_a_later_edit_replaces_it() {
    let mut state = workspace();
    let note = content(Control::FlipNote);
    change_focus_for(&mut state, note, Some(OWNER), None);
    remember_focus_for(&mut state, Some(OWNER), None); // Escape's checkpoint.
    assert_eq!(selected(&state), Control::FlipNote);
    change_focus_for(
        &mut state,
        Action::Navigate(Destination::Studio),
        Some(OWNER),
        None,
    );
    assert_eq!(selected(&state), Control::FlipNote);

    // Reopening restores the saved control; a new explicit content edit is
    // allowed to become the next return target instead of sticking to a note.
    state.focus = Some(content(selected(&state)));
    let speed = content(Control::Speed);
    change_focus_for(&mut state, speed, Some(OWNER), Some(note));
    change_focus_for(&mut state, speed, Some(OWNER), Some(speed));
    change_focus_for(
        &mut state,
        Action::Navigate(Destination::Settings),
        Some(OWNER),
        Some(speed),
    );
    assert_eq!(selected(&state), Control::Speed);
}

#[test]
fn hidden_or_unprepared_views_cannot_overwrite_a_lesson_return_bookmark() {
    let mut state = workspace();
    state.learning_focus = Some((OWNER, Tab::Exercises, Control::FlipNote));
    change_focus_for(
        &mut state,
        Action::Navigate(Destination::Learning),
        None,
        Some(content(Control::Count)),
    );
    remember_focus_for(&mut state, None, Some(content(Control::Back)));
    assert_eq!(selected(&state), Control::FlipNote);
}
