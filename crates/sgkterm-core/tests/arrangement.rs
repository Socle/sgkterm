// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The panes of a tab: how they are divided, closed and walked through.

use sgkterm_core::{
    arrangement::{Area, Arrangement, Axis, Direction, PaneId, Refusal},
    terminal::TerminalSize,
};

/// The room of a large window.
fn large() -> TerminalSize {
    TerminalSize::new(200, 60)
}

fn names(panes: &Arrangement<&'static str>) -> Vec<&'static str> {
    panes.panes().map(|(_, name)| *name).collect()
}

/// Each pane with its area in percent of the whole.
fn drawn(panes: &Arrangement<&'static str>) -> Vec<(&'static str, [u32; 4])> {
    let percent = |value: f32| (value * 100.0).round() as u32;
    panes
        .areas()
        .into_iter()
        .map(|(id, area)| {
            let Area {
                x,
                y,
                width,
                height,
            } = area;
            let area = [percent(x), percent(y), percent(width), percent(height)];
            (*panes.get(id).unwrap(), area)
        })
        .collect()
}

/// `a` on the left, `b` above `c` on the right.
fn three() -> Arrangement<&'static str> {
    let mut panes = Arrangement::new("a");
    panes.split(Axis::Columns, "b", large()).unwrap();
    panes.split(Axis::Rows, "c", large()).unwrap();
    panes
}

#[test]
fn a_tab_starts_with_one_pane_filling_it() {
    let panes = Arrangement::new("a");
    assert_eq!(panes.len(), 1);
    assert_eq!(drawn(&panes), [("a", [0, 0, 100, 100])]);
    assert_eq!(*panes.focused_content(), "a");
    assert!(panes.dividers().is_empty());
}

#[test]
fn a_split_shares_the_tab_evenly_and_gives_the_keyboard_to_the_new_pane() {
    let panes = three();
    assert_eq!(
        drawn(&panes),
        [
            ("a", [0, 0, 33, 100]),
            ("b", [33, 0, 67, 50]),
            ("c", [33, 50, 67, 50]),
        ]
    );
    assert_eq!(*panes.focused_content(), "c");
}

#[test]
fn splitting_along_the_same_axis_adds_a_neighbour() {
    let mut panes = Arrangement::new("a");
    panes.split(Axis::Columns, "b", large()).unwrap();
    panes.split(Axis::Columns, "c", large()).unwrap();
    assert_eq!(
        drawn(&panes),
        [
            ("a", [0, 0, 33, 100]),
            ("b", [33, 0, 33, 100]),
            ("c", [67, 0, 33, 100]),
        ]
    );
    // Splitting a pane in the middle inserts right after it.
    let b = panes.find(|name| *name == "b").unwrap();
    assert!(panes.focus(b));
    panes.split(Axis::Columns, "d", large()).unwrap();
    assert_eq!(names(&panes), ["a", "b", "d", "c"]);
}

#[test]
fn a_split_leaving_a_pane_too_small_is_refused() {
    let room = TerminalSize::new(41, 11);
    let mut panes = Arrangement::new("a");
    panes.split(Axis::Columns, "b", room).unwrap();
    assert_eq!(
        panes.split(Axis::Columns, "c", room),
        Err(Refusal::TooSmall)
    );
    panes.split(Axis::Rows, "c", room).unwrap();
    assert_eq!(panes.split(Axis::Rows, "d", room), Err(Refusal::TooSmall));
    assert_eq!(names(&panes), ["a", "b", "c"]);
    assert_eq!(*panes.focused_content(), "c");

    // Twenty columns or five rows each are the least.
    let mut narrow = Arrangement::new("a");
    assert_eq!(
        narrow.split(Axis::Columns, "b", TerminalSize::new(39, 40)),
        Err(Refusal::TooSmall)
    );
    assert_eq!(
        narrow.split(Axis::Rows, "b", TerminalSize::new(80, 9)),
        Err(Refusal::TooSmall)
    );
}

