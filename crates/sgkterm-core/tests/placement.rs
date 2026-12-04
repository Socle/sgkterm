// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The window opens where it was, made to fit the screens there now are.

use std::fs;

use sgkterm_core::placement::{Frame, Placement, Screen};

const SMALLEST: (f32, f32) = (480.0, 320.0);

fn frame(x: f32, y: f32, width: f32, height: f32) -> Frame {
    Frame {
        x,
        y,
        width,
        height,
    }
}

/// A screen whose usable area starts under a menu bar of 25 points.
fn screen(name: &str, width: f32, height: f32) -> Screen {
    Screen {
        name: name.to_owned(),
        usable: frame(0.0, 25.0, width, height - 25.0),
    }
}

fn laptop() -> Screen {
    screen("laptop", 1440.0, 900.0)
}

fn big() -> Screen {
    screen("big", 2560.0, 1440.0)
}

fn placed(screen: &str, frame: Frame) -> Placement {
    Placement {
        screen: screen.to_owned(),
        frame,
        fullscreen: false,
    }
}

fn fitted(placement: &Placement, screens: &[Screen]) -> (usize, Frame) {
    placement.fitted(screens, SMALLEST).expect("a screen")
}

#[test]
fn a_window_is_remembered_from_one_start_to_the_next() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("made/window.toml");
    assert_eq!(Placement::load(&file), None);
    let mut placement = placed("big", frame(120.5, 80.0, 900.0, 600.0));
    placement.save(&file).unwrap();
    assert_eq!(Placement::load(&file), Some(placement.clone()));
    placement.fullscreen = true;
    placement.save(&file).unwrap();
    assert_eq!(Placement::load(&file), Some(placement));
}

#[test]
fn what_makes_no_sense_is_ignored() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("window.toml");
    let written = |x: &str, width: &str| {
        format!(
            "screen = \"a\"\nfullscreen = false\n[frame]\nx = {x}\ny = 0.0\nwidth = {width}\nheight = 400.0\n"
        )
    };
    fs::write(&file, written("0.0", "600.0")).unwrap();
    assert!(Placement::load(&file).is_some());
    for content in [
        "nonsense".to_owned(),
        String::new(),
        written("0.0", "0.0"),
        written("0.0", "-600.0"),
        written("0.0", "inf"),
        written("nan", "600.0"),
        written("0.0", "600.0") + &"#".repeat(70_000),
    ] {
        fs::write(&file, &content).unwrap();
        let shown: String = content.chars().take(80).collect();
        assert_eq!(Placement::load(&file), None, "{shown}");
    }
}

#[test]
fn a_window_that_fits_opens_where_it_was() {
    let kept = frame(100.0, 80.0, 900.0, 600.0);
    assert_eq!(fitted(&placed("laptop", kept), &[laptop()]), (0, kept));
    // On the screen it was on, among several.
    let kept = frame(1500.0, 200.0, 900.0, 600.0);
    let screens = [laptop(), big()];
    assert_eq!(fitted(&placed("big", kept), &screens), (1, kept));
}

#[test]
fn a_smaller_resolution_shrinks_the_window_and_brings_it_in() {
    let placement = placed("big", frame(700.0, 400.0, 1800.0, 1000.0));
    let smaller = screen("big", 1440.0, 900.0);
    assert_eq!(
        fitted(&placement, &[smaller]),
        (0, frame(0.0, 25.0, 1440.0, 875.0))
    );
}

#[test]
fn a_window_partly_outside_is_brought_back_whole() {
    let screens = [laptop()];
    let past = placed("laptop", frame(1000.0, 700.0, 900.0, 600.0));
    assert_eq!(fitted(&past, &screens).1, frame(540.0, 300.0, 900.0, 600.0));
    let before = placed("laptop", frame(-200.0, 0.0, 900.0, 600.0));
    assert_eq!(fitted(&before, &screens).1, frame(0.0, 25.0, 900.0, 600.0));
}

#[test]
fn a_window_whose_screen_is_gone_is_centred_on_the_first() {
    let placement = placed("big", frame(1500.0, 200.0, 900.0, 600.0));
    let screens = [laptop(), screen("other", 1920.0, 1080.0)];
    assert_eq!(
        fitted(&placement, &screens),
        (0, frame(270.0, 162.0, 900.0, 600.0))
    );
}

#[test]
fn a_window_is_never_smaller_than_it_may_be() {
    let slim = placed("laptop", frame(10.0, 30.0, 100.0, 50.0));
    assert_eq!(
        fitted(&slim, &[laptop()]).1,
        frame(10.0, 30.0, 480.0, 320.0)
    );
    // Even on a screen too small for it, where it starts at the corner.
    let tiny = screen("laptop", 400.0, 300.0);
    assert_eq!(fitted(&slim, &[tiny]).1, frame(0.0, 25.0, 480.0, 320.0));
}

#[test]
fn without_a_screen_nothing_is_decided() {
    let placement = placed("laptop", frame(0.0, 0.0, 900.0, 600.0));
    assert_eq!(placement.fitted(&[], SMALLEST), None);
}

#[test]
fn full_screen_keeps_the_place_the_window_had() {
    let windowed = frame(100.0, 80.0, 900.0, 600.0);
    let mut placement = placed("laptop", windowed);
    let mut full = placed("big", frame(0.0, 0.0, 2560.0, 1440.0));
    full.fullscreen = true;
    placement.seen(full);
    assert_eq!(placement.screen, "big");
    assert!(placement.fullscreen);
    assert_eq!(placement.frame, windowed);
    // Windowed again, it is where it is seen.
    let moved = placed("laptop", frame(5.0, 40.0, 700.0, 500.0));
    placement.seen(moved.clone());
    assert_eq!(placement, moved);
}
