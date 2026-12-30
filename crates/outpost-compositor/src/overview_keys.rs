//! Keyboard navigation follows the same active cards and geometry as pointer hits.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CardAction {
    Highlight(usize),
    Open(usize),
}

pub(super) fn card_action(
    key: u32,
    size: Size<i32, Physical>,
    active: &[bool],
    focused: Option<usize>,
) -> Option<CardAction> {
    if !matches!(
        key,
        keysyms::KEY_Left
            | keysyms::KEY_Right
            | keysyms::KEY_Up
            | keysyms::KEY_Down
            | keysyms::KEY_Return
            | keysyms::KEY_KP_Enter
    ) {
        return None;
    }

    let cards = overview_layout(size, active);
    let Some((origin, index)) = cards.iter().find(|(_, index)| Some(*index) == focused) else {
        // Without a selected card, Enter belongs to the native controls.
        if matches!(key, keysyms::KEY_Return | keysyms::KEY_KP_Enter) {
            return None;
        }
        return cards
            .first()
            .map(|(_, index)| CardAction::Highlight(*index));
    };
    if matches!(key, keysyms::KEY_Return | keysyms::KEY_KP_Enter) {
        return Some(CardAction::Open(*index));
    }

    // A short final row is centered. Choose the nearest column in the next
    // row, preferring the left card on a tie. Never wrap a horizontal move.
    let target = cards
        .iter()
        .filter(|(rect, _)| match key {
            keysyms::KEY_Left => rect.y == origin.y && rect.x < origin.x,
            keysyms::KEY_Right => rect.y == origin.y && rect.x > origin.x,
            keysyms::KEY_Up => rect.y < origin.y,
            keysyms::KEY_Down => rect.y > origin.y,
            _ => false,
        })
        .min_by_key(|(rect, _)| (rect.y.abs_diff(origin.y), rect.x.abs_diff(origin.x)))
        .map_or(*index, |(_, index)| *index);
    Some(CardAction::Highlight(target))
}

#[cfg(test)]
mod tests {
    use super::*;
    use keysyms::*;

    #[test]
    fn arrows_follow_the_visible_grid_across_closed_slots() {
        let active = [true, false, true, true, false, true];
        let key = |key, focus| card_action(key, (1280, 800).into(), &active, Some(focus));
        assert_eq!(key(KEY_Right, 0), Some(CardAction::Highlight(2)));
        assert_eq!(key(KEY_Right, 2), Some(CardAction::Highlight(2)));
        assert_eq!(key(KEY_Down, 2), Some(CardAction::Highlight(5)));
        assert_eq!(key(KEY_Left, 5), Some(CardAction::Highlight(3)));
        assert_eq!(key(KEY_Up, 3), Some(CardAction::Highlight(0)));
        assert_eq!(key(KEY_Return, 2), Some(CardAction::Open(2)));
        assert_eq!(key(KEY_KP_Enter, 5), Some(CardAction::Open(5)));
        assert_eq!(key(KEY_Tab, 2), None);
    }

    #[test]
    fn missing_focus_must_be_visible_before_activation() {
        let size = (1280, 800).into();
        for focused in [None, Some(0), Some(100)] {
            assert_eq!(card_action(KEY_Return, size, &[false, true], focused), None);
            assert_eq!(
                card_action(KEY_Right, size, &[false, true], focused),
                Some(CardAction::Highlight(1))
            );
        }
        assert_eq!(card_action(KEY_Left, size, &[false], None), None);
    }

    #[test]
    fn activation_release_is_consumed_once_after_the_view_switch() {
        let mut held = hardware_keys::HeldKeys::default();
        assert!(held.intercept(28));
        assert!(!held.release(105));
        assert!(held.release(28));
        assert!(!held.release(28));
    }

    #[test]
    fn vertical_moves_reach_a_centered_last_card() {
        let active = [true; 3];
        let size = (1280, 800).into();
        for index in [0, 1] {
            assert_eq!(
                card_action(KEY_Down, size, &active, Some(index)),
                Some(CardAction::Highlight(2))
            );
        }
        assert_eq!(
            card_action(KEY_Up, size, &active, Some(2)),
            Some(CardAction::Highlight(0))
        );
    }
}