#[test]
fn a_tab_holds_sixteen_panes_at_most() {
    let room = TerminalSize::new(2000, 1000);
    let mut panes = Arrangement::new("a");
    for _ in 1..16 {
        panes.add("b", room).unwrap();
    }
    assert_eq!(panes.len(), 16);
    assert_eq!(panes.add("c", room), Err(Refusal::Full));
    assert_eq!(panes.split(Axis::Rows, "c", room), Err(Refusal::Full));
}

#[test]
fn a_pane_added_to_a_grid_tiles_it_again() {
    let mut panes = Arrangement::new("a");
    panes.add("b", large()).unwrap();
    panes.add("c", large()).unwrap();
    assert_eq!(
        drawn(&panes),
        [
            ("a", [0, 0, 33, 100]),
            ("b", [33, 0, 33, 100]),
            ("c", [67, 0, 33, 100]),
        ]
    );
    // The new pane comes last and has the keyboard.
    panes.add("d", large()).unwrap();
    panes.add("e", large()).unwrap();
    assert_eq!(names(&panes), ["a", "b", "c", "d", "e"]);
    assert_eq!(*panes.focused_content(), "e");
    assert_eq!(drawn(&panes)[3], ("d", [0, 60, 50, 40]));
    // When the width is lacking, the new pane goes below.
    let short = TerminalSize::new(39, 10);
    let mut low = Arrangement::new("a");
    low.add("b", short).unwrap();
    assert_eq!(
        drawn(&low),
        [("a", [0, 0, 100, 50]), ("b", [0, 50, 100, 50])]
    );
}

#[test]
fn a_pane_added_to_other_divisions_goes_where_there_is_most_room() {
    // The first of the largest panes is divided, along its longer side.
    let mut panes = three();
    panes.add("d", large()).unwrap();
    assert_eq!(
        drawn(&panes),
        [
            ("a", [0, 0, 50, 50]),
            ("d", [0, 50, 50, 50]),
            ("b", [50, 0, 50, 50]),
            ("c", [50, 50, 50, 50]),
        ]
    );
}

#[test]
fn a_pane_opened_beside_goes_below_when_the_width_is_lacking() {
    let mut panes = Arrangement::new("a");
    panes.beside("b", large()).unwrap();
    assert_eq!(
        drawn(&panes),
        [("a", [0, 0, 50, 100]), ("b", [50, 0, 50, 100])]
    );
    let tall = TerminalSize::new(30, 60);
    let mut narrow = Arrangement::new("a");
    narrow.beside("b", tall).unwrap();
    assert_eq!(
        drawn(&narrow),
        [("a", [0, 0, 100, 50]), ("b", [0, 50, 100, 50])]
    );
    let tiny = TerminalSize::new(30, 8);
    assert_eq!(
        Arrangement::new("a").beside("b", tiny),
        Err(Refusal::TooSmall)
    );
}

#[test]
fn the_keyboard_walks_to_the_neighbour_in_each_direction() {
    let mut panes = three();
    let mut walk = |towards, to: &str| {
        let moved = panes.focus_towards(towards);
        assert_eq!(*panes.focused_content(), to, "{towards:?}");
        moved
    };
    assert!(walk(Direction::Up, "b"));
    assert!(!walk(Direction::Up, "b"));
    assert!(walk(Direction::Left, "a"));
    assert!(!walk(Direction::Left, "a"));
    assert!(!walk(Direction::Down, "a"));
    // Of two panes as near, the upper one.
    assert!(walk(Direction::Right, "b"));
    assert!(walk(Direction::Down, "c"));
    assert!(!walk(Direction::Right, "c"));
    assert!(walk(Direction::Left, "a"));
}

#[test]
fn walking_goes_to_the_pane_sharing_the_longest_edge() {
    // `a` takes the left; on the right a short `b` above a tall `c`.
    let mut panes = three();
    let dividers = panes.dividers();
    let between = dividers
        .iter()
        .find(|divider| divider.axis == Axis::Rows)
        .unwrap();
    panes.move_divider(&between.id, 0.2, large());
    let a = panes.find(|name| *name == "a").unwrap();
    panes.focus(a);
    panes.focus_towards(Direction::Right);
    assert_eq!(*panes.focused_content(), "c");
}

