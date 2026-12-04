// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a list that scrolls says of what is not seen of it.

use sgkterm_core::geometry::more_below;

#[test]
fn a_list_goes_on_below_only_when_something_is_hidden_there() {
    // At its top, in its middle, at its end.
    assert!(more_below(100.0, 0.0));
    assert!(more_below(100.0, -50.0));
    assert!(!more_below(100.0, -100.0));
    assert!(!more_below(0.0, 0.0));
    // A wheel turned past an end moves nothing: the position is only brought
    // back once drawn.
    assert!(!more_below(0.0, 30.0));
    assert!(!more_below(0.5, 30.0));
    assert!(more_below(100.0, 30.0));
    assert!(!more_below(100.0, -130.0));
}