#[test]
fn a_closed_pane_leaves_its_room_to_its_neighbour() {
    let mut panes = three();
    let c = panes.focused();
    assert_eq!(panes.close(c, large()), Some("c"));
    assert_eq!(
        drawn(&panes),
        [("a", [0, 0, 50, 100]), ("b", [50, 0, 50, 100])]
    );
    assert_eq!(*panes.focused_content(), "b");
    assert_eq!(panes.close(c, large()), None);

    // Closing what is not focused leaves the keyboard where it is.
    let mut panes = three();
    let a = panes.find(|name| *name == "a").unwrap();
    assert_eq!(panes.close(a, large()), Some("a"));
    assert_eq!(
        drawn(&panes),
        [("b", [0, 0, 100, 50]), ("c", [0, 50, 100, 50])]
    );
    assert_eq!(*panes.focused_content(), "c");
}

#[test]
fn closing_merges_divisions_along_the_same_axis() {
    // `a` | (`b` over (`c` | `d`))
    let mut panes = three();
    panes.split(Axis::Columns, "d", large()).unwrap();
    let b = panes.find(|name| *name == "b").unwrap();
    panes.close(b, large());
    assert_eq!(
        drawn(&panes),
        [
            ("a", [0, 0, 33, 100]),
            ("c", [33, 0, 33, 100]),
            ("d", [67, 0, 33, 100]),
        ]
    );
    // One division only: a new neighbour of `c` joins it.
    assert_eq!(panes.dividers().len(), 2);
}

#[test]
fn the_last_pane_is_not_closed() {
    let mut panes = Arrangement::new("a");
    let a = panes.focused();
    assert_eq!(panes.close(a, large()), None);
    assert_eq!(panes.len(), 1);
}

#[test]
fn a_divider_is_moved_between_the_smallest_sizes() {
    let mut panes = three();
    let dividers = panes.dividers();
    assert_eq!(dividers.len(), 2);
    let upright = dividers
        .iter()
        .find(|divider| divider.axis == Axis::Columns)
        .unwrap();
    assert!((upright.position - 1.0 / 3.0).abs() < 1e-4);
    assert_eq!(upright.span.height, 1.0);
    let flat = dividers
        .iter()
        .find(|divider| divider.axis == Axis::Rows)
        .unwrap();
    assert!((flat.span.x - 1.0 / 3.0).abs() < 1e-4);
    assert!((flat.span.width - 2.0 / 3.0).abs() < 1e-4);

    panes.move_divider(&upright.id, 0.7, large());
    assert_eq!(drawn(&panes)[0], ("a", [0, 0, 70, 100]));
    assert_eq!(drawn(&panes)[1], ("b", [70, 0, 30, 50]));
    // Twenty columns of two hundred are a tenth.
    panes.move_divider(&upright.id, 0.0, large());
    assert_eq!(drawn(&panes)[0], ("a", [0, 0, 10, 100]));
    panes.move_divider(&upright.id, 1.0, large());
    assert_eq!(drawn(&panes)[0], ("a", [0, 0, 90, 100]));
    // Five rows of sixty.
    panes.move_divider(&flat.id, 0.0, large());
    assert_eq!(drawn(&panes)[1], ("b", [90, 0, 10, 8]));
}

#[test]
fn a_divider_leaves_room_for_every_pane_behind_it() {
    // `a` | (`b` | `c`), the right part being a division of its own.
    let mut panes = three();
    let flat = panes
        .dividers()
        .into_iter()
        .find(|divider| divider.axis == Axis::Rows)
        .unwrap();
    assert_eq!(flat.position, 0.5);
    panes.split(Axis::Columns, "d", large()).unwrap();
    let first = panes
        .dividers()
        .into_iter()
        .find(|divider| divider.axis == Axis::Columns && divider.span.width == 1.0)
        .unwrap();
    panes.move_divider(&first.id, 1.0, large());
    // `c` and `d` keep twenty columns each.
    assert_eq!(drawn(&panes)[0], ("a", [0, 0, 80, 100]));
    // A divider that is gone moves nothing.
    let stale = flat.id;
    panes.close(panes.find(|name| *name == "b").unwrap(), large());
    let before = drawn(&panes);
    panes.move_divider(&stale, 0.9, large());
    assert_eq!(drawn(&panes), before);
}

#[test]
fn several_panes_open_as_a_grid() {
    let grid = |names: &[&'static str], room| Arrangement::grid(names.to_vec(), room).unwrap();
    assert_eq!(
        drawn(&grid(&["a", "b"], large())),
        [("a", [0, 0, 50, 100]), ("b", [50, 0, 50, 100])]
    );
    assert_eq!(
        drawn(&grid(&["a", "b", "c"], large())),
        [
            ("a", [0, 0, 33, 100]),
            ("b", [33, 0, 33, 100]),
            ("c", [67, 0, 33, 100]),
        ]
    );
    // Eight panes are two rows of four, all alike.
    let eight = grid(&["a", "b", "c", "d", "e", "f", "g", "h"], large());
    assert_eq!(drawn(&eight)[3], ("d", [75, 0, 25, 50]));
    assert_eq!(drawn(&eight)[4], ("e", [0, 50, 25, 50]));
    // Seven cannot be: the longer row is the taller, so that all hold as much.
    let seven = grid(&["a", "b", "c", "d", "e", "f", "g"], large());
    assert_eq!(names(&seven), ["a", "b", "c", "d", "e", "f", "g"]);
    assert_eq!(drawn(&seven)[3], ("d", [75, 0, 25, 57]));
    assert_eq!(drawn(&seven)[6], ("g", [67, 57, 33, 43]));
    assert_eq!(*seven.focused_content(), "a");
    // Without the width for a row, rows are added.
    assert_eq!(
        drawn(&grid(&["a", "b", "c"], TerminalSize::new(50, 30))),
        [
            ("a", [0, 0, 50, 67]),
            ("b", [50, 0, 50, 67]),
            ("c", [0, 67, 100, 33]),
        ]
    );
    // Rows keep one height when evening them would leave one too low.
    assert_eq!(
        drawn(&grid(&["a", "b", "c"], TerminalSize::new(50, 12)))[2],
        ("c", [0, 50, 100, 50])
    );
    assert_eq!(drawn(&grid(&["a"], large())), [("a", [0, 0, 100, 100])]);

    assert!(Arrangement::<u8>::grid(Vec::new(), large()).is_none());
    assert!(Arrangement::grid(vec![0; 17], large()).is_none());
}

/// The part of the tab each pane holds, in thousandths.
fn held(panes: &Arrangement<&'static str>) -> Vec<u32> {
    panes
        .areas()
        .into_iter()
        .map(|(_, area)| (area.width * area.height * 1000.0).round() as u32)
        .collect()
}

#[test]
fn the_panes_left_by_a_closed_one_share_the_tab_evenly() {
    let eight = ["a", "b", "c", "d", "e", "f", "g", "h"];
    let mut panes = Arrangement::grid(eight.to_vec(), large()).unwrap();
    let a = pane(&panes, "a");
    panes.close(a, large());
    assert_eq!(held(&panes), [143; 7]);
    // They are tiled again, in the same order.
    assert_eq!(names(&panes), eight[1..]);
    assert_eq!(drawn(&panes)[3], ("e", [75, 0, 25, 57]));
    // Each is still designated as it was.
    let h = pane(&panes, "h");
    panes.close(pane(&panes, "b"), large());
    assert_eq!(pane(&panes, "h"), h);
    assert_eq!(held(&panes), [167; 6]);
}

#[test]
fn divisions_that_are_no_grid_keep_their_places_when_a_pane_closes() {
    // Three panes one above the other stay so.
    let mut panes = Arrangement::new("a");
    panes.split(Axis::Rows, "b", large()).unwrap();
    panes.split(Axis::Rows, "c", large()).unwrap();
    assert_eq!(held(&panes), [333; 3]);
    panes.close(pane(&panes, "c"), large());
    assert_eq!(
        drawn(&panes),
        [("a", [0, 0, 100, 50]), ("b", [0, 50, 100, 50])]
    );
}

#[test]
fn sizes_set_with_a_divider_are_kept_until_panes_are_evened() {
    let mut panes = Arrangement::grid(vec!["a", "b", "c", "d"], large()).unwrap();
    assert!(panes.is_even());
    let upright = panes
        .dividers()
        .into_iter()
        .find(|divider| divider.axis == Axis::Columns)
        .unwrap();
    panes.move_divider(&upright.id, 0.8, large());
    assert!(!panes.is_even());
    let d = pane(&panes, "d");
    panes.close(d, large());
    assert_eq!(drawn(&panes)[0], ("a", [0, 0, 80, 50]));
    assert!(panes.balance(large()));
    assert!(panes.is_even());
    assert_eq!(held(&panes), [333; 3]);
}

#[test]
fn panes_are_not_evened_into_too_little_room() {
    let mut panes = three();
    let a = pane(&panes, "a");
    let upright = panes.dividers().remove(0);
    panes.move_divider(&upright.id, 0.5, large());
    // A third of forty-one columns is too few for `a`.
    let narrow = TerminalSize::new(41, 11);
    assert!(!panes.balance(narrow));
    assert_eq!(drawn(&panes)[0], ("a", [0, 0, 50, 100]));
    assert!(panes.get(a).is_some());
}

#[test]
fn a_grid_asks_for_the_room_of_its_panes() {
    // Nine panes are three by three.
    let fits = |count, columns, rows| {
        Arrangement::<u8>::grid_fits(count, TerminalSize::new(columns, rows))
    };
    assert!(fits(9, 60, 15));
    assert!(!fits(9, 59, 15));
    assert!(!fits(9, 60, 14));
    assert!(!fits(17, 2000, 1000));
}

/// `x` beside `y`.
fn pair() -> Arrangement<&'static str> {
    let mut panes = Arrangement::new("x");
    panes.split(Axis::Columns, "y", large()).unwrap();
    panes
}

fn pane(panes: &Arrangement<&'static str>, name: &str) -> PaneId {
    panes.find(|own| *own == name).unwrap()
}

#[test]
fn other_panes_join_on_any_side_of_a_pane() {
    for (side, expected) in [
        (
            Direction::Left,
            [("b", [0, 0, 50, 100]), ("a", [50, 0, 50, 100])],
        ),
        (
            Direction::Right,
            [("a", [0, 0, 50, 100]), ("b", [50, 0, 50, 100])],
        ),
        (
            Direction::Up,
            [("b", [0, 0, 100, 50]), ("a", [0, 50, 100, 50])],
        ),
        (
            Direction::Down,
            [("a", [0, 0, 100, 50]), ("b", [0, 50, 100, 50])],
        ),
    ] {
        let mut panes = Arrangement::new("a");
        let a = pane(&panes, "a");
        panes
            .join(a, side, &Arrangement::new("b"), large())
            .unwrap();
        assert_eq!(drawn(&panes), expected, "{side:?}");
        assert_eq!(*panes.focused_content(), "b");
    }
}

#[test]
fn panes_joining_keep_their_own_divisions() {
    let mut panes = three();
    let a = pane(&panes, "a");
    panes.join(a, Direction::Down, &pair(), large()).unwrap();
    assert_eq!(
        drawn(&panes),
        [
            ("a", [0, 0, 60, 33]),
            ("x", [0, 33, 30, 67]),
            ("y", [30, 33, 30, 67]),
            ("b", [60, 0, 40, 50]),
            ("c", [60, 50, 40, 50]),
        ]
    );
    // The keyboard goes to the pane that had it among those joining, and each
    // pane is still designated by its own identifier.
    assert_eq!(*panes.focused_content(), "y");
    let mut ids: Vec<_> = panes.areas().into_iter().map(|(id, _)| id).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 5);
    // Along the axis already there, they become neighbours.
    let mut panes = pair();
    let y = pane(&panes, "y");
    panes
        .join(y, Direction::Right, &Arrangement::new("z"), large())
        .unwrap();
    assert_eq!(
        drawn(&panes),
        [
            ("x", [0, 0, 33, 100]),
            ("y", [33, 0, 33, 100]),
            ("z", [67, 0, 33, 100]),
        ]
    );
}

#[test]
fn panes_take_the_place_of_one() {
    let mut panes = three();
    let b = pane(&panes, "b");
    assert_eq!(panes.fill(b, &pair(), large()), Ok("b"));
    assert_eq!(
        drawn(&panes),
        [
            ("a", [0, 0, 25, 100]),
            ("x", [25, 0, 38, 67]),
            ("y", [63, 0, 38, 67]),
            ("c", [25, 67, 75, 33]),
        ]
    );
    assert_eq!(*panes.focused_content(), "y");
    assert!(panes.get(b).is_none());
    // The only pane of a tab is replaced just as well.
    let mut panes = Arrangement::new("a");
    let a = pane(&panes, "a");
    assert_eq!(panes.fill(a, &Arrangement::new("z"), large()), Ok("a"));
    assert_eq!(drawn(&panes), [("z", [0, 0, 100, 100])]);
}

#[test]
fn panes_that_do_not_fit_change_nothing() {
    let narrow = TerminalSize::new(41, 11);
    let mut panes = pair();
    let x = pane(&panes, "x");
    let before = drawn(&panes);
    let joined = panes.join(x, Direction::Right, &Arrangement::new("z"), narrow);
    assert_eq!(joined, Err(Refusal::TooSmall));
    assert_eq!(panes.fill(x, &pair(), narrow), Err(Refusal::TooSmall));
    assert_eq!(drawn(&panes), before);

    let huge = TerminalSize::new(2000, 600);
    let many = Arrangement::grid(vec!["m"; Arrangement::<()>::LIMIT - 1], huge).unwrap();
    assert_eq!(
        panes.join(x, Direction::Down, &many, huge),
        Err(Refusal::Full)
    );
    // A pane taking the place of one leaves a place more.
    assert!(panes.fill(x, &many, huge).is_ok());
    assert_eq!(panes.len(), Arrangement::<()>::LIMIT);
    // A pane closed meanwhile takes nothing.
    assert_eq!(
        panes.join(x, Direction::Down, &Arrangement::new("z"), huge),
        Err(Refusal::Gone)
    );
    assert_eq!(
        panes.fill(x, &Arrangement::new("z"), huge),
        Err(Refusal::Gone)
    );
}

#[test]
fn a_point_designates_a_pane_and_its_nearest_side() {
    let panes = three();
    let at = |x, y| {
        panes
            .side_at(x, y)
            .map(|(id, side)| (*panes.get(id).unwrap(), side))
    };
    assert_eq!(at(0.05, 0.5), Some(("a", Direction::Left)));
    assert_eq!(at(0.3, 0.5), Some(("a", Direction::Right)));
    assert_eq!(at(0.17, 0.02), Some(("a", Direction::Up)));
    assert_eq!(at(0.66, 0.48), Some(("b", Direction::Down)));
    assert_eq!(at(0.37, 0.75), Some(("c", Direction::Left)));
    assert_eq!(at(1.2, 0.5), None);
    assert_eq!(at(0.5, -0.1), None);
}

#[test]
fn a_half_of_an_area_lies_on_the_side_asked() {
    let area = Area {
        x: 0.5,
        y: 0.0,
        width: 0.5,
        height: 1.0,
    };
    let half = |side| {
        let half = area.half(side);
        [half.x, half.y, half.width, half.height]
    };
    assert_eq!(half(Direction::Left), [0.5, 0.0, 0.25, 1.0]);
    assert_eq!(half(Direction::Right), [0.75, 0.0, 0.25, 1.0]);
    assert_eq!(half(Direction::Up), [0.5, 0.0, 0.5, 0.5]);
    assert_eq!(half(Direction::Down), [0.5, 0.5, 0.5, 0.5]);
}
